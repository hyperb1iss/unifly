//! What holds on every sub-tab alike.

use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use unifly_api::{Controller, DemoFleetOptions, VpnInventory};

use super::NetworksScreen;
use crate::tui::action::{Access, Action, NetworksSubTab};
use crate::tui::component::Component;
use crate::tui::widgets::click::{self, Hint};

const FULL: Access = Access {
    integration: true,
    session: true,
    live_events: true,
};

fn press(screen: &mut NetworksScreen, code: KeyCode) -> Option<Action> {
    screen.handle_key_input(KeyEvent::new(code, KeyModifiers::NONE))
}

/// Everything the four sub-tabs show.
struct Site {
    updates: Vec<Action>,
}

impl Site {
    async fn demo() -> Self {
        let demo = Controller::demo(DemoFleetOptions::default());
        demo.connect().await.expect("demo fleet connects");
        let vpn = demo.vpn_inventory().await.expect("VPNs");
        Self {
            updates: vec![
                Action::AccessUpdated(FULL),
                Action::DevicesUpdated(demo.devices_snapshot()),
                Action::FirewallZonesUpdated(demo.firewall_zones_snapshot()),
                Action::NetworksUpdated(demo.networks_snapshot()),
                Action::ClientsUpdated(demo.clients_snapshot()),
                Action::HealthUpdated(demo.site_health().borrow().clone()),
                Action::DnsPoliciesUpdated(demo.dns_policies_snapshot()),
                Action::VouchersUpdated(demo.vouchers_snapshot()),
                Action::VpnFetched(Ok(Arc::new(vpn))),
            ],
        }
    }

    /// One the controller has answered for, with nothing set up on it.
    fn empty() -> Self {
        let nothing = VpnInventory::default();
        Self {
            updates: vec![
                Action::AccessUpdated(FULL),
                Action::VpnFetched(Ok(Arc::new(nothing))),
            ],
        }
    }

    fn screen(&self, sub_tab: NetworksSubTab) -> NetworksScreen {
        let mut screen = NetworksScreen::new();
        for update in &self.updates {
            screen.apply_action(update);
        }
        screen.apply_action(&Action::NetworksSubTab(sub_tab));
        screen
    }
}

/// A key is in the help and the status bar on the rows where it does
/// something, and on no other.
#[tokio::test]
async fn the_help_and_the_status_bar_name_the_keys_that_work() {
    for site in [Site::demo().await, Site::empty()] {
        for sub_tab in NetworksSubTab::ALL {
            let mut screen = site.screen(sub_tab);
            for row in 0..screen.active().len().max(1) {
                screen.active_mut().select(row);
                for key in ["e", "E", "c", "D", "R"] {
                    let helped = screen.help().iter().any(|(named, _)| *named == key);
                    let named = |hint: &(u8, Hint)| {
                        click::hint_text(std::slice::from_ref(hint)).starts_with(&format!("{key} "))
                    };
                    let hinted = screen.hints().iter().any(named);
                    let code = KeyCode::Char(key.chars().next().expect("a letter"));
                    let refused =
                        matches!(press(&mut screen, code), None | Some(Action::Notify(_)));
                    let works = screen.form.take().is_some() || !refused;
                    screen.active_mut().set_detail(false);
                    assert_eq!(
                        (helped, hinted),
                        (works, works),
                        "{key} on {sub_tab:?} row {row}"
                    );
                }
                let enter = |screen: &NetworksScreen| {
                    screen.help().iter().any(|(named, _)| *named == "Enter")
                };
                assert_eq!(enter(&screen), screen.active().len() > 0);
            }
        }
    }
}
