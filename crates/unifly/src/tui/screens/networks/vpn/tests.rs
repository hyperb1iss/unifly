use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::json;
use unifly_api::VpnInventory;

use super::super::NetworksScreen;
use crate::tui::action::{Access, Action, NetworksSubTab, ServiceWrite};
use crate::tui::component::Component;
use crate::tui::table::render_lines;
use crate::tui::widgets::click;

const FULL: Access = Access {
    integration: true,
    session: true,
    live_events: true,
};

fn vpn() -> Arc<VpnInventory> {
    let client = |id: &str, enabled: bool| {
        json!({
            "id": id, "name": id, "enabled": enabled, "vpn_type": "openvpn-client",
            "server_address": "192.0.2.88", "server_port": 1194, "local_address": null,
            "username": null, "interface": null, "route_distance": null,
        })
    };
    Arc::new(
        serde_json::from_value(json!({
            "servers": [{
                "id": "crew", "name": "Crew VPN", "enabled": true,
                "vpn_type": "wireguard-server", "local_port": 51820,
                "local_wan_ip": "203.0.113.42", "interface": "wan",
                "gateway_subnet": "10.40.99.1/24", "radius_profile_id": null,
                "exposed_to_site_vpn": null,
                "fields": { "x_wireguard_private_key": "a-key" },
            }],
            "site_to_site": [],
            "clients": [client("post-house", true), client("truck", false)],
            "peers": [], "connections": null, "ipsec_sas": null, "magic_site_to_site": null,
        }))
        .expect("VPN fixture"),
    )
}

fn press(screen: &mut NetworksScreen, code: KeyCode) -> Option<Action> {
    screen.handle_key_input(KeyEvent::new(code, KeyModifiers::NONE))
}

fn vpn_screen(access: Access) -> NetworksScreen {
    let mut screen = NetworksScreen::new();
    screen.set_focused(true);
    screen.apply_action(&Action::AccessUpdated(access));
    screen.apply_action(&Action::NetworksSubTab(NetworksSubTab::Vpn));
    screen
}

fn tick(screen: &mut NetworksScreen) -> Option<Action> {
    screen.update(&Action::Tick).expect("tick")
}

fn draw(screen: &NetworksScreen) -> String {
    render_lines(120, 24, |frame, area| screen.render(frame, area)).join("\n")
}

#[test]
fn the_tab_reads_only_while_it_is_on_screen_and_once_per_interval() {
    let mut screen = vpn_screen(FULL);
    screen.apply_action(&Action::NetworksSubTab(NetworksSubTab::Networks));
    assert!(tick(&mut screen).is_none());
    // Nothing was read, so there is no count to give.
    assert!(draw(&screen).contains("VPN "), "{}", draw(&screen));
    assert!(!draw(&screen).contains("VPN ("), "{}", draw(&screen));

    screen.apply_action(&Action::NetworksSubTab(NetworksSubTab::Vpn));
    assert!(matches!(tick(&mut screen), Some(Action::RequestVpn)));
    assert!(tick(&mut screen).is_none());
    assert!(draw(&screen).contains("Reading the VPN settings"));

    screen.apply_action(&Action::VpnFetched(Ok(vpn())));
    assert!(draw(&screen).contains("VPN (3)"), "{}", draw(&screen));
    assert!(tick(&mut screen).is_none());
    screen.apply_action(&Action::Refresh);
    assert!(matches!(tick(&mut screen), Some(Action::RequestVpn)));

    screen.set_focused(false);
    screen.apply_action(&Action::Refresh);
    assert!(tick(&mut screen).is_none());
}

#[test]
fn a_profile_without_a_session_is_told_so_and_nothing_is_asked() {
    let mut screen = vpn_screen(Access {
        session: false,
        ..FULL
    });
    assert!(tick(&mut screen).is_none());
    let text = draw(&screen);
    assert!(text.contains("need a direct controller session"), "{text}");
}

#[test]
fn a_failed_read_says_why_and_never_hides_what_was_read() {
    let mut screen = vpn_screen(FULL);
    let failed = Action::VpnFetched(Err("the controller timed out".into()));
    screen.apply_action(&failed);
    assert!(draw(&screen).contains("Could not read the VPN settings: the controller timed out"));

    screen.apply_action(&Action::VpnFetched(Ok(vpn())));
    assert!(!draw(&screen).contains("last read"));
    screen.apply_action(&failed);
    let text = draw(&screen);
    assert!(
        text.contains("Crew VPN") && text.contains("last read failed"),
        "{text}"
    );
    for width in 40..=140 {
        let text = render_lines(width, 30, |frame, area| screen.render(frame, area)).join("\n");
        let said = text.matches("last read failed").count();
        assert_eq!(said, 1, "{width} columns:\n{text}");
    }
}

/// A count of one tunnel up and none down speaks for the site's only
/// tunnel, for as long as the count is of now.
#[test]
fn a_tunnel_is_not_called_up_on_a_health_report_that_later_reads_missed() {
    let counted: unifly_api::HealthSummary = serde_json::from_value(json!({
        "subsystem": "vpn", "status": "ok", "num_adopted": null, "num_sta": null,
        "tx_bytes_r": null, "rx_bytes_r": null, "latency": null, "wan_ip": null,
        "gateways": null,
        "extra": { "site_to_site_num_active": 1, "site_to_site_num_inactive": 0 },
    }))
    .expect("health fixture");
    let mut site = VpnInventory::clone(&vpn());
    site.site_to_site = vec![
        serde_json::from_value(json!({
            "id": "branch", "name": "Branch", "enabled": true, "vpn_type": "openvpn-vpn",
            "remote_site_id": null, "local_ip": null, "interface": "wan",
            "remote_host": "198.51.100.77", "remote_vpn_subnets": [],
        }))
        .expect("tunnel fixture"),
    ];
    let site = Action::VpnFetched(Ok(Arc::new(site)));
    let state = |screen: &NetworksScreen| {
        let text = draw(screen);
        let row = text.lines().find(|line| line.contains("Branch"));
        row.unwrap_or_else(|| panic!("no tunnel:\n{text}"))
            .to_owned()
    };

    let mut screen = vpn_screen(FULL);
    screen.apply_action(&site);
    let unknown = state(&screen);
    screen.apply_action(&Action::HealthUpdated(Arc::new(vec![counted.clone()])));
    assert!(state(&screen).contains("up"), "{}", state(&screen));

    // The inventory still arrives, and is not to be read with that count.
    screen.apply_action(&Action::HealthFailed);
    assert_eq!(state(&screen), unknown);
    screen.apply_action(&site);
    assert_eq!(state(&screen), unknown);
    screen.apply_action(&Action::HealthUpdated(Arc::new(vec![counted])));
    assert!(state(&screen).contains("up"), "{}", state(&screen));
}

#[test]
fn a_site_with_no_vpn_says_so() {
    let mut screen = vpn_screen(FULL);
    let none = Action::VpnFetched(Ok(Arc::new(VpnInventory::default())));
    screen.apply_action(&none);
    assert!(draw(&screen).contains("No VPN is set up on this site"));
}

#[test]
fn only_a_client_connection_that_is_on_can_be_restarted() {
    let mut screen = vpn_screen(FULL);
    screen.apply_action(&Action::VpnFetched(Ok(vpn())));
    // The server, then the client that is on, then the one that is off.
    assert_eq!(click::hint_text(&screen.hints()), "Enter detail");
    assert!(matches!(
        press(&mut screen, KeyCode::Char('R')),
        Some(Action::Notify(_))
    ));

    press(&mut screen, KeyCode::Char('j'));
    assert_eq!(click::hint_text(&screen.hints()), "Enter detail  R restart");
    let Some(Action::ShowConfirm(confirm)) = press(&mut screen, KeyCode::Char('R')) else {
        panic!("a restart asks first");
    };
    assert_eq!(confirm.prompt, "Restart the VPN connection post-house?");
    let Action::ServiceWrite(ServiceWrite::RestartVpn { id, .. }) = confirm.action.as_ref() else {
        panic!("{:?}", confirm.action);
    };
    assert_eq!(id.to_string(), "post-house");

    press(&mut screen, KeyCode::Char('j'));
    assert_eq!(click::hint_text(&screen.hints()), "Enter detail");
    let Some(Action::Notify(refusal)) = press(&mut screen, KeyCode::Char('R')) else {
        panic!("a connection that is off is refused");
    };
    assert!(refusal.message.contains("truck is switched off"));
}

#[test]
fn a_row_copies_where_it_is_reached_or_its_name() {
    let mut screen = vpn_screen(FULL);
    assert_eq!(screen.copyable(), []);
    screen.apply_action(&Action::VpnFetched(Ok(vpn())));
    let copied = |screen: &NetworksScreen| -> Vec<(&str, String)> {
        let offered = screen.copyable();
        offered.into_iter().map(|c| (c.what, c.value)).collect()
    };
    assert_eq!(
        copied(&screen),
        [
            ("address", "203.0.113.42:51820".to_owned()),
            ("ID", "crew".to_owned())
        ]
    );
    let mut anywhere = VpnInventory::clone(&vpn());
    anywhere.servers[0].local_wan_ip = Some("any".into());
    screen.apply_action(&Action::VpnFetched(Ok(Arc::new(anywhere))));
    assert_eq!(copied(&screen)[0], ("name", "Crew VPN".to_owned()));
}

#[test]
fn a_detail_shows_the_typed_fields_and_no_key() {
    let mut screen = vpn_screen(FULL);
    screen.apply_action(&Action::VpnFetched(Ok(vpn())));
    press(&mut screen, KeyCode::Enter);
    let text = draw(&screen);
    for shown in ["Listens on", "203.0.113.42:51820", "VPN subnet"] {
        assert!(text.contains(shown), "missing {shown}:\n{text}");
    }
    assert!(!text.contains("a-key"), "{text}");
}

#[test]
fn a_new_controller_drops_the_old_ones_vpns() {
    let mut screen = vpn_screen(FULL);
    screen.apply_action(&Action::VpnFetched(Ok(vpn())));
    screen.apply_action(&Action::ControllerChanged);
    let text = draw(&screen);
    assert!(
        !text.contains("Crew VPN") && text.contains("Waiting"),
        "{text}"
    );
}
