//! What holds on every sub-tab alike.

use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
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

    /// One whose names take two cells a letter, none, or are not there.
    fn odd(mut self) -> Self {
        const NAMES: [&str; 6] = [
            "東京スタジオの録音室とその隣の編集室",
            "e\u{301}\u{323}\u{302}e\u{301}\u{323}\u{302} Zoe\u{308}",
            "\u{301}\u{200d}\u{200b}",
            "\u{1F469}\u{200D}\u{1F469}\u{200D}\u{1F467} 家",
            "شبكة الضيوف في الطابق الأول",
            "",
        ];
        fn renamed<T: Clone>(
            held: &Arc<Vec<Arc<T>>>,
            rename: impl Fn(&mut T, String),
        ) -> Arc<Vec<Arc<T>>> {
            let rename = |(index, row): (usize, &Arc<T>)| {
                let mut row = T::clone(row);
                rename(&mut row, NAMES[index % NAMES.len()].to_owned());
                Arc::new(row)
            };
            Arc::new(held.iter().enumerate().map(rename).collect())
        }
        for update in &mut self.updates {
            *update = match update {
                Action::NetworksUpdated(held) => {
                    Action::NetworksUpdated(renamed(held, |row, name| row.name = name))
                }
                Action::FirewallZonesUpdated(held) => {
                    Action::FirewallZonesUpdated(renamed(held, |row, name| row.name = name))
                }
                Action::ClientsUpdated(held) => {
                    Action::ClientsUpdated(renamed(held, |row, name| row.name = Some(name)))
                }
                Action::DnsPoliciesUpdated(held) => {
                    Action::DnsPoliciesUpdated(renamed(held, |row, name| {
                        row.value.clone_from(&name);
                        row.domain = name;
                    }))
                }
                Action::VouchersUpdated(held) => {
                    Action::VouchersUpdated(renamed(held, |row, name| row.name = Some(name)))
                }
                Action::VpnFetched(Ok(vpn)) => {
                    let mut vpn = VpnInventory::clone(vpn);
                    let mut names = NAMES.iter().cycle().map(|name| (*name).to_owned());
                    let mut next = || names.next().unwrap_or_default();
                    vpn.servers.iter_mut().for_each(|row| row.name = next());
                    vpn.clients.iter_mut().for_each(|row| row.name = next());
                    for tunnel in &mut vpn.site_to_site {
                        tunnel.name = next();
                        tunnel.remote_host = Some(next());
                    }
                    for peer in vpn.peers.iter_mut().flatten() {
                        peer.name = next();
                    }
                    Action::VpnFetched(Ok(Arc::new(vpn)))
                }
                _ => continue,
            };
        }
        self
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

/// Draw a sub-tab at every height a terminal can have, with its details
/// and its form, and press its keys there. A release build aborts on a
/// panic, so a row too few would end the session.
async fn draw_at_every_size(sub_tab: NetworksSubTab) {
    use KeyCode::{BackTab, Backspace, Char, Enter, Esc, Left, Null, Right, Tab};
    // Each row is drawn once, after its last key. The first field takes
    // text the terminal has trouble with, and `Enter` refuses the draft.
    let form = [
        vec![Char('家'), Char('\u{301}'), Left, Right, Tab, Char(' ')],
        vec![Char('9'), Backspace, BackTab, BackTab, Enter],
        vec![Esc],
    ];
    let mut steps = vec![
        vec![Null],
        vec![Char('E'), Char('D'), Char('R'), Enter],
        vec![Char('G'), Char('k'), Char('E'), Char('D'), Char('R')],
        vec![Char('g'), Char('j'), Esc],
    ];
    for open in ['c', 'e'] {
        steps.push(vec![Char(open)]);
        steps.extend(form.clone());
    }
    for site in [Site::empty(), Site::demo().await, Site::demo().await.odd()] {
        let mut screen = site.screen(sub_tab);
        for width in [1, 9, 24, 80, 185] {
            for height in 1..=60 {
                let backend = TestBackend::new(width, height);
                let mut terminal = Terminal::new(backend).expect("test terminal");
                for keys in &steps {
                    for key in keys {
                        press(&mut screen, *key);
                    }
                    terminal
                        .draw(|frame| screen.render(frame, frame.area()))
                        .expect("draw");
                }
                assert!(screen.form.is_none(), "every form was closed");
            }
        }
    }
}

#[tokio::test]
async fn the_networks_draw_at_every_size() {
    draw_at_every_size(NetworksSubTab::Networks).await;
}

#[tokio::test]
async fn the_dns_records_draw_at_every_size() {
    draw_at_every_size(NetworksSubTab::Dns).await;
}

#[tokio::test]
async fn the_vpns_draw_at_every_size() {
    draw_at_every_size(NetworksSubTab::Vpn).await;
}

#[tokio::test]
async fn the_vouchers_draw_at_every_size() {
    draw_at_every_size(NetworksSubTab::Vouchers).await;
}
