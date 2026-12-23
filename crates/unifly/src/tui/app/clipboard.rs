//! `y` and `Y`: copy the selection's address, name, or ID.

use super::App;
use crate::tui::action::{Action, Notification};
use crate::tui::copy::Copyable;

impl App {
    /// What the active screen's selection offers to copy, the most useful
    /// first. A redacting session offers only what its screens draw.
    pub(super) fn copyable(&self) -> Vec<Copyable> {
        if let Some(panel) = &self.diagnosis {
            return panel.copyable();
        }
        let mut offered = self
            .screens
            .get(&self.active_screen)
            .map(|screen| screen.copyable())
            .unwrap_or_default();
        offered.retain(|copy| copy.drawn || self.sanitizer.is_none());
        offered
    }

    /// What the key for the selection's value `index` does: copy it as it
    /// is now, or say what can be copied.
    pub(super) fn copy_key(&self, index: usize) -> Action {
        let mut offered = self.copyable();
        if index < offered.len() {
            return Action::Copy(offered.swap_remove(index));
        }
        Action::Notify(Notification::info(offered.first().map_or_else(
            || "Nothing is selected to copy".to_owned(),
            |first| format!("Only the {} can be copied here", first.what),
        )))
    }

    /// Copy a value, and say what was copied. The run loop sends it to the
    /// terminal between two frames.
    pub(super) fn copy(&mut self, copied: &Copyable) {
        let Copyable {
            what,
            value,
            unsaid,
            ..
        } = copied;
        // The same text goes to the clipboard and into the toast, so a
        // redacted session cannot copy what it does not say.
        let text = self.shown_text(value);
        let said = if *unsaid {
            format!("Copied the {what}")
        } else {
            format!("Copied {what} {text}")
        };
        // Only the last copy is on the clipboard, so its toast takes over
        // from the one before.
        self.copy_toast = self
            .notices
            .show_over(self.copy_toast, Notification::success(said));
        self.clipboard = Some(text);
    }

    /// The help row for `y` and `Y`, naming what they copy right now.
    pub(super) fn copy_help(&self) -> Option<(&'static str, String)> {
        let offered = self.copyable();
        let first = offered.first()?.what;
        Some(match offered.get(1) {
            Some(second) => ("y  Y", format!("Copy {first} / {}", second.what)),
            None => ("y", format!("Copy {first}")),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use serde_json::json;

    use super::*;
    use crate::sanitizer::Sanitizer;
    use crate::tui::action::ConfirmRequest;
    use crate::tui::screen::ScreenId;
    use crate::tui::screens::devices::fixtures;
    use crate::tui::table::render_lines;

    const NETWORK_ID: &str = "11111111-1111-1111-1111-111111111111";

    /// One device, client, and network, on `screen`.
    fn app_on(screen: ScreenId, sanitizer: Option<Arc<Sanitizer>>) -> App {
        let mut app = App::new(None, sanitizer, false, true);
        for update in [
            Action::DevicesUpdated(Arc::new(vec![fixtures::device(2, "sw-core", &json!({}))])),
            Action::ClientsUpdated(Arc::new(vec![fixtures::client(7, "printer", &json!({}))])),
            Action::NetworksUpdated(Arc::new(vec![fixtures::network(NETWORK_ID, "IoT", 40)])),
        ] {
            app.process_action(&update).expect("update");
        }
        app.active_screen = screen;
        app
    }

    /// Press `key` and return what it put on the clipboard.
    fn press(app: &mut App, key: char) -> Option<String> {
        frame(app);
        let shift = if key.is_uppercase() {
            KeyModifiers::SHIFT
        } else {
            KeyModifiers::NONE
        };
        if let Some(action) = app
            .handle_key_event(KeyEvent::new(KeyCode::Char(key), shift))
            .expect("key")
        {
            app.process_action(&action).expect("action");
        }
        app.clipboard.take()
    }

    fn frame(app: &mut App) -> String {
        render_lines(170, 30, |frame, _| app.render(frame)).join("\n")
    }

    #[test]
    fn y_copies_the_address_and_shift_y_the_next_identifier() {
        let mut app = app_on(ScreenId::Devices, None);
        assert_eq!(press(&mut app, 'y').as_deref(), Some("10.40.0.2"));
        assert!(frame(&mut app).contains("Copied IP 10.40.0.2"));
        assert_eq!(press(&mut app, 'Y').as_deref(), Some("aa:bb:cc:dd:ee:02"));
        assert_eq!(app.notices.messages(), ["Copied MAC aa:bb:cc:dd:ee:02"]);

        let mut app = app_on(ScreenId::Clients, None);
        assert_eq!(press(&mut app, 'y').as_deref(), Some("10.40.20.7"));

        // The fixture network has no subnet, so its name is what it is
        // known by.
        let mut app = app_on(ScreenId::Networks, None);
        assert_eq!(press(&mut app, 'y').as_deref(), Some("IoT"));
        assert_eq!(press(&mut app, 'Y').as_deref(), Some(NETWORK_ID));
    }

    #[test]
    fn nothing_selected_says_so_and_offers_no_key() {
        let mut app = app_on(ScreenId::Dashboard, None);
        assert_eq!(press(&mut app, 'y'), None);
        let drawn = frame(&mut app);
        assert!(drawn.contains("Nothing is selected to copy"), "{drawn}");
        assert!(!drawn.contains("y copy"));
        assert_eq!(app.copy_help(), None);

        app.active_screen = ScreenId::Clients;
        assert!(frame(&mut app).contains("y copy"));
        assert_eq!(app.copy_help(), Some(("y  Y", "Copy IP / MAC".to_owned())));
    }

    #[test]
    fn a_question_or_a_form_keeps_the_letter() {
        let mut app = app_on(ScreenId::Devices, None);
        app.open_confirm(&ConfirmRequest::new("Go on?", Action::Invalidate));
        assert_eq!(press(&mut app, 'y'), None);
        assert!(app.asked().is_none(), "it answered the question");

        let mut app = app_on(ScreenId::Networks, None);
        press(&mut app, 'e');
        assert!(app.active_screen_captures_input());
        assert_eq!(press(&mut app, 'y'), None);
    }

    /// An ID has no stand-in, because no screen draws it.
    #[test]
    fn a_redacting_session_copies_only_what_it_draws() {
        let sanitizer = Arc::new(Sanitizer::new(&crate::config::DemoConfig {
            enabled: true,
            redact_macs: true,
            ..Default::default()
        }));
        let mut app = app_on(ScreenId::Networks, Some(Arc::clone(&sanitizer)));
        assert!(press(&mut app, 'y').is_some());
        assert_eq!(press(&mut app, 'Y'), None);
        assert!(frame(&mut app).contains("Only the name can be copied here"));

        // A value that reaches a screen unredacted still leaves as its
        // stand-in, the same one the toast shows.
        let mut app = app_on(ScreenId::Devices, Some(sanitizer));
        let copied = press(&mut app, 'Y').expect("a MAC");
        assert_ne!(copied, "aa:bb:cc:dd:ee:02");
        assert!(frame(&mut app).contains(&format!("Copied MAC {copied}")));
    }

    /// The code is on the clipboard for a guest. Toasts and the history
    /// behind them outlast that, so neither repeats it.
    #[tokio::test]
    async fn a_copied_voucher_code_is_said_nowhere() {
        use crate::tui::action::NetworksSubTab;
        use unifly_api::{Controller, DemoFleetOptions};

        let demo = Controller::demo(DemoFleetOptions::default());
        demo.connect().await.expect("demo");
        let mut app = App::new(None, None, false, true);
        app.active_screen = ScreenId::Networks;
        for action in [
            Action::VouchersUpdated(demo.vouchers_snapshot()),
            Action::NetworksSubTab(NetworksSubTab::Vouchers),
        ] {
            app.process_action(&action).expect("vouchers");
        }
        let code = press(&mut app, 'y').expect("the code is copied");
        assert!(
            demo.vouchers_snapshot()
                .iter()
                .any(|voucher| voucher.code == code)
        );
        assert_eq!(app.notices.messages(), ["Copied the voucher code"]);
        press(&mut app, 'n');
        let history = frame(&mut app);
        assert!(history.contains("Copied the voucher code"), "{history}");
        assert!(!format!("{:?}", app.notices).contains(&code));
    }

    #[tokio::test]
    async fn every_list_offers_its_row_and_never_a_secret() {
        use crate::tui::action::{Access, FirewallSubTab, NetworksSubTab, WifiSubTab};
        use unifly_api::{Controller, DemoFleetOptions};

        let controller = Controller::demo(DemoFleetOptions::default());
        controller.connect().await.expect("demo");
        let mut app = App::new(None, None, false, true);
        for update in [
            Action::AccessUpdated(Access {
                integration: true,
                session: true,
                live_events: true,
            }),
            Action::DevicesUpdated(controller.devices_snapshot()),
            Action::ClientsUpdated(controller.clients_snapshot()),
            Action::NetworksUpdated(controller.networks_snapshot()),
            Action::DnsPoliciesUpdated(controller.dns_policies_snapshot()),
            Action::VouchersUpdated(controller.vouchers_snapshot()),
            Action::WifiBroadcastsUpdated(controller.wifi_broadcasts_snapshot()),
            Action::FirewallZonesUpdated(controller.firewall_zones_snapshot()),
            Action::FirewallPoliciesUpdated(controller.firewall_policies_snapshot()),
            Action::AclRulesUpdated(controller.acl_rules_snapshot()),
            Action::NatPoliciesUpdated(controller.nat_policies_snapshot()),
        ] {
            app.process_action(&update).expect("update");
        }
        let mut offers = |screen, open: Option<Action>| -> Vec<&'static str> {
            app.active_screen = screen;
            if let Some(action) = open {
                app.process_action(&action).expect("open");
            }
            app.copyable().iter().map(|copy| copy.what).collect()
        };
        for (tab, wanted) in [
            (NetworksSubTab::Networks, ["subnet", "ID"]),
            (NetworksSubTab::Dns, ["name", "answer"]),
            (NetworksSubTab::Vouchers, ["voucher code", "ID"]),
        ] {
            let open = Some(Action::NetworksSubTab(tab));
            assert_eq!(offers(ScreenId::Networks, open), wanted, "{tab:?}");
        }
        for tab in FirewallSubTab::ALL {
            let open = Some(Action::FirewallSubTab(tab));
            assert_eq!(offers(ScreenId::Firewall, open), ["name", "ID"], "{tab:?}");
        }
        for (tab, wanted) in [
            (WifiSubTab::Overview, ["IP", "MAC"]),
            (WifiSubTab::Clients, ["IP", "MAC"]),
            (WifiSubTab::Roaming, ["IP", "MAC"]),
            (WifiSubTab::Ssids, ["SSID", "ID"]),
        ] {
            let open = Some(Action::WifiSubTab(tab));
            assert_eq!(offers(ScreenId::Wifi, open), wanted, "{tab:?}");
        }
    }
}
