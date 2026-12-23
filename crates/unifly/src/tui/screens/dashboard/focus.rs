//! Keyboard focus across the dashboard's panels, and what a panel opens.

use crossterm::event::{KeyCode, KeyEvent, MouseEvent};
use ratatui::layout::{Position, Rect};

use unifly_api::{Command, DeviceType};

use super::DashboardScreen;
use crate::tui::action::{Action, ConfirmRequest, Notice, Notification};
use crate::tui::screen::ScreenId;
use crate::tui::widgets::click::{self, Click, Hint};

/// One dashboard panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Panel {
    Traffic,
    /// Focused first, so `Enter` on a fresh dashboard opens the worst
    /// problem.
    #[default]
    Attention,
    Gateway,
    Health,
    Networks,
    Wifi,
    TopClients,
    Events,
}

impl Panel {
    /// The screen that tells this panel's full story.
    pub(super) fn screen(self) -> ScreenId {
        match self {
            Self::Traffic => ScreenId::Stats,
            Self::Attention | Self::Gateway | Self::Health => ScreenId::Devices,
            Self::Networks => ScreenId::Networks,
            Self::Wifi => ScreenId::Wifi,
            Self::TopClients => ScreenId::Clients,
            Self::Events => ScreenId::Events,
        }
    }

    /// What `Enter` does here, for the status bar.
    fn open_label(self) -> &'static str {
        match self {
            Self::Traffic => "open Stats",
            Self::Gateway => "open the gateway",
            Self::Attention | Self::Health => "open Devices",
            Self::Networks => "open Networks",
            Self::Wifi => "open WiFi",
            Self::TopClients => "open Clients",
            Self::Events => "open Events",
        }
    }
}

/// Which way a key moves focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Left,
    Right,
    Up,
    Down,
}

impl Step {
    /// How far `to` lies past `from` in this direction, or `None` when it
    /// does not.
    fn gap(self, from: Rect, to: Rect) -> Option<u16> {
        match self {
            Self::Left => from.x.checked_sub(to.right()),
            Self::Right => to.x.checked_sub(from.right()),
            Self::Up => from.y.checked_sub(to.bottom()),
            Self::Down => to.y.checked_sub(from.bottom()),
        }
    }

    /// How far `to` misses the line through `anchor` in this direction.
    fn miss(self, anchor: (u16, u16), to: Rect) -> u16 {
        let (at, start, end) = match self {
            Self::Left | Self::Right => (anchor.1, to.y, to.bottom()),
            Self::Up | Self::Down => (anchor.0, to.x, to.right()),
        };
        start.saturating_sub(at) + (at + 1).saturating_sub(end)
    }
}

impl DashboardScreen {
    pub(super) fn handle_key_input(&mut self, key: KeyEvent) -> Option<Action> {
        match key.code {
            KeyCode::Left | KeyCode::Char('h') => self.move_focus(Step::Left),
            KeyCode::Right | KeyCode::Char('l') => self.move_focus(Step::Right),
            KeyCode::Up | KeyCode::Char('k') => self.step_up_or_down(Step::Up),
            KeyCode::Down | KeyCode::Char('j') => self.step_up_or_down(Step::Down),
            KeyCode::Char('g') => self.set_focus(Panel::Traffic),
            KeyCode::Char('G') => self.set_focus(Panel::Events),
            KeyCode::Enter => return Some(self.open_panel(self.focused_panel())),
            KeyCode::Char('S') => return Some(self.request_speed_test()),
            _ => return None,
        }
        Some(Action::Invalidate)
    }

    /// The panel with keyboard focus. One that a smaller terminal has no
    /// room for hands it to the attention panel, which is always there.
    pub(super) fn focused_panel(&self) -> Panel {
        let placed = self.placed.borrow();
        if placed.is_empty() || placed.iter().any(|(panel, _)| *panel == self.focus) {
            self.focus
        } else {
            Panel::Attention
        }
    }

    fn panel_area(&self, panel: Panel) -> Option<Rect> {
        let placed = self.placed.borrow();
        placed
            .iter()
            .find(|(placed, _)| *placed == panel)
            .map(|(_, area)| *area)
    }

    /// Up and down walk the attention rows before they leave the panel.
    fn step_up_or_down(&mut self, step: Step) {
        if self.focused_panel() == Panel::Attention {
            let next = match step {
                Step::Up => self.attention.cursor.checked_sub(1),
                _ => Some(self.attention.cursor + 1)
                    .filter(|next| *next < self.attention.concerns.len()),
            };
            if let Some(next) = next {
                self.attention.select(next);
                return;
            }
        }
        self.move_focus(step);
    }

    /// Move focus to the nearest panel in a direction, as the last frame
    /// drew them, stopping at the edges.
    fn move_focus(&mut self, step: Step) {
        let Some(from) = self.panel_area(self.focused_panel()) else {
            return;
        };
        // The terminal may have been resized since the anchor was set.
        let anchor = (
            self.anchor.0.clamp(from.x, from.right().saturating_sub(1)),
            self.anchor.1.clamp(from.y, from.bottom().saturating_sub(1)),
        );
        let nearest = self
            .placed
            .borrow()
            .iter()
            .filter_map(|(panel, area)| {
                let gap = step.gap(from, *area)?;
                Some(((step.miss(anchor, *area), gap), *panel, *area))
            })
            .min_by_key(|(distance, ..)| *distance);
        let Some((_, panel, area)) = nearest else {
            return;
        };
        self.focus = panel;
        // Only the axis moved along changes, so the way back is the way in.
        self.anchor = match step {
            Step::Left | Step::Right => (area.x, anchor.1),
            Step::Up | Step::Down => (anchor.0, area.y),
        };
    }

    pub(super) fn set_focus(&mut self, panel: Panel) {
        self.focus = panel;
        if let Some(area) = self.panel_area(panel) {
            self.anchor = (area.x, area.y);
        }
    }

    /// What opening `panel` does: the attention row under the cursor, the
    /// gateway's own detail, or the panel's screen.
    pub(super) fn open_panel(&self, panel: Panel) -> Action {
        match panel {
            Panel::Attention => {
                if let Some(concern) = self.attention.selected() {
                    return concern.opens.action();
                }
            }
            Panel::Gateway => {
                if let Some(gateway) = self.gateway() {
                    return Action::ShowDevice(gateway.id.clone());
                }
            }
            _ => {}
        }
        Action::SwitchScreen(panel.screen())
    }

    pub(super) fn gateway(&self) -> Option<&std::sync::Arc<unifly_api::Device>> {
        self.devices
            .iter()
            .find(|device| device.device_type == DeviceType::Gateway)
    }

    /// Why a WAN speed test cannot run here, or `None` when it can.
    fn speed_test_refusal(&self) -> Option<&'static str> {
        if self.gateway().is_none() {
            return Some("A speed test needs a UniFi gateway on this site");
        }
        if !self.access.is_some_and(|access| access.session) {
            return Some("A speed test needs a direct controller session");
        }
        None
    }

    /// Ask before starting a WAN speed test, or say why one cannot run.
    fn request_speed_test(&self) -> Action {
        if let Some(refusal) = self.speed_test_refusal() {
            return Action::Notify(Notification::info(refusal));
        }
        Action::ShowConfirm(
            ConfirmRequest::new(
                "Run a WAN speed test?",
                Action::Run {
                    command: Box::new(Command::SpeedtestDevice),
                    notice: Notice::new(
                        "Starting the speed test\u{2026}",
                        "Speed test started: its result shows on the Gateway panel in about a minute",
                    ),
                },
            )
            .detail("It fills the WAN link in both directions for about a minute."),
        )
    }

    /// A tap focuses the panel under it and opens what was tapped: a row's
    /// problem, device, or client where rows are listed, else the panel's
    /// screen. The wheel walks the attention rows, which may not all fit.
    pub(super) fn handle_mouse_input(&mut self, mouse: MouseEvent) -> Option<Action> {
        if let Some(delta) = click::wheel_delta(mouse) {
            let at = Position::new(mouse.column, mouse.row);
            let over = self.panel_area(Panel::Attention)?.contains(at);
            if !over || self.attention.concerns.is_empty() {
                return None;
            }
            self.set_focus(Panel::Attention);
            self.attention
                .select(self.attention.cursor.saturating_add_signed(delta));
            return Some(Action::Invalidate);
        }
        if !click::is_left_press(mouse) {
            return None;
        }
        let at = Position::new(mouse.column, mouse.row);
        let panel = self
            .placed
            .borrow()
            .iter()
            .find(|(_, area)| area.contains(at))
            .map(|(panel, _)| *panel)?;
        self.set_focus(panel);
        let clicked = self.hits.borrow().clicked(mouse);
        match clicked {
            Some(Click::Action(action)) => return Some(action),
            Some(Click::Row(row)) => self.attention.select(row),
            _ => {}
        }
        Some(self.open_panel(panel))
    }

    pub(super) fn help_keys(&self) -> Vec<(&'static str, &'static str)> {
        let mut keys = vec![(
            "hjkl \u{2190}\u{2193}\u{2191}\u{2192}",
            "Move between panels",
        )];
        if self.focused_panel() == Panel::Attention && self.attention.concerns.len() > 1 {
            keys.push(("j/k", "Step through problems"));
        }
        keys.extend([
            ("g/G", "First / last panel"),
            ("Enter", "Open what has focus"),
            ("S", "Run a WAN speed test"),
        ]);
        keys
    }

    /// What the status bar offers: where `Enter` goes from the focused
    /// panel, and the speed test where this site can run one.
    pub(super) fn status_hints(&self) -> Vec<(u8, Hint)> {
        let panel = self.focused_panel();
        let open = match panel {
            Panel::Attention => self
                .attention
                .selected()
                .map_or(panel.open_label(), |concern| concern.opens.label()),
            Panel::Gateway if self.gateway().is_none() => Panel::Health.open_label(),
            _ => panel.open_label(),
        };
        let mut hints = vec![(0, Hint::button("Enter", open, KeyCode::Enter))];
        if self.speed_test_refusal().is_none() {
            hints.push((1, Hint::button("S", "speed test", click::char_key('S'))));
        }
        hints
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::sync::Arc;

    use crossterm::event::{KeyCode, KeyEvent};
    use serde_json::json;
    use unifly_api::{Client, Command, Device, DeviceState};

    use super::Panel;
    use crate::tui::action::{Access, Action};
    use crate::tui::component::Component;
    use crate::tui::screen::ScreenId;
    use crate::tui::screens::dashboard::DashboardScreen;
    use crate::tui::table::render_lines;
    use crate::tui::widgets::click::{click_label, hint_text};

    pub(in crate::tui::screens::dashboard) fn device(
        name: &str,
        mac: &str,
        device_type: &str,
    ) -> Arc<Device> {
        Arc::new(
            serde_json::from_value(json!({
                "id": format!("id-{name}"), "mac": mac, "ip": "10.0.0.2", "wan_ipv6": null,
                "name": name, "model": "UniFi", "device_type": device_type,
                "state": "Online", "firmware_version": null, "firmware_updatable": false,
                "adopted_at": null, "provisioned_at": null, "last_seen": null,
                "serial": null, "supported": true, "ports": [], "radios": [],
                "uplink_device_id": null, "uplink_device_mac": null,
                "has_switching": false, "has_access_point": false, "stats": {},
                "client_count": 3, "origin": null
            }))
            .expect("device fixture should deserialize"),
        )
    }

    /// A wireless client that has moved `bytes` in total.
    pub(in crate::tui::screens::dashboard) fn client(
        name: &str,
        mac: &str,
        bytes: u64,
    ) -> Arc<Client> {
        let mut client: Client = unifly_api::integration_types::ClientResponse {
            id: uuid::Uuid::new_v4(),
            name: name.to_owned(),
            client_type: "WIRELESS".to_owned(),
            ip_address: Some("192.168.1.10".to_owned()),
            connected_at: None,
            uplink_device_id: None,
            mac_address: Some(mac.to_owned()),
            access: json!({ "type": "DEFAULT" }),
        }
        .into();
        client.id = unifly_api::EntityId::Legacy(format!("id-{name}"));
        client.tx_bytes = Some(bytes / 2);
        client.rx_bytes = Some(bytes / 2);
        Arc::new(client)
    }

    fn press(screen: &mut DashboardScreen, code: KeyCode) -> Option<Action> {
        screen.handle_key_event(KeyEvent::from(code)).expect("key")
    }

    fn connected() -> DashboardScreen {
        let mut screen = DashboardScreen::new();
        screen.focused = true;
        screen.update(&Action::Connected).expect("connected");
        screen
            .update(&Action::AccessUpdated(Access {
                integration: true,
                session: true,
                live_events: true,
            }))
            .expect("access");
        screen
            .update(&Action::DevicesUpdated(Arc::new(vec![
                device("gw", "00:00:00:00:00:01", "Gateway"),
                device("ap-loft", "00:00:00:00:00:02", "AccessPoint"),
            ])))
            .expect("devices");
        screen
    }

    fn draw(screen: &DashboardScreen, width: u16, height: u16) -> Vec<String> {
        render_lines(width, height, |frame, area| screen.render(frame, area))
    }

    /// Two devices to look at, on a dashboard drawn once at this size.
    fn troubled(width: u16, height: u16) -> DashboardScreen {
        let mut screen = connected();
        let mut devices = (*screen.devices).clone();
        for (index, state) in [(0, DeviceState::Updating), (1, DeviceState::Offline)] {
            Arc::make_mut(&mut devices[index]).state = state;
        }
        screen
            .update(&Action::DevicesUpdated(Arc::new(devices)))
            .expect("devices");
        draw(&screen, width, height);
        screen
    }

    #[test]
    fn focus_moves_to_the_panel_in_that_direction_and_back_the_same_way() {
        let mut screen = connected();
        draw(&screen, 140, 40);
        assert_eq!(screen.focus, Panel::Attention, "the worst news comes first");

        let mut walk = |steps: &[(KeyCode, Panel)]| {
            for (index, (key, panel)) in steps.iter().enumerate() {
                press(&mut screen, *key);
                assert_eq!(screen.focus, *panel, "step {index}: {key:?}");
            }
        };
        walk(&[
            (KeyCode::Char('h'), Panel::Traffic),
            (KeyCode::Left, Panel::Traffic),
            (KeyCode::Down, Panel::Gateway),
            (KeyCode::Char('l'), Panel::Health),
            (KeyCode::Right, Panel::Networks),
            (KeyCode::Right, Panel::Networks),
            (KeyCode::Char('j'), Panel::TopClients),
        ]);
        // Through a panel as wide as the screen and back, the way back is
        // the way in, whatever sideways keys were pressed on it.
        walk(&[
            (KeyCode::Down, Panel::Events),
            (KeyCode::Char('l'), Panel::Events),
            (KeyCode::Left, Panel::Events),
            (KeyCode::Char('k'), Panel::TopClients),
            (KeyCode::Up, Panel::Networks),
            (KeyCode::Up, Panel::Attention),
        ]);
        walk(&[
            (KeyCode::Char('g'), Panel::Traffic),
            (KeyCode::Char('G'), Panel::Events),
            (KeyCode::Up, Panel::Wifi),
        ]);
    }

    #[test]
    fn every_panel_can_be_reached_from_the_first_with_the_arrows() {
        for (width, height) in [(80, 22), (80, 50), (120, 34), (185, 50)] {
            let mut screen = connected();
            draw(&screen, width, height);
            let placed: Vec<Panel> = screen
                .placed
                .borrow()
                .iter()
                .map(|(panel, _)| *panel)
                .collect();
            let mut seen = vec![screen.focus];
            let mut next = 0;
            while let Some(from) = seen.get(next).copied() {
                next += 1;
                for key in [KeyCode::Up, KeyCode::Down, KeyCode::Left, KeyCode::Right] {
                    screen.set_focus(from);
                    press(&mut screen, key);
                    if !seen.contains(&screen.focus) {
                        seen.push(screen.focus);
                    }
                }
            }
            for panel in placed {
                assert!(seen.contains(&panel), "{width}x{height}: {panel:?}");
            }
        }
    }

    #[test]
    fn a_panel_a_smaller_terminal_has_no_room_for_gives_up_focus() {
        let mut screen = connected();
        draw(&screen, 140, 40);
        screen.set_focus(Panel::Networks);

        let rows = draw(&screen, 80, 22);
        let marked = rows
            .iter()
            .any(|row| row.contains("\u{25B8} Needs attention"));
        assert!(marked, "{}", rows.join("\n"));
        press(&mut screen, KeyCode::Up);
        assert_eq!(screen.focus, Panel::Traffic, "movement starts there too");
    }

    #[test]
    fn up_and_down_walk_the_problems_before_they_leave_the_panel() {
        let mut screen = troubled(140, 40);
        let opened = |screen: &mut DashboardScreen| match press(screen, KeyCode::Enter) {
            Some(Action::ShowDevice(id)) => id.to_string(),
            other => panic!("expected a device, got {other:?}"),
        };
        assert_eq!(opened(&mut screen), "id-ap-loft", "the offline one leads");
        assert!(hint_text(&screen.hints()).starts_with("Enter open the device"));

        press(&mut screen, KeyCode::Char('j'));
        assert_eq!(screen.focus, Panel::Attention);
        assert_eq!(opened(&mut screen), "id-gw");

        press(&mut screen, KeyCode::Char('j'));
        assert_eq!(screen.focus, Panel::Health);
        press(&mut screen, KeyCode::Char('k'));
        assert_eq!(opened(&mut screen), "id-gw", "the cursor stayed put");
    }

    #[test]
    fn a_panel_left_scrolled_shows_the_worst_problem_again() {
        let mut screen = connected();
        let alarms = (0..4).map(|index| {
            serde_json::from_value(json!({
                "id": index.to_string(), "timestamp": "2026-10-12T08:00:00Z",
                "category": "Device", "severity": if index == 0 { "Error" } else { "Warning" },
                "message": format!("alarm {index}"), "archived": false,
                "device_mac": null, "site_id": null
            }))
            .expect("alarm fixture")
        });
        screen
            .update(&Action::AlarmsLoaded(Arc::new(alarms.collect())))
            .expect("alarms");
        let shows_worst = |screen: &DashboardScreen| {
            let rows = draw(screen, 80, 22);
            rows.iter().any(|row| row.contains("alarm 0"))
        };
        assert!(shows_worst(&screen));
        for _ in 0..3 {
            press(&mut screen, KeyCode::Down);
        }
        assert!(!shows_worst(&screen), "the view follows the cursor");
        press(&mut screen, KeyCode::Down);
        assert_eq!(screen.focus, Panel::Gateway);
        assert!(shows_worst(&screen));
    }

    #[test]
    fn the_wheel_and_a_tap_reach_problems_the_panel_has_no_room_for() {
        let mut screen = troubled(80, 22);
        let rows = draw(&screen, 80, 22);
        let mut wheel = click_label(&rows, "ap-loft is offline", "ap-loft");
        wheel.kind = crossterm::event::MouseEventKind::ScrollDown;
        screen.handle_mouse_event(wheel).expect("wheel");
        assert_eq!(screen.attention.cursor, 1);

        let tapped = screen
            .handle_mouse_event(click_label(&rows, "gw is updating", "gw is"))
            .expect("click");
        assert!(
            matches!(&tapped, Some(Action::ShowDevice(id)) if id.to_string() == "id-gw"),
            "{tapped:?}"
        );
    }

    #[test]
    fn enter_opens_the_focused_panels_screen_and_the_gateway_itself() {
        let mut screen = connected();
        draw(&screen, 140, 40);
        screen.set_focus(Panel::Gateway);
        let gateway = press(&mut screen, KeyCode::Enter);
        assert!(
            matches!(&gateway, Some(Action::ShowDevice(id)) if id.to_string() == "id-gw"),
            "{gateway:?}"
        );

        for (panel, target) in [
            (Panel::Traffic, ScreenId::Stats),
            (Panel::Attention, ScreenId::Devices),
            (Panel::Health, ScreenId::Devices),
            (Panel::Networks, ScreenId::Networks),
            (Panel::Wifi, ScreenId::Wifi),
            (Panel::TopClients, ScreenId::Clients),
            (Panel::Events, ScreenId::Events),
        ] {
            screen.set_focus(panel);
            let opened = press(&mut screen, KeyCode::Enter);
            assert!(
                matches!(opened, Some(Action::SwitchScreen(screen)) if screen == target),
                "{panel:?}: {opened:?}"
            );
        }
    }

    #[test]
    fn the_focused_panel_is_marked_and_the_status_bar_names_what_enter_opens() {
        let mut screen = connected();
        let marked = |screen: &DashboardScreen, title: &str| {
            let title = format!("\u{25B8} {title}");
            draw(screen, 120, 40).iter().any(|row| row.contains(&title))
        };

        assert!(marked(&screen, "Needs attention"));
        press(&mut screen, KeyCode::Char('g'));
        assert!(marked(&screen, "WAN Traffic"));
        assert_eq!(hint_text(&screen.hints()), "Enter open Stats  S speed test");

        press(&mut screen, KeyCode::Down);
        assert!(marked(&screen, "Gateway"));
        assert!(!marked(&screen, "WAN Traffic"));
        assert!(hint_text(&screen.hints()).starts_with("Enter open the gateway"));

        // An unfocused dashboard marks nothing.
        screen.focused = false;
        assert!(!marked(&screen, ""));
    }

    #[test]
    fn help_offers_the_problem_cursor_only_where_there_are_problems() {
        let explains = |screen: &DashboardScreen| {
            let rows = screen.help();
            rows.iter().any(|(keys, _)| *keys == "j/k")
        };
        let mut screen = troubled(140, 40);
        assert!(explains(&screen));
        press(&mut screen, KeyCode::Char('g'));
        assert!(!explains(&screen), "the chart has focus");
        assert!(!explains(&connected()));
    }

    #[test]
    fn the_screen_draws_no_hint_row_and_the_panels_take_it() {
        let screen = connected();
        let rows = render_lines(103, 40, |frame, area| screen.render(frame, area));
        let text = rows.join("\n");
        for gone in ["hjkl focus", "speed test", "Enter for the full log"] {
            assert!(!text.contains(gone), "{gone:?} is still drawn:\n{text}");
        }
        // The Recent Events frame closes on the last row.
        assert!(rows[rows.len() - 1].contains('\u{2570}'), "{text}");
    }

    #[test]
    fn the_speed_test_is_offered_only_where_one_can_run() {
        let mut screen = connected();
        assert!(hint_text(&screen.hints()).contains("S speed test"));

        screen
            .update(&Action::AccessUpdated(Access {
                integration: true,
                session: false,
                live_events: false,
            }))
            .expect("access");
        assert_eq!(hint_text(&screen.hints()), "Enter open Devices");

        // Without a gateway its panel opens the device list instead.
        let mut screen = connected();
        screen
            .update(&Action::DevicesUpdated(Arc::new(vec![device(
                "ap-loft",
                "00:00:00:00:00:02",
                "AccessPoint",
            )])))
            .expect("devices");
        screen.set_focus(Panel::Gateway);
        assert_eq!(hint_text(&screen.hints()), "Enter open Devices");
    }

    #[test]
    fn a_tapped_row_opens_its_access_point_or_client() {
        let mut screen = connected();
        screen
            .update(&Action::ClientsUpdated(Arc::new(vec![
                client("nas-vault", "00:00:00:00:10:01", 9_000_000),
                client("render-03", "00:00:00:00:10:02", 5_000_000),
            ])))
            .expect("clients");
        let rows = render_lines(140, 40, |frame, area| screen.render(frame, area));

        let ap = screen
            .handle_mouse_event(click_label(&rows, "ap-loft", "ap-loft"))
            .expect("click");
        assert!(
            matches!(&ap, Some(Action::ShowDevice(id)) if id.to_string() == "id-ap-loft"),
            "{ap:?}"
        );
        assert_eq!(screen.focus, Panel::Wifi, "the tapped panel takes focus");

        let client = screen
            .handle_mouse_event(click_label(&rows, "render-03", "render-03"))
            .expect("click");
        assert!(
            matches!(&client, Some(Action::ShowClient(id)) if id.to_string() == "id-render-03"),
            "{client:?}"
        );

        let health = screen
            .handle_mouse_event(click_label(&rows, "Health", "Health"))
            .expect("click");
        assert!(
            matches!(health, Some(Action::SwitchScreen(ScreenId::Devices))),
            "{health:?}"
        );
    }

    #[test]
    fn a_speed_test_asks_first_and_explains_when_it_cannot_run() {
        let mut screen = connected();
        let asked = press(&mut screen, KeyCode::Char('S'));
        let Some(Action::ShowConfirm(confirm)) = asked else {
            panic!("expected a confirmation, got {asked:?}");
        };
        assert!(confirm.prompt.contains("speed test"));
        assert!(confirm.detail.is_some(), "the cost is spelled out");
        let Action::Run { command, notice } = *confirm.action else {
            panic!("expected a command");
        };
        assert!(matches!(*command, Command::SpeedtestDevice));
        // No controller event reports a speed test, so none is promised.
        assert!(!notice.done.contains("event"), "{}", notice.done);
        assert!(notice.done.contains("Gateway panel"), "{}", notice.done);

        screen
            .update(&Action::AccessUpdated(Access {
                integration: true,
                session: false,
                live_events: false,
            }))
            .expect("access");
        let refused = press(&mut screen, KeyCode::Char('S'));
        assert!(matches!(refused, Some(Action::Notify(_))), "{refused:?}");

        let mut no_gateway = connected();
        no_gateway
            .update(&Action::DevicesUpdated(Arc::new(vec![device(
                "ap-loft",
                "00:00:00:00:00:02",
                "AccessPoint",
            )])))
            .expect("devices");
        let refused = press(&mut no_gateway, KeyCode::Char('S'));
        assert!(matches!(refused, Some(Action::Notify(_))), "{refused:?}");
    }
}
