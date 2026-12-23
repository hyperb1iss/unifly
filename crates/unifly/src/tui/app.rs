//! Application core — event loop, screen management, action dispatch.

mod clipboard;
mod commands;
mod devices_clients;
mod diagnosis;
mod dispatch;
mod firewall;
mod focus;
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

pub use self::palette::Target;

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
use crate::tui::action::{Access, Action, StatsPeriod};
use crate::tui::component::Component;
use crate::tui::effects::EffectStack;
use crate::tui::event::{Event, EventReader};
use crate::tui::render_scheduler::FrameClock;
use crate::tui::screen::ScreenId;
use crate::tui::screens::create_screens;
use crate::tui::terminal::Tui;
use crate::tui::widgets::click::{Click, HitMap};
use crate::tui::widgets::line_input::LineInput;

/// Longest the launch waits for data before it draws the first frame.
const OPENING_WAIT: Duration = Duration::from_millis(250);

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
    /// What is open over the screen.
    overlay: Option<focus::Overlay>,
    /// How many overlays have been opened.
    opened: u64,
    /// Rows a scrolling overlay is moved by.
    overlay_scroll: usize,
    /// What the terminal shows, for telling what input is aimed at.
    shown: focus::Shown,
    /// The last key pressed.
    key_run: focus::KeyRun,
    /// Whether the search bar has the keyboard.
    search_active: bool,
    /// The search bar's text and cursor.
    search_input: LineInput,
    diagnosis: Option<diagnosis::Panel>,
    /// What the palette searches: the lists the screens were last sent.
    inventory: palette::Inventory,
    /// The palette's latest jumps, newest first.
    recent_jumps: VecDeque<palette::Target>,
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
    /// What came without the user since the last frame, oldest first.
    arrivals: Vec<Action>,
    /// Optional controller for live data.
    controller: Option<Controller>,
    /// Counts the controllers this session has moved on from.
    generation: u64,
    /// PII sanitizer for demo mode (None when demo mode is off).
    sanitizer: Option<Arc<Sanitizer>>,
    /// Cancellation token for the data bridge task.
    data_cancel: CancellationToken,
    /// Handle of the newest data bridge task — successors chain on it so
    /// bridge lifetimes never overlap on the same controller.
    bridge_handle: Option<tokio::task::JoinHandle<()>>,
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
    /// When the previous frame was drawn.
    last_frame: Instant,
    /// Set from launch until the first frame: when to stop waiting for data
    /// to open on.
    opening: Option<Instant>,
    /// Whether the next render tick should draw a frame.
    needs_redraw: bool,
    /// Set while a firewall policy move is in flight.
    policy_move: Arc<std::sync::atomic::AtomicBool>,
    /// In-flight work and caches for the monitoring screens.
    monitor: monitor::MonitorState,
    /// SSIDs with a write in flight. Every write reads the record, changes
    /// it, and sends it whole, so two at once on one SSID would have the
    /// second undo the first.
    ssid_writes: HashSet<unifly_api::EntityId>,
    /// In-flight work for the Networks screen's service tabs.
    services: services::ServicesState,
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
        Self::hide_host(sanitizer.as_deref(), controller.as_ref());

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
            overlay: None,
            opened: 0,
            overlay_scroll: 0,
            shown: focus::Shown::default(),
            key_run: focus::KeyRun::default(),
            search_active: false,
            search_input: LineInput::default(),
            diagnosis: None,
            inventory: palette::Inventory::default(),
            recent_jumps: VecDeque::new(),
            clipboard: None,
            copy_toast: None,
            config_path: None,
            terminal_size: (0, 0),
            hits: HitMap::default(),
            action_tx,
            action_rx,
            arrivals: Vec::new(),
            controller,
            generation: 0,
            sanitizer,
            data_cancel: CancellationToken::new(),
            bridge_handle: None,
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
            opening: None,
            needs_redraw: true,
            policy_move: Arc::default(),
            monitor: monitor::MonitorState::default(),
            ssid_writes: HashSet::new(),
            services: services::ServicesState::default(),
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

        if self.effects_enabled {
            self.opening = Some(Instant::now() + OPENING_WAIT);
        }

        let mut events = EventReader::new(Duration::from_millis(250));
        let mut clock = FrameClock::new(Instant::now());

        info!("TUI event loop started");

        let mut acknowledgement = None;
        while self.running {
            // Input goes first, so a frame shows all of what is waiting.
            let event = if clock.overdue(Instant::now()) {
                None
            } else {
                tokio::select! {
                    biased;
                    event = events.next() => match event {
                        Some(event) => Some(event),
                        None => break,
                    },
                    () = tokio::time::sleep_until(clock.due().into()) => None,
                }
            };

            if event.as_ref().is_some_and(Event::is_input) {
                clock.hurry(Instant::now());
            }
            let action = match event {
                Some(Event::Key(key, at)) => self.key_received(key, at)?,
                Some(Event::Mouse(mouse, at)) => self.mouse_received(mouse, at)?,
                Some(Event::Paste(text, at)) => self.paste_received(&text, at),
                Some(Event::Quit) => Some(Action::Quit),
                Some(Event::Resize(w, h)) => Some(Action::Resize(w, h)),
                Some(Event::Tick) => Some(Action::Tick),
                None => {
                    self.next_frame(&mut tui, &mut acknowledgement)?;
                    clock.advance(Instant::now(), self.animating());
                    None
                }
            };
            if let Some(action) = action {
                self.action_tx.send(action)?;
            }
            self.run_queued()?;
            if let Some(text) = self.clipboard.take() {
                tui.copy(&text)?;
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

    /// Take in what arrived since the last frame, and draw one if anything
    /// on it changed.
    fn next_frame(
        &mut self,
        tui: &mut Tui,
        acknowledgement: &mut Option<crate::cli::updates::Notice>,
    ) -> Result<()> {
        #[cfg(feature = "tui-graphics")]
        if crate::tui::graphics::poll_ready_charts() {
            self.needs_redraw = true;
        }
        let arriving = self.take_arrivals()?;
        if let Some(notice) = self.take_update_notice() {
            self.notices.pending_release = Some(notice.message());
            *acknowledgement = Some(notice);
            self.needs_redraw = true;
        }
        if !self.opened(Instant::now(), arriving) || !self.should_draw() {
            return Ok(());
        }
        self.draw(tui)?;
        if self.notices.pending_release.is_none()
            && let Some(pending) = acknowledgement.take()
        {
            pending.shown();
        }
        Ok(())
    }

    /// Whether the first frame can be drawn. The launch waits a moment for a
    /// nearby controller, so that what it reveals is the network and not
    /// empty panels that fill in halfway through. The first data comes in
    /// pieces, so it is all there once nothing more is `arriving`.
    fn opened(&mut self, now: Instant, arriving: bool) -> bool {
        let Some(until) = self.opening else {
            return true;
        };
        let loading = self.controller.is_some()
            && (arriving || self.connection_status != ConnectionStatus::Connected);
        if loading && now < until {
            return false;
        }
        self.opening = None;
        self.effects.start_intro();
        true
    }

    fn draw(&mut self, tui: &mut Tui) -> Result<()> {
        if std::mem::take(&mut self.repaint) {
            tui.terminal.clear()?;
        }
        tui.draw(|frame| self.render(frame))?;
        self.frame_complete(Instant::now());
        self.needs_redraw = false;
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

    pub(super) fn should_draw(&self) -> bool {
        crate::tui::render_scheduler::should_draw(self.needs_redraw, self.animating())
    }

    fn animating(&self) -> bool {
        self.effects_enabled && self.effects.is_active()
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
        app.take_arrivals().expect("nothing arrived");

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

        let mut app = App::new(None, None, false, true);
        app.active_screen = ScreenId::Dashboard;
        let status_bar = |app: &mut App| {
            let rows = app.frame(120, 24);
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

    #[test]
    fn the_launch_waits_a_moment_for_the_network_it_opens_on() {
        let start = Instant::now();
        let waiting = |controller: Option<Controller>| {
            let mut app = App::new(controller, None, true, true);
            app.opening = Some(start + OPENING_WAIT);
            app
        };

        let mut app = waiting(Some(Controller::new(
            unifly_api::ControllerConfig::default(),
        )));
        assert!(!app.opened(start, false), "not connected yet");
        app.connection_status = ConnectionStatus::Connected;
        assert!(!app.opened(start, true), "the first data is still coming");
        assert!(app.opened(start, false));
        assert!(app.effects.is_active(), "it opens with the reveal");
        assert!(app.opened(start, true), "it opens once");

        // A controller that takes longer does not keep the screen empty.
        let mut app = waiting(Some(Controller::new(
            unifly_api::ControllerConfig::default(),
        )));
        assert!(app.opened(start + OPENING_WAIT, false));

        // The setup wizard has nothing to wait for.
        assert!(waiting(None).opened(start, false));
    }
}
