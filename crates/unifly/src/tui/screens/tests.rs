//! What every screen has to survive: a terminal of any size, with every
//! navigation key pressed in it.

use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};
use serde_json::json;
use unifly_api::HealthSummary;

use super::devices::fixtures::{client, device, network, switch, wireless};
use super::events::feed::tests::event;
use crate::tui::action::{Access, Action, StatsData};
use crate::tui::component::Component;
use crate::tui::screen::ScreenId;
use crate::tui::table::render_lines;
use crate::tui::widgets::click::mouse;

/// A small site, as the data bridge delivers one.
fn site() -> Vec<Action> {
    let gateway = json!({
        "device_type": "Gateway", "has_access_point": false,
        "stats": { "uplink_bandwidth": { "tx_bytes_per_sec": 9_000, "rx_bytes_per_sec": 70_000 } }
    });
    let radios = json!({
        "uplink_device_mac": "aa:bb:cc:dd:ee:02",
        "radios": [{
            "frequency_ghz": 5.0, "channel": 36, "channel_width_mhz": 80,
            "wlan_standard": null, "tx_retries_pct": 4.0, "channel_utilization_pct": 31.0
        }]
    });
    let mut devices = vec![
        device(1, "gateway", &gateway),
        switch(2, "switch", 24),
        device(3, "offline-ap", &json!({ "state": "Offline" })),
    ];
    devices.extend((4..20).map(|index| device(index, &format!("ap-{index}"), &radios)));
    let mut clients = vec![client(1, "desk", &json!({ "switch_port": 3 }))];
    clients.extend((2..40).map(|index| {
        client(
            index,
            &format!("phone-{index}"),
            &wireless(-60, "aa:bb:cc:dd:ee:04"),
        )
    }));
    let networks = (1..8).map(|vlan| network(&format!("net-{vlan}"), &format!("lan-{vlan}"), vlan));
    let health: HealthSummary = serde_json::from_value(json!({
        "subsystem": "wan", "status": "ok", "num_adopted": 1, "num_sta": 9,
        "tx_bytes_r": 9_000, "rx_bytes_r": 70_000, "latency": 9.0,
        "wan_ip": "203.0.113.7", "gateways": null, "extra": {}
    }))
    .expect("health fixture");
    let alarm = serde_json::from_value(json!({
        "id": "alarm", "timestamp": "2026-10-12T08:00:00Z", "category": "Device",
        "severity": "Warning", "message": "Port 12 went dark", "archived": false,
        "device_mac": "aa:bb:cc:dd:ee:02", "site_id": null
    }))
    .expect("alarm fixture");
    let mut site = vec![
        Action::Connected,
        Action::AccessUpdated(Access {
            integration: true,
            session: true,
            live_events: true,
        }),
        Action::DevicesUpdated(Arc::new(devices)),
        Action::ClientsUpdated(Arc::new(clients)),
        Action::NetworksUpdated(Arc::new(networks.collect())),
        Action::HealthUpdated(Arc::new(vec![health])),
        Action::AlarmsLoaded(Arc::new(vec![alarm])),
        Action::StatsUpdated(StatsData {
            bandwidth_tx: vec![(1.0, 9_000.0), (2.0, 12_000.0)],
            bandwidth_rx: vec![(1.0, 70_000.0), (2.0, 91_000.0)],
            client_counts: vec![(1.0, 39.0), (2.0, 40.0)],
            dpi_apps: vec![("Video".into(), 1_024)],
            dpi_categories: vec![("Streaming".into(), 2_048)],
            ..StatsData::default()
        }),
    ];
    site.extend(super::firewall::fixtures::rules());
    site.extend((0..50).map(|minute| Action::EventReceived(event(minute))));
    site
}

/// Move around `id` with every navigation key, opening what opens, in a
/// terminal of each height and a few widths, drawing after every key.
fn survives_every_size(id: ScreenId) {
    const KEYS: [KeyCode; 14] = [
        KeyCode::Char('G'),
        KeyCode::Left,
        KeyCode::Up,
        KeyCode::Right,
        KeyCode::Down,
        KeyCode::Enter,
        KeyCode::Char('l'),
        KeyCode::Char('j'),
        KeyCode::Char('l'),
        KeyCode::Char('G'),
        KeyCode::Char('h'),
        KeyCode::Char('g'),
        KeyCode::Char('k'),
        KeyCode::Esc,
    ];
    let mut screens = super::create_screens();
    let (_, screen) = screens
        .iter_mut()
        .find(|(screen, _)| *screen == id)
        .expect("a primary screen");
    screen.set_focused(true);
    for action in site() {
        screen.update(&action).expect("update");
    }
    let draw = |screen: &dyn Component, width, height| {
        render_lines(width, height, |frame, area| screen.render(frame, area));
        screen.hints();
        screen.help();
        screen.copyable();
    };
    for height in 1..=60 {
        for width in [60, 120, 185] {
            draw(&**screen, width, height);
            for key in KEYS {
                screen.handle_key_event(KeyEvent::from(key)).expect("key");
                draw(&**screen, width, height);
            }
            let half_page = KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL);
            screen.handle_key_event(half_page).expect("half a page");
            let press = MouseEventKind::Down(MouseButton::Left);
            for row in 0..height {
                screen
                    .handle_mouse_event(mouse(press, width / 2, row))
                    .expect("tap");
            }
        }
    }
}

macro_rules! at_every_size {
    ($($name:ident: $screen:ident),+ $(,)?) => {
        $(
            #[test]
            fn $name() {
                survives_every_size(ScreenId::$screen);
            }
        )+
    };
}

at_every_size! {
    the_dashboard_survives_every_terminal_size: Dashboard,
    devices_survive_every_terminal_size: Devices,
    clients_survive_every_terminal_size: Clients,
    networks_survive_every_terminal_size: Networks,
    the_firewall_survives_every_terminal_size: Firewall,
    topology_survives_every_terminal_size: Topology,
    events_survive_every_terminal_size: Events,
    stats_survive_every_terminal_size: Stats,
    wifi_survives_every_terminal_size: Wifi,
}
