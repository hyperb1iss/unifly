//! Fixtures for the map's tests: a small site with one of everything, and
//! large ones built to a shape.

mod input;
mod map;
mod panel;

use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent};
use serde_json::{Value, json};
use unifly_api::{Client, Device};

use super::face::Level;
use super::{ClientList, TopologyScreen};
use crate::tui::action::Action;
use crate::tui::component::Component;
use crate::tui::screens::devices::fixtures;
use crate::tui::table::{press_at_every_size, render_lines};

const GATEWAY: &str = "Gateway";
const SWITCH: &str = "Switch";
const ACCESS_POINT: &str = "AccessPoint";

fn mac(index: u8) -> String {
    format!("aa:bb:cc:dd:ee:{index:02x}")
}

/// A device plugged into port `index` of device `uplink`, with `patch`
/// laid over it.
fn node(index: u8, name: &str, kind: &str, uplink: Option<u8>, patch: &Value) -> Arc<Device> {
    let mut base = json!({
        "device_type": kind,
        "uplink_device_mac": uplink.map(mac),
        "uplink_port_idx": uplink.map(|_| index),
        "client_count": index
    });
    if let (Some(base), Some(patch)) = (base.as_object_mut(), patch.as_object()) {
        base.extend(patch.clone());
    }
    fixtures::device(index, name, &base)
}

/// Copper ports, all up at 2.5 Gbps.
fn ports(count: u32) -> Value {
    (1..=count)
        .map(|index| {
            json!({
                "index": index, "name": null, "state": "Up", "speed_mbps": 2500,
                "max_speed_mbps": 2500, "connector": "Rj45", "poe": null
            })
        })
        .collect()
}

/// One of everything:
///
/// ```text
/// gw ─ core ─┬ edge ─ ap-attic (updating)
///            ├ ap-dock (offline)
///            └ ap-hall ╌ ap-yard
/// ap-lost, which reports no uplink
/// ```
fn harbor() -> Vec<Arc<Device>> {
    let none = json!({});
    let mesh = json!({ "uplink_medium": "wireless", "uplink_port_idx": null });
    vec![
        node(7, "ap-lost", ACCESS_POINT, None, &none),
        node(6, "ap-yard", ACCESS_POINT, Some(4), &mesh),
        node(
            5,
            "ap-dock",
            ACCESS_POINT,
            Some(2),
            &json!({ "state": "Offline" }),
        ),
        node(4, "ap-hall", ACCESS_POINT, Some(2), &none),
        node(3, "edge", SWITCH, Some(2), &none),
        node(
            8,
            "ap-attic",
            ACCESS_POINT,
            Some(3),
            &json!({ "state": "Updating" }),
        ),
        node(2, "core", SWITCH, Some(1), &json!({ "ports": ports(8) })),
        node(1, "gw", GATEWAY, None, &json!({ "client_count": 142 })),
    ]
}

/// A gateway, a core switch, and `switches` switches under it with `aps`
/// access points each.
fn wide(switches: u8, aps: u8) -> Vec<Arc<Device>> {
    let none = json!({});
    let mut devices = vec![
        node(0, "gw", GATEWAY, None, &none),
        node(1, "core", SWITCH, Some(0), &none),
    ];
    for floor in 0..switches {
        let switch = 2 + floor;
        let name = format!("sw-{floor}");
        devices.push(node(switch, &name, SWITCH, Some(1), &none));
        for ap in 0..aps {
            let index = 2 + switches + floor * aps + ap;
            let name = format!("ap-{floor}-{ap:02}");
            devices.push(node(index, &name, ACCESS_POINT, Some(switch), &none));
        }
    }
    devices
}

/// A chain of `depth` switches, each with an access point beside the next.
fn deep(depth: u8) -> Vec<Arc<Device>> {
    let none = json!({});
    let mut devices = vec![node(0, "gw", GATEWAY, None, &none)];
    for at in 0..depth {
        let up = if at == 0 { 0 } else { 2 * at - 1 };
        devices.push(node(
            2 * at + 1,
            &format!("sw-{at:02}"),
            SWITCH,
            Some(up),
            &none,
        ));
        devices.push(node(
            2 * at + 2,
            &format!("ap-{at:02}"),
            ACCESS_POINT,
            Some(up),
            &none,
        ));
    }
    devices
}

fn screen_with(devices: Vec<Arc<Device>>) -> TopologyScreen {
    let mut screen = TopologyScreen::new();
    screen.apply_action(&Action::Connected);
    screen.apply_action(&Action::DevicesUpdated(Arc::new(devices)));
    screen
}

fn with_clients(mut screen: TopologyScreen, clients: Vec<Arc<Client>>) -> TopologyScreen {
    screen.apply_action(&Action::ClientsUpdated(Arc::new(clients)));
    screen
}

/// A wired client on port `index` of device `on`.
fn wired(index: u8, name: &str, on: u8) -> Arc<Client> {
    let patch = json!({ "uplink_device_mac": mac(on), "switch_port": index });
    fixtures::client(index, name, &patch)
}

fn draw(screen: &TopologyScreen, width: u16, height: u16) -> Vec<String> {
    render_lines(width, height, |frame, area| screen.render(frame, area))
}

/// The map alone, without the frame, the blank columns on its left, or the
/// panel.
fn drawing(screen: &TopologyScreen, width: u16, height: u16) -> String {
    let rows: Vec<String> = draw(screen, width, height)
        .into_iter()
        .skip(1)
        .take_while(|row| !row.starts_with(['\u{251C}', '\u{2570}']))
        .map(|row| {
            let inside = row.trim_start_matches('\u{2502}');
            let inside = inside.strip_suffix('\u{2502}').unwrap_or(inside);
            inside.trim_end().to_owned()
        })
        .collect();
    let blank = |row: &String| row.len() - row.trim_start().len();
    let margin = rows
        .iter()
        .filter(|row| !row.is_empty())
        .map(blank)
        .min()
        .unwrap_or(0);
    let rows: Vec<&str> = rows
        .iter()
        .map(|row| row.get(margin..).unwrap_or(""))
        .collect();
    rows.join("\n").trim_matches('\n').to_owned()
}

fn press(screen: &mut TopologyScreen, code: KeyCode) -> Option<Action> {
    screen.handle_key_input(KeyEvent::from(code))
}

fn press_all(screen: &mut TopologyScreen, keys: &str) {
    for key in keys.chars() {
        press(screen, KeyCode::Char(key));
    }
}

/// Zoom to `level`, and select what `name` names if it is not empty.
fn at(level: Level, name: &str, mut screen: TopologyScreen) -> TopologyScreen {
    screen.level = Some(level);
    if !name.is_empty() {
        let index = index_of(&screen, name);
        screen.select(index);
    }
    screen
}

fn index_of(screen: &TopologyScreen, name: &str) -> usize {
    screen
        .site
        .devices
        .iter()
        .position(|device| device.name.as_deref() == Some(name))
        .expect("a device of that name")
}

fn selected(screen: &TopologyScreen) -> &str {
    screen
        .selected_index()
        .and_then(|index| screen.site.devices[index].name.as_deref())
        .unwrap_or("nothing")
}
