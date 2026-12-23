use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use color_eyre::eyre::Result;

use super::focus::Overlay;
use super::{App, ConnectionStatus};
use crate::tui::action::{Access, Action, Notification};
use crate::tui::screen::ScreenId;

impl App {
    /// Run what the user's last input led to, and keep what came without
    /// them for the next frame.
    pub(super) fn run_queued(&mut self) -> Result<()> {
        while let Ok(action) = self.action_rx.try_recv() {
            if action.is_arrival() {
                self.arrivals.push(action);
            } else {
                self.process_action(&action)?;
            }
        }
        Ok(())
    }

    /// Take in what came since the last frame, and everything it leads to,
    /// right before the next one is drawn.
    pub(super) fn take_arrivals(&mut self) -> Result<bool> {
        self.run_queued()?;
        if self.arrivals.is_empty() {
            return Ok(false);
        }
        let aim = self.aim();
        for action in std::mem::take(&mut self.arrivals) {
            self.process_action(&action)?;
        }
        self.run_queued()?;
        self.note_moved(&aim);
        Ok(true)
    }

    /// Process a single action — update app state and propagate to components.
    #[allow(clippy::too_many_lines, clippy::cognitive_complexity)]
    pub(super) fn process_action(&mut self, action: &Action) -> Result<()> {
        if let Action::FromController { generation, action } = action {
            if *generation == self.generation {
                return self.process_action(action);
            }
            if action.is_failed_write() {
                self.show_notification(Notification::left_behind());
            }
            return Ok(());
        }
        let invalidates = action_invalidates(action);
        if self.handle_monitor_action(action)?
            || self.handle_command_action(action)
            || self.handle_networks_firewall_action(action)?
            || self.handle_services_action(action)?
            || self.handle_devices_clients_action(action)?
            || self.handle_setup_action(action)?
        {
            if invalidates {
                self.needs_redraw = true;
            }
            return Ok(());
        }
        if self.handle_wifi_action(action)? {
            self.needs_redraw |= invalidates;
            return Ok(());
        }

        match action {
            Action::Quit => {
                self.running = false;
            }
            Action::Resize(w, h) => {
                self.terminal_size = (*w, *h);
                #[cfg(feature = "tui-graphics")]
                crate::tui::graphics::follow_cell_size();
            }
            Action::SwitchScreen(target) => self.switch_screen(*target)?,
            Action::GoBack => {
                // Going back does not arm another "back", or Esc would
                // bounce between the same two screens.
                if let Some(prev) = self.previous_screen.take() {
                    self.switch_screen(prev)?;
                    self.previous_screen = None;
                }
            }
            Action::OpenPrompt(request) => self.open_prompt(request),
            Action::Repaint => {
                self.repaint = true;
            }
            Action::Refresh => self.refresh_now(),
            Action::ShowDevice(_) => self.show_entity(ScreenId::Devices, action)?,
            Action::ShowClient(_) => self.show_entity(ScreenId::Clients, action)?,
            Action::ShowAlarms(_) => {
                self.switch_screen(ScreenId::Events)?;
                self.forward_to_screen(ScreenId::Events, action)?;
            }
            Action::DiagnoseClient(mac) => self.diagnose_client(mac),
            Action::TogglePalette => self.toggle_palette(),
            Action::Copy(value) => self.copy(value),
            Action::JumpTo(target) => self.choose(target)?,
            Action::OpenThemePicker => self.open_theme_picker(),
            Action::ToggleHelp => self.toggle(Overlay::Help),
            Action::ToggleNotices => self.toggle(Overlay::Notices),
            Action::ToggleAbout => self.toggle(Overlay::About),
            Action::OpenSearch => self.open_search(),
            Action::SearchSubmit => {
                // The screen keeps filtering by the query; only the bar
                // closes, and reopening it picks the query back up.
                self.search_active = false;
            }
            Action::CloseSearch => {
                self.search_active = false;
                self.search_input.clear();
                self.forward_to_screen(self.active_screen, action)?;
            }
            Action::Connecting => {
                self.connection_status = ConnectionStatus::Connecting;
            }
            Action::Connected => {
                self.connection_status = ConnectionStatus::Connected;
                self.connection_error = None;
                if std::mem::take(&mut self.update_check_pending) {
                    self.update_notice = Some(crate::cli::updates::background(true));
                }
            }
            Action::Disconnected(reason) => {
                self.connection_status = ConnectionStatus::Disconnected;
                // The status bar draws the reason, so it is sanitized too.
                let reason = &self.shown_text(reason);
                // Auto-reconnect resends this action after every failed
                // attempt; only toast when the failure reason is news.
                if self.connection_error.as_ref() != Some(reason) {
                    self.show_notification(Notification::error(format!(
                        "connection failed: {reason}"
                    )));
                }
                self.connection_error = Some(reason.clone());
            }
            Action::Reconnecting { attempt } => {
                self.connection_status = ConnectionStatus::Reconnecting { attempt: *attempt };
            }
            Action::RetryConnect => {
                self.retry_connect();
            }
            Action::Invalidate => {
                self.needs_redraw = true;
            }
            Action::ChartPeak => {
                if self.effects_enabled {
                    self.effects.start_chart_pulse();
                }
                self.needs_redraw = true;
            }
            Action::Tick => {
                self.forward_to_all_screens(action)?;

                if self.notices.expire() || self.retained_age_needs_redraw() {
                    self.needs_redraw = true;
                }

                if self.active_screen == ScreenId::Stats
                    && !self.stats_blocked()
                    && let Some(last) = self.last_stats_fetch
                    && last.elapsed() > Duration::from_mins(1)
                {
                    let _ = self.action_tx.send(Action::RequestStats(self.stats_period));
                }
            }
            Action::DevicesUpdated(_)
            | Action::ClientsUpdated(_)
            | Action::NetworksUpdated(_)
            | Action::FirewallPoliciesUpdated(_)
            | Action::FirewallZonesUpdated(_)
            | Action::AclRulesUpdated(_)
            | Action::NatPoliciesUpdated(_)
            | Action::WifiBroadcastsUpdated(_)
            | Action::EventReceived(_)
            | Action::HealthUpdated(_)
            | Action::HealthFailed
            | Action::WifiNeighborsUpdated(_)
            | Action::WifiChannelsUpdated(_)
            | Action::WifiClientDetailLoaded { .. }
            | Action::WifiClientDetailFailed { .. }
            | Action::WifiRoamHistoryLoaded { .. }
            | Action::WifiRoamHistoryFailed { .. }
            | Action::StatsUpdated(_)
            | Action::NetworkEditResult(_) => {
                self.index_update(action);
                self.forward_to_all_screens(action)?;
            }
            Action::ControllerChanged => {
                self.generation += 1;
                self.notices.abandon_work();
                // The status bar speaks for the controller being connected
                // to from this moment, and not from whenever the bridge
                // first reports.
                self.connection_status = ConnectionStatus::Connecting;
                self.connection_error = None;
                self.access = Access::default();
                self.locating.clear();
                self.ssid_writes.clear();
                // Work still running on the controller that went holds the
                // old flags, and must not hold up the next one.
                self.refreshing = Arc::default();
                self.policy_move = Arc::default();
                self.diagnosis = None;
                // What is asked, and what the palette lists, is about the
                // controller that went.
                if matches!(
                    self.overlay,
                    Some(Overlay::Confirm(_) | Overlay::Prompt(_) | Overlay::Palette(_))
                ) {
                    self.overlay = None;
                }
                self.reset_palette();
                self.forward_to_all_screens(action)?;
            }
            Action::AccessUpdated(access) => {
                self.access = *access;
                self.forward_to_all_screens(action)?;
            }
            Action::RequestStats(period) => {
                self.request_stats(*period)?;
            }
            Action::OpenSettings => {
                self.open_settings()?;
            }
            Action::CloseSettings => {
                self.close_settings();
            }
            Action::Notify(notification) => {
                self.show_notification(notification.clone());
            }
            Action::DismissNotification => {
                self.notices.dismiss_sticky();
            }
            Action::DismissToast(id) => {
                self.notices.dismiss(*id);
            }
            Action::OpenDonate => {
                open_url("https://github.com/sponsors/hyperb1iss");
            }
            Action::SetShowDonate(show) => {
                self.show_donate = *show;
            }
            other => {
                self.forward_to_screen(self.active_screen, other)?;
            }
        }

        if invalidates {
            self.needs_redraw = true;
        }

        Ok(())
    }
}

impl App {
    /// Fetch the controller's data now. While disconnected this retries
    /// the connection instead.
    fn refresh_now(&mut self) {
        if self.connection_status == ConnectionStatus::Disconnected {
            self.retry_connect();
            return;
        }
        let Some(controller) = self.controller.clone() else {
            return;
        };
        // A held Ctrl+r is one refresh, not a queue of them.
        if self
            .refreshing
            .swap(true, std::sync::atomic::Ordering::SeqCst)
        {
            return;
        }
        let refreshing = Arc::clone(&self.refreshing);
        self.spawn_read("Refreshing\u{2026}", async move {
            let result = controller.full_refresh().await;
            refreshing.store(false, std::sync::atomic::Ordering::SeqCst);
            match result {
                Ok(()) => Notification::success("Data refreshed"),
                Err(error) => Notification::error("Refresh failed").because(error),
            }
        });
        if self.active_screen == ScreenId::Stats {
            let _ = self.action_tx.send(Action::RequestStats(self.stats_period));
        }
    }

    /// Switch to `screen` and hand it the entity to open. An entity that
    /// has left since the key was pressed is reported from where the user
    /// already is, with no jump to a screen that cannot show it.
    fn show_entity(&mut self, screen: ScreenId, action: &Action) -> Result<()> {
        let missing = self.controller.as_ref().and_then(|controller| {
            let store = controller.store();
            match action {
                Action::ShowDevice(id) if store.device_by_id(id).is_none() => {
                    Some(self.resolve_device_name(id))
                }
                Action::ShowClient(id) if store.client_by_id(id).is_none() => {
                    Some(self.resolve_client_name(id))
                }
                _ => None,
            }
        });
        if let Some(name) = missing {
            self.report_gone(&name);
            return Ok(());
        }
        self.switch_screen(screen)?;
        self.forward_to_screen(screen, action)
    }
}

fn action_invalidates(action: &Action) -> bool {
    !matches!(
        action,
        Action::Tick
            | Action::RequestWifiNeighbors(_)
            | Action::RequestWifiChannels
            | Action::RequestWifiClientDetail(_)
            | Action::RequestWifiRoamHistory { .. }
            | Action::RequestStats(_)
    )
}

/// Open a URL in the user's default browser.
///
/// The opener runs detached from the terminal. The TUI owns the screen, so
/// anything the opener or the browser it starts prints would land on top of
/// it, and an inherited stdin could swallow keystrokes.
pub(super) fn open_url(url: &str) {
    let mut command = opener_command(url);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    match command.spawn() {
        Ok(mut child) => {
            // Reap the opener so it does not linger as a zombie, and keep a
            // trace of a failure since its stderr is gone.
            let _ = std::thread::Builder::new()
                .name("unifly-open-url".into())
                .spawn(move || match child.wait() {
                    Ok(status) if !status.success() => {
                        tracing::debug!("browser opener exited with {status}");
                    }
                    Ok(_) => {}
                    Err(error) => tracing::debug!("could not wait for the browser opener: {error}"),
                });
        }
        Err(error) => tracing::debug!("could not open {url}: {error}"),
    }
}

fn opener_command(url: &str) -> Command {
    #[cfg(target_os = "macos")]
    let command = {
        let mut command = Command::new("open");
        command.arg(url);
        command
    };
    #[cfg(target_os = "windows")]
    let command = {
        let mut command = Command::new("cmd");
        command.args(["/c", "start", url]);
        command
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let command = {
        let mut command = Command::new("xdg-open");
        command.arg(url);
        command
    };
    command
}

#[cfg(test)]
mod tests {
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    #[test]
    fn opener_hands_the_url_to_xdg_open() {
        let command = super::opener_command("https://github.com/sponsors/hyperb1iss");

        assert_eq!(command.get_program(), "xdg-open");
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            ["https://github.com/sponsors/hyperb1iss"]
        );
    }
}
