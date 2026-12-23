//! Application core — event loop, screen management, action dispatch.

mod clipboard;
mod commands;
mod devices_clients;
mod diagnosis;
mod dispatch;
mod firewall;
mod lifecycle;
mod monitor;
mod navigation;
mod networks_firewall;
mod notify;
mod overlays;
mod palette;
mod render;
mod rule_switch;
mod screens;
mod services;
mod setup;
mod stats;
mod wifi;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use color_eyre::eyre::Result;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::info;

use unifly_api::Controller;

use crate::sanitizer::Sanitizer;
use crate::tui::action::{Access, Action, ConfirmRequest, PromptRequest, StatsPeriod};
use crate::tui::component::Component;
use crate::tui::effects::EffectStack;
use crate::tui::event::{Event, EventReader};
use crate::tui::screen::ScreenId;
use crate::tui::screens::create_screens;
use crate::tui::terminal::Tui;
use crate::tui::widgets::click::{Click, HitMap};
use crate::tui::widgets::line_input::LineInput;
use crate::tui::widgets::theme_picker::ThemePicker;

/// Connection status as seen by the TUI.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ConnectionStatus {
    #[default]
    Disconnected,
    Connecting,
    Connected,
    Reconnecting {
        attempt: u32,
    },
}

/// Top-level application state and event loop.
#[allow(clippy::struct_excessive_bools)]
pub struct App {
    /// Current active screen.
    active_screen: ScreenId,
    /// Previous screen for GoBack.
    previous_screen: Option<ScreenId>,
    /// All screen components, keyed by ScreenId.
    screens: HashMap<ScreenId, Box<dyn Component>>,
    /// Whether the app should keep running.
    running: bool,
    /// Connection status indicator.
    connection_status: ConnectionStatus,
    /// Why the last connect attempt failed, shown next to the indicator.
    connection_error: Option<String>,
    /// Help overlay visibility.
    help_visible: bool,
    /// About overlay visibility.
    about_visible: bool,
    /// Search overlay visibility.
    search_active: bool,
    /// The search bar's text and cursor.
    search_input: LineInput,
    /// Notification history overlay visibility.
    notices_visible: bool,
    diagnosis: Option<diagnosis::Panel>,
    /// The open jump palette.
    palette: Option<palette::Palette>,
    /// What the palette searches: the lists the screens were last sent.
    inventory: palette::Inventory,
    /// The palette's latest jumps, newest first.
    recent_jumps: VecDeque<palette::Target>,
    /// The open theme picker.
    theme_picker: Option<ThemePicker>,
    /// Rows the help or notifications overlay is scrolled by.
    overlay_scroll: usize,
    /// Text on its way to the terminal's clipboard.
    clipboard: Option<String>,
    /// The toast that said what was last copied.
    copy_toast: Option<u64>,
    /// Where a picked theme is saved. `None` in a session that keeps
    /// nothing, such as the demo fleet.
    config_path: Option<PathBuf>,
    /// Terminal size for responsive layout.
    terminal_size: (u16, u16),
    /// What the last frame's app chrome (tab bar, status bar, overlays)
    /// drew where, for clicks.
    hits: HitMap<Click>,
    /// Action sender — components can dispatch actions through this.
    action_tx: mpsc::UnboundedSender<Action>,
    /// Action receiver — main loop drains this.
    action_rx: mpsc::UnboundedReceiver<Action>,
    /// Optional controller for live data.
    controller: Option<Controller>,
    /// PII sanitizer for demo mode (None when demo mode is off).
    sanitizer: Option<Arc<Sanitizer>>,
    /// Cancellation token for the data bridge task.
    data_cancel: CancellationToken,
    /// Handle of the newest data bridge task — successors chain on it so
    /// bridge lifetimes never overlap on the same controller.
    bridge_handle: Option<tokio::task::JoinHandle<()>>,
    /// Pending confirmation dialog (blocks other input while active).
    pending_confirm: Option<ConfirmRequest>,
    /// Open one-line prompt and the text typed into it.
    prompt: Option<(PromptRequest, LineInput)>,
    /// Whether the open prompt's masked value is being shown for now.
    prompt_revealed: bool,
    /// Toasts on screen and the history of everything shown.
    notices: notify::Notices,
    /// Consumed by the first successful connection, including after setup.
    pub(super) update_check_pending: bool,
    update_notice: Option<tokio::sync::oneshot::Receiver<crate::cli::updates::Notice>>,
    /// Devices whose locate LED this session switched on.
    locating: HashSet<unifly_api::EntityId>,
    /// What the connected controller can reach.
    access: Access,
    /// Blocked clients that are off the connected list, as the controller
    /// reports them. The store does not hold them, so commands on one
    /// resolve its name and MAC here.
    blocked_clients: Arc<Vec<Arc<unifly_api::Client>>>,
    /// Set when the next frame must clear the terminal first.
    repaint: bool,
    /// Set while a refresh the user asked for is running.
    refreshing: Arc<std::sync::atomic::AtomicBool>,
    /// Generation counter for stats requests — prevents stale responses from
    /// overwriting fresh data when the user rapidly switches periods.
    stats_generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// Timestamp of the last stats fetch — drives auto-refresh.
    last_stats_fetch: Option<std::time::Instant>,
    /// Currently selected stats period — preserved for auto-refresh.
    stats_period: StatsPeriod,
    /// Whether to show the donate button in the status bar.
    show_donate: bool,
    /// tachyonfx effect stack applied as buffer post-processing.
    effects: EffectStack,
    /// Whether effects are enabled this session (flag + env + config).
    effects_enabled: bool,
    /// Timestamp of the previous rendered frame — used to compute per-frame
    /// delta time for the effect stack.
    last_frame: Instant,
    /// Whether the next render tick should draw a frame.
    needs_redraw: bool,
    /// Set while a firewall policy move is in flight.
    policy_move: Arc<std::sync::atomic::AtomicBool>,
    /// In-flight work and caches for the monitoring screens.
    monitor: monitor::MonitorState,
    /// In-flight work for the Networks screen's service tabs.
    services: services::ServicesState,
    /// What the WiFi screen's controller work is fenced by.
    wifi: wifi::WifiState,
}

impl App {
    /// Create a new App with all screens. Optionally accepts a [`Controller`]
    /// for live data — if `None`, the TUI shows the onboarding wizard.
    pub fn new(
        controller: Option<Controller>,
        sanitizer: Option<Arc<Sanitizer>>,
        effects_enabled: bool,
        show_donate: bool,
    ) -> Self {
        let (action_tx, action_rx) = mpsc::unbounded_channel();

        let mut screens: HashMap<ScreenId, Box<dyn Component>> =
            create_screens().into_iter().collect();

        // If no controller, show the onboarding wizard instead of the dashboard
        let active_screen = if controller.is_none() {
            screens.insert(
                ScreenId::Setup,
                Box::new(crate::tui::screens::onboarding::OnboardingScreen::new()),
            );
            ScreenId::Setup
        } else {
            ScreenId::Dashboard
        };

        Self {
            active_screen,
            previous_screen: None,
            screens,
            running: true,
            connection_status: ConnectionStatus::default(),
            connection_error: None,
            help_visible: false,
            about_visible: false,
            search_active: false,
            search_input: LineInput::default(),
            notices_visible: false,
            diagnosis: None,
            palette: None,
            inventory: palette::Inventory::default(),
            recent_jumps: VecDeque::new(),
            theme_picker: None,
            overlay_scroll: 0,
            clipboard: None,
            copy_toast: None,
            config_path: None,
            terminal_size: (0, 0),
            hits: HitMap::default(),
            action_tx,
            action_rx,
            controller,
            sanitizer,
            data_cancel: CancellationToken::new(),
            bridge_handle: None,
            pending_confirm: None,
            prompt: None,
            prompt_revealed: false,
            notices: notify::Notices::default(),
            update_check_pending: false,
            update_notice: None,
            locating: HashSet::new(),
            access: Access::default(),
            blocked_clients: Arc::default(),
            repaint: false,
            refreshing: Arc::default(),
            stats_generation: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            last_stats_fetch: None,
            stats_period: StatsPeriod::default(),
            show_donate,
            effects: EffectStack::new(),
            effects_enabled,
            last_frame: Instant::now(),
            needs_redraw: true,
            policy_move: Arc::default(),
            monitor: monitor::MonitorState::default(),
            services: services::ServicesState::default(),
            wifi: wifi::WifiState::default(),
        }
    }

    /// Have the setup wizard, when it is showing, set up `profile_name`: the
    /// profile this launch asked for, so finishing it never writes over a
    /// different one. When `cfg` already holds that profile (it could not
    /// connect), the wizard starts from it.
    pub fn with_setup_profile(
        mut self,
        profile_name: &str,
        cfg: Option<&crate::config::Config>,
    ) -> Self {
        use crate::tui::screens::onboarding::OnboardingScreen;

        if let Some(setup) = self.screens.get_mut(&ScreenId::Setup) {
            let mut screen = match cfg.and_then(|cfg| Some((cfg.profiles.get(profile_name)?, cfg)))
            {
                Some((existing, cfg)) => OnboardingScreen::for_existing_profile(
                    profile_name,
                    existing,
                    &cfg.defaults,
                    &crate::config::OsKeyring,
                ),
                None => OnboardingScreen::for_profile(profile_name),
            };
            if self.sanitizer.is_some() {
                // The session is redacting what it shows, and the wizard
                // holds the controller's real address, user, and site.
                screen.hide_values();
            }
            *setup = Box::new(screen);
        }
        self
    }

    /// Initialize all screen components with the action sender.
    fn init_screens(&mut self) -> Result<()> {
        for screen in self.screens.values_mut() {
            screen.init(self.action_tx.clone())?;
        }

        if let Some(screen) = self.screens.get_mut(&self.active_screen) {
            screen.set_focused(true);
        }

        Ok(())
    }

    /// Run the main event loop. This is the heart of the TUI.
    pub async fn run(&mut self) -> Result<()> {
        let mut tui = Tui::new()?;
        tui.enter()?;
        #[cfg(feature = "tui-graphics")]
        {
            let protocol = crate::tui::graphics::probe_stdio();
            crate::tui::render_caps::set_graphics_protocol(protocol);
            info!(?protocol, "graphics chart protocol probe complete");
        }
        self.terminal_size = tui.size().unwrap_or((80, 24));
        self.config_path = (!self.demo_fleet_active()).then(crate::config::config_path);
        self.init_screens()?;

        if let Some(controller) = self.controller.clone() {
            self.spawn_data_bridge(controller);
        }

        // Reset the frame clock so the first draw gets a sane delta, then
        // queue the launch intro effect if effects are enabled this session.
        self.last_frame = Instant::now();
        if self.effects_enabled {
            self.effects.start_intro();
        }

        let mut events = EventReader::new(Duration::from_millis(250), Duration::from_millis(33));

        info!("TUI event loop started");

        let mut acknowledgement = None;
        while self.running {
            let Some(event) = events.next().await else {
                break;
            };

            match event {
                Event::Key(key) => {
                    if let Some(action) = self.handle_key_event(key)? {
                        self.action_tx.send(action)?;
                    }
                }
                Event::Mouse(mouse) => {
                    if let Some(action) = self.handle_mouse_event(mouse)? {
                        self.action_tx.send(action)?;
                    }
                }
                Event::Paste(text) => {
                    if let Some(action) = self.handle_paste(&text) {
                        self.action_tx.send(action)?;
                    }
                }
                Event::Quit => {
                    self.action_tx.send(Action::Quit)?;
                }
                Event::Resize(w, h) => {
                    self.action_tx.send(Action::Resize(w, h))?;
                }
                Event::Tick => {
                    self.action_tx.send(Action::Tick)?;
                }
                Event::Render => {
                    #[cfg(feature = "tui-graphics")]
                    if crate::tui::graphics::poll_ready_charts() {
                        self.needs_redraw = true;
                    }
                    self.action_tx.send(Action::Render)?;
                }
            }

            while let Ok(action) = self.action_rx.try_recv() {
                self.process_action(&action)?;
                if let Some(text) = self.clipboard.take() {
                    tui.copy(&text)?;
                }

                if let Action::Render = action {
                    if let Some(notice) = self.take_update_notice() {
                        self.notices.pending_release = Some(notice.message());
                        acknowledgement = Some(notice);
                    } else if !self.should_draw() {
                        continue;
                    }
                    if std::mem::take(&mut self.repaint) {
                        tui.terminal.clear()?;
                    }
                    tui.draw(|frame| self.render(frame))?;
                    if self.notices.pending_release.is_none()
                        && let Some(pending) = acknowledgement.take()
                    {
                        pending.shown();
                    }
                    self.needs_redraw = false;
                }
            }
        }

        self.data_cancel.cancel();
        events.stop();
        // Leave the terminal first, then give the bridge a moment to log a
        // session out before the runtime goes away under it.
        tui.exit();
        if let Some(bridge) = self.bridge_handle.take() {
            let _ = tokio::time::timeout(Duration::from_secs(2), bridge).await;
        }
        info!("TUI event loop ended");
        Ok(())
    }

    fn take_update_notice(&mut self) -> Option<crate::cli::updates::Notice> {
        use tokio::sync::oneshot::error::TryRecvError;
        let result = self.update_notice.as_mut()?.try_recv();
        if !matches!(result, Err(TryRecvError::Empty)) {
            self.update_notice = None;
        }
        result.ok()
    }

    /// Whether a dialog, prompt, search bar, or overlay is open over the
    /// screen and takes the keys.
    fn overlay_open(&self) -> bool {
        self.pending_confirm.is_some()
            || self.prompt.is_some()
            || self.search_active
            || self.help_visible
            || self.about_visible
            || self.notices_visible
            || self.palette.is_some()
            || self.theme_picker.is_some()
    }

    /// Whether something other than the screen has the keys. A question
    /// that comes back late from background work must not open then: it
    /// would take a typed `y` as its answer.
    fn keys_held(&self) -> bool {
        self.overlay_open() || self.diagnosis.is_some()
    }

    pub(super) fn should_draw(&self) -> bool {
        crate::tui::render_scheduler::should_draw(
            self.needs_redraw,
            self.effects_enabled && self.effects.is_active(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_gate_skips_clean_static_frames() {
        let mut app = App::new(None, None, false, true);

        assert!(app.should_draw());

        app.needs_redraw = false;
        app.process_action(&Action::Render)
            .expect("render action should be handled");

        assert!(!app.should_draw());
    }

    #[test]
    fn render_gate_reopens_after_state_change() {
        let mut app = App::new(None, None, false, true);
        app.needs_redraw = false;

        app.process_action(&Action::Resize(120, 40))
            .expect("resize should be handled");

        assert!(app.should_draw());
    }

    #[test]
    fn the_status_bar_tells_a_first_connect_from_a_reconnect() {
        use crate::tui::screen::ScreenId;
        use crate::tui::table::render_lines;

        let mut app = App::new(None, None, false, true);
        app.active_screen = ScreenId::Dashboard;
        let status_bar = |app: &mut App| {
            let rows = render_lines(120, 24, |frame, _| app.render(frame));
            rows.last().cloned().unwrap_or_default()
        };

        app.process_action(&Action::Connecting)
            .expect("connecting should be handled");
        let status = status_bar(&mut app);
        assert!(status.contains("\u{25D0} connecting"), "{status:?}");

        app.process_action(&Action::Reconnecting { attempt: 2 })
            .expect("reconnecting should be handled");
        let status = status_bar(&mut app);
        assert!(status.contains("reconnecting (attempt 2)"), "{status:?}");
    }

    #[test]
    fn chart_peak_starts_effect_when_enabled() {
        let mut app = App::new(None, None, true, true);

        app.process_action(&Action::ChartPeak)
            .expect("chart peak should be handled");

        assert!(app.effects.is_active());
        assert!(app.should_draw());
    }

    #[test]
    fn chart_peak_respects_disabled_effects() {
        let mut app = App::new(None, None, false, true);

        app.process_action(&Action::ChartPeak)
            .expect("chart peak should be handled");

        assert!(!app.effects.is_active());
        assert!(app.should_draw());
    }
}
