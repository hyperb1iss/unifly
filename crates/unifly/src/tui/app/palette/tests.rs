use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use serde_json::json;
use unifly_api::{Controller, DemoFleetOptions, EntityId};

use super::{Palette, Query, Target};
use crate::sanitizer::Sanitizer;
use crate::tui::action::{
    Access, Action, ConfirmRequest, FirewallSubTab, NetworksSubTab, WifiSubTab,
};
use crate::tui::app::App;
use crate::tui::app::focus::Overlay;
use crate::tui::screen::ScreenId;
use crate::tui::screens::devices::fixtures;
use crate::tui::table::render_lines;

const HEIGHT: u16 = 30;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn ctrl_k() -> KeyEvent {
    KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL)
}

/// Press a key on what is drawn and handle what it asks for, as the run
/// loop does.
fn press(app: &mut App, key: KeyEvent) {
    frame(app);
    if let Some(action) = app.handle_key_event(key).expect("key") {
        app.process_action(&action).expect("action");
    }
    drain(app);
}

fn drain(app: &mut App) {
    while let Ok(queued) = app.action_rx.try_recv() {
        app.process_action(&queued).expect("queued action");
    }
}

fn type_text(app: &mut App, text: &str) {
    for ch in text.chars() {
        press(app, key(KeyCode::Char(ch)));
    }
}

fn frame(app: &mut App) -> Vec<String> {
    render_lines(100, HEIGHT, |frame, _| app.render(frame))
}

fn seen(app: &mut App, text: &str) -> bool {
    frame(app).iter().any(|row| row.contains(text))
}

fn palette(app: &App) -> &Palette {
    match &app.overlay {
        Some(Overlay::Palette(palette)) => palette,
        _ => panic!("the palette is open"),
    }
}

/// The names the open palette lists, top to bottom.
fn listed(app: &App) -> Vec<String> {
    let palette = palette(app);
    palette
        .rows
        .iter()
        .filter_map(|row| palette.entry_on(*row))
        .map(|entry| entry.label.shown().to_owned())
        .collect()
}

fn selected(app: &App) -> String {
    palette(app)
        .selected()
        .expect("a selection")
        .label
        .shown()
        .to_owned()
}

/// A few devices, clients, and networks, with no controller behind them.
fn small_app() -> App {
    let mut app = App::new(None, None, false, true);
    app.active_screen = ScreenId::Dashboard;
    for update in [
        Action::DevicesUpdated(Arc::new(vec![
            fixtures::device(1, "sw-core", &json!({})),
            fixtures::device(2, "ap-loft", &json!({})),
        ])),
        Action::ClientsUpdated(Arc::new(vec![
            fixtures::client(7, "printer-ops", &json!({ "hostname": "BRW30C9" })),
            fixtures::client(8, "studio-lamp", &json!({})),
        ])),
        Action::NetworksUpdated(Arc::new(vec![
            fixtures::network("net-iot", "IoT", 40),
            fixtures::network("net-studio", "Studio", 10),
        ])),
    ] {
        app.process_action(&update).expect("update");
    }
    app
}

/// The demo fleet on every screen, delivered as the data bridge does.
async fn fleet_app(sanitizer: Option<Arc<Sanitizer>>) -> (App, Controller) {
    let controller = Controller::demo(DemoFleetOptions::default());
    controller.connect().await.expect("demo");
    let mut app = App::new(Some(controller.clone()), sanitizer, false, true);
    app.active_screen = ScreenId::Dashboard;
    for update in [
        Action::DevicesUpdated(controller.devices_snapshot()),
        Action::ClientsUpdated(controller.clients_snapshot()),
        Action::NetworksUpdated(controller.networks_snapshot()),
        Action::WifiBroadcastsUpdated(controller.wifi_broadcasts_snapshot()),
        Action::FirewallZonesUpdated(controller.firewall_zones_snapshot()),
        Action::FirewallPoliciesUpdated(controller.firewall_policies_snapshot()),
        Action::AclRulesUpdated(controller.acl_rules_snapshot()),
        Action::NatPoliciesUpdated(controller.nat_policies_snapshot()),
        Action::DnsPoliciesUpdated(controller.dns_policies_snapshot()),
        Action::VpnFetched(Ok(Arc::new(
            controller.vpn_inventory().await.expect("VPNs"),
        ))),
    ] {
        app.process_action(&update).expect("update");
    }
    drain(&mut app);
    (app, controller)
}

#[test]
fn the_same_key_opens_and_closes_it_and_esc_stays_on_the_screen() {
    let mut app = small_app();
    press(&mut app, ctrl_k());
    assert!(seen(&mut app, "Jump to"));
    press(&mut app, ctrl_k());
    assert!(app.overlay.is_none());

    press(&mut app, key(KeyCode::Char('3')));
    press(&mut app, ctrl_k());
    press(&mut app, key(KeyCode::Esc));
    assert!(app.overlay.is_none());
    assert_eq!(app.active_screen, ScreenId::Clients);
}

#[test]
fn a_field_with_the_keyboard_keeps_the_key() {
    let mut app = small_app();
    app.process_action(&Action::SwitchScreen(ScreenId::Networks))
        .expect("switch");
    press(&mut app, key(KeyCode::Char('e')));
    press(&mut app, ctrl_k());
    assert!(app.overlay.is_none(), "it deletes to the end of the line");
}

#[test]
fn typed_letters_go_to_the_query_and_not_to_the_app() {
    let mut app = small_app();
    press(&mut app, ctrl_k());
    type_text(&mut app, "q?2 n");
    assert_eq!(app.active_screen, ScreenId::Dashboard);
    assert!(app.running);
    assert_eq!(palette(&app).input.text(), "q?2 n");
}

#[test]
fn an_empty_query_offers_screens_commands_and_then_recent_jumps() {
    let mut app = small_app();
    press(&mut app, ctrl_k());
    assert_eq!(selected(&app), "Dashboard");
    assert!(listed(&app).contains(&"Change the theme".to_owned()));
    assert!(!listed(&app).contains(&"sw-core".to_owned()));

    type_text(&mut app, "lamp");
    press(&mut app, key(KeyCode::Enter));
    press(&mut app, ctrl_k());
    assert_eq!(
        selected(&app),
        "studio-lamp",
        "the last jump is one Enter away"
    );
    assert!(seen(&mut app, "Recent"));

    // A recent entry that has left the site is not offered again.
    app.process_action(&Action::ClientsUpdated(Arc::new(Vec::new())))
        .expect("update");
    assert!(!listed(&app).contains(&"studio-lamp".to_owned()));
}

#[test]
fn names_addresses_and_kinds_all_find_their_entry() {
    for (query, wanted) in [
        ("brw30", "printer-ops"),
        ("10.40.20.8", "studio-lamp"),
        ("82-8B-02-66-7C-07", "printer-ops"),
        ("828b02667c08", "studio-lamp"),
        ("aabb.ccdd.ee02", "ap-loft"),
        ("vlan 40", "IoT"),
        ("network stu", "Studio"),
        ("firezone", "Firewall \u{203A} Zones"),
        ("wireguard", "Networks \u{203A} VPN"),
        ("hotspot", "Networks \u{203A} Vouchers"),
        ("alarms", "Events \u{203A} Alarms"),
        ("reload", "Refresh now"),
        ("dev", "Devices"),
    ] {
        let mut app = small_app();
        press(&mut app, ctrl_k());
        type_text(&mut app, query);
        assert_eq!(selected(&app), wanted, "{query}");
    }
}

#[test]
fn a_pasted_address_is_searched_and_never_submitted() {
    let mut app = small_app();
    press(&mut app, ctrl_k());
    assert!(app.handle_paste(" 82:8b:02:66:7c:08\n").is_none());
    assert_eq!(listed(&app), ["studio-lamp"]);
    assert_eq!(app.active_screen, ScreenId::Dashboard);
}

#[test]
fn the_cursor_skips_headings_and_stops_at_both_ends() {
    let mut app = small_app();
    press(&mut app, ctrl_k());
    press(&mut app, key(KeyCode::Up));
    assert_eq!(selected(&app), "Dashboard");
    for _ in 0..ScreenId::ALL.len() {
        press(&mut app, key(KeyCode::Down));
    }
    assert_eq!(
        selected(&app),
        "Refresh now",
        "over the gap and the heading"
    );
    press(&mut app, key(KeyCode::Up));
    assert_eq!(selected(&app), "WiFi");
    for _ in 0..40 {
        press(&mut app, key(KeyCode::PageDown));
    }
    assert_eq!(selected(&app), "Quit");
}

#[test]
fn an_update_keeps_the_cursor_on_its_entry() {
    let mut app = small_app();
    press(&mut app, ctrl_k());
    type_text(&mut app, "10.40.20");
    press(&mut app, key(KeyCode::Down));
    assert_eq!(selected(&app), "studio-lamp");
    app.process_action(&Action::ClientsUpdated(Arc::new(vec![
        fixtures::client(6, "aaa-first", &json!({})),
        fixtures::client(7, "printer-ops", &json!({})),
        fixtures::client(8, "studio-lamp", &json!({})),
    ])))
    .expect("update");
    assert_eq!(selected(&app), "studio-lamp");
}

#[test]
fn a_tap_opens_the_row_it_lands_on_and_one_outside_closes() {
    let tap = |column, row| MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: KeyModifiers::NONE,
    };
    let click = |app: &mut App, column, row| {
        if let Some(action) = app.handle_mouse_event(tap(column, row)).expect("tap") {
            app.process_action(&action).expect("action");
        }
        drain(app);
    };

    let mut app = small_app();
    press(&mut app, ctrl_k());
    let rows = frame(&mut app);
    let row = rows
        .iter()
        .position(|row| row.contains("Networks") && row.contains('4') && row.contains('\u{2502}'))
        .expect("the Networks row");
    click(&mut app, 40, u16::try_from(row).expect("row"));
    assert!(app.overlay.is_none());
    assert_eq!(app.active_screen, ScreenId::Networks);

    press(&mut app, ctrl_k());
    frame(&mut app);
    click(&mut app, 0, HEIGHT - 1);
    assert!(app.overlay.is_none(), "a tap outside closes it");
    assert_eq!(app.active_screen, ScreenId::Networks);
}

#[test]
fn a_late_question_does_not_open_over_the_query() {
    let mut app = small_app();
    press(&mut app, ctrl_k());
    app.process_action(&Action::ShowConfirm(ConfirmRequest::new(
        "Delete it?",
        Action::Quit,
    )))
    .expect("confirm");
    assert!(app.asked().is_none());
    type_text(&mut app, "y");
    assert!(app.running);
    assert_eq!(palette(&app).input.text(), "y");
}

#[test]
fn another_controller_leaves_nothing_of_the_last_one() {
    let mut app = small_app();
    app.recent_jumps
        .push_front(Target::Network(EntityId::from("net-iot")));
    press(&mut app, ctrl_k());
    app.process_action(&Action::ControllerChanged)
        .expect("switch");
    assert!(app.overlay.is_none());
    press(&mut app, ctrl_k());
    assert!(!listed(&app).contains(&"IoT".to_owned()));
    type_text(&mut app, "sw-core");
    assert!(seen(&mut app, "still loading"));
}

#[tokio::test]
async fn every_kind_of_entry_opens_on_its_own_screen() {
    let (mut app, controller) = fleet_app(None).await;
    let named = |kind: &str, app: &App| -> String {
        let entries = app.inventory.entries();
        let entry = entries
            .iter()
            .rfind(|entry| entry.target.tag() == kind)
            .unwrap_or_else(|| panic!("the fleet has a {kind}"));
        entry.label.shown().to_owned()
    };
    for (kind, screen) in [
        ("device", ScreenId::Devices),
        ("client", ScreenId::Clients),
        ("network", ScreenId::Networks),
        ("SSID", ScreenId::Wifi),
        ("DNS record", ScreenId::Networks),
        ("VPN", ScreenId::Networks),
        ("policy", ScreenId::Firewall),
        ("zone", ScreenId::Firewall),
        ("ACL rule", ScreenId::Firewall),
        ("NAT rule", ScreenId::Firewall),
    ] {
        let name = named(kind, &app);
        press(&mut app, ctrl_k());
        app.handle_paste(&format!(
            "{name} {}",
            kind.split(' ').next().unwrap_or(kind)
        ));
        assert_eq!(selected(&app), name);
        press(&mut app, key(KeyCode::Enter));
        assert_eq!(app.active_screen, screen, "{kind}");
        // The title of the open detail, and the row above it.
        let shown = frame(&mut app)
            .iter()
            .filter(|row| row.contains(name.chars().take(10).collect::<String>().as_str()))
            .count();
        assert!(shown >= 2, "{kind} {name}: {:#?}", frame(&mut app));
    }
    drop(controller);
}

#[tokio::test]
async fn sub_tabs_open_from_any_screen() {
    let (mut app, _controller) = fleet_app(None).await;
    for (target, screen, text) in [
        (
            Target::FirewallTab(FirewallSubTab::Zones),
            ScreenId::Firewall,
            "Zones",
        ),
        (Target::WifiTab(WifiSubTab::Ssids), ScreenId::Wifi, "SSIDs"),
        (
            Target::NetworksTab(NetworksSubTab::Dns),
            ScreenId::Networks,
            "Answers with",
        ),
        (Target::Alarms, ScreenId::Events, "Alarms"),
    ] {
        app.jump_to(target).expect("jump");
        assert_eq!(app.active_screen, screen);
        assert!(seen(&mut app, text), "{text}");
    }
    // Jumping to the alarms again stays on them.
    app.jump_to(Target::Alarms).expect("jump");
    assert!(seen(&mut app, "Alarms"));
}

/// No update carries the VPNs, so without a read of its own the palette
/// would miss them until someone had opened their tab.
#[tokio::test]
async fn opening_it_reads_the_vpns_once() {
    let controller = Controller::demo(DemoFleetOptions::default());
    controller.connect().await.expect("demo");
    let mut app = App::new(Some(controller), None, false, true);
    app.process_action(&Action::AccessUpdated(Access {
        integration: true,
        session: true,
        live_events: true,
    }))
    .expect("access");
    let asks = |app: &mut App| {
        app.process_action(&Action::TogglePalette).expect("palette");
        std::iter::from_fn(|| app.action_rx.try_recv().ok())
            .any(|action| matches!(action, Action::RequestVpn))
    };
    assert!(asks(&mut app));

    app.process_action(&Action::RequestVpn).expect("read");
    let read = app.action_rx.recv().await.expect("an answer");
    app.process_action(&read).expect("answer");
    app.handle_paste("soundstage b");
    assert_eq!(selected(&app), "Soundstage B", "it fills in while open");

    app.overlay = None;
    assert!(!asks(&mut app), "they are known now");
}

#[tokio::test]
async fn a_redacted_session_finds_and_shows_only_stand_ins() {
    let sanitizer = Arc::new(Sanitizer::new(&crate::config::DemoConfig {
        enabled: true,
        redact_macs: true,
        ..Default::default()
    }));
    let (mut app, controller) = fleet_app(Some(Arc::clone(&sanitizer))).await;
    let real = controller.clients_snapshot();
    app.process_action(&Action::ClientsUpdated(sanitizer.sanitize_clients(&real)))
        .expect("update");

    let real = real
        .iter()
        .find(|client| client.ip.is_some())
        .expect("a client with an address");
    let mac = real.mac.to_string();
    assert_ne!(sanitizer.sanitize_mac(&real.mac).to_string(), mac);
    press(&mut app, ctrl_k());
    app.handle_paste(&mac);
    assert_eq!(listed(&app), Vec::<String>::new());
    assert!(seen(&mut app, "Nothing matches."));

    press(&mut app, ctrl_k());
    press(&mut app, ctrl_k());
    app.handle_paste(&sanitizer.sanitize_mac(&real.mac).to_string());
    assert_eq!(listed(&app).len(), 1);
}

#[test]
fn a_picked_theme_is_saved_where_the_session_keeps_things() {
    let pick = |app: &mut App| {
        press(app, ctrl_k());
        type_text(app, "theme");
        press(app, key(KeyCode::Enter));
        assert!(matches!(app.overlay, Some(Overlay::Theme(_))));
        // The picker opens on the theme that is on, so this changes nothing
        // for the tests running beside this one.
        press(app, key(KeyCode::Enter));
        assert!(app.overlay.is_none());
    };

    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.toml");
    let mut app = small_app();
    app.config_path = Some(path.clone());
    pick(&mut app);
    let saved = crate::config::load_config_from(&path).expect("config");
    assert!(saved.defaults.theme.is_some());

    // A session that saves nothing says so.
    let mut app = small_app();
    pick(&mut app);
    assert!(seen(&mut app, "for this session only"));
}

/// 2,000 clients is a large site. A keypress there has to stay well under
/// a frame, so the bound is generous even for an unoptimized build.
#[test]
fn a_keypress_over_two_thousand_clients_is_quick() {
    let mut app = small_app();
    let clients = (0..2_000u32)
        .map(|index| {
            let [_, _, high, low] = index.to_be_bytes();
            fixtures::client(
                low,
                &format!("workstation-{index:04}"),
                &json!({
                    "id": format!("client-{index}"),
                    "mac": format!("82:8b:02:66:{high:02x}:{low:02x}"),
                    "ip": format!("10.41.{high}.{low}"),
                    "hostname": format!("host-{index:04}.lan"),
                }),
            )
        })
        .collect();
    app.process_action(&Action::ClientsUpdated(Arc::new(clients)))
        .expect("update");

    let opening = std::time::Instant::now();
    let mut palette = Palette::new(&app.inventory, &app.recent_jumps);
    let opening = opening.elapsed();
    let mut slowest = std::time::Duration::ZERO;
    for query in [
        "w",
        "wo",
        "work 19",
        "wkst1",
        "10.41.7",
        "82:8b:02:66:07",
        "zzz",
    ] {
        palette.input.set(query);
        let started = std::time::Instant::now();
        palette.rank();
        slowest = slowest.max(started.elapsed());
        assert!(palette.found() > 0 || Query::parse(query).is_empty() || query == "zzz");
    }
    println!("open {opening:?}, slowest keypress {slowest:?}");
    assert!(slowest.as_millis() < 250, "{slowest:?}");
}
