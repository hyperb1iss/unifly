//! The panel under the map.

use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use pretty_assertions::assert_eq;

use super::*;
use crate::tui::widgets::click::click_label;

/// The panel's rows: its rule and what is under it, without the frame.
fn panel(screen: &TopologyScreen, width: u16, height: u16) -> Vec<String> {
    draw(screen, width, height)
        .iter()
        .skip_while(|row| !row.starts_with('\u{251C}'))
        .take_while(|row| !row.starts_with('\u{2570}'))
        .map(|row| {
            let inside = row.trim_matches(['\u{2502}', '\u{251C}', '\u{2524}', '\u{2500}']);
            inside.trim().to_owned()
        })
        .collect()
}

#[test]
fn the_selected_device_tells_how_it_is_connected() {
    let facts = |name: &str| {
        let screen = at(Level::Names, name, screen_with(harbor()));
        panel(&screen, 160, 40)
    };
    assert_eq!(
        facts("ap-hall"),
        [
            "\u{25CF} ap-hall  online",
            "access point U7 Pro   IP 10.40.0.4   uplink core port 4 at 2.5G   \
             clients 4   devices below 1   up 41d"
        ]
    );
    assert!(facts("ap-yard")[1].contains("uplink ap-hall over mesh   "));
    assert!(facts("ap-lost")[1].contains("uplink unknown"));
    // The gateway is where the network starts: it has no uplink to miss.
    assert!(!facts("gw")[1].contains("uplink"));

    // A device that is down is not up for any length of time.
    let dock = facts("ap-dock");
    assert_eq!(dock[0], "\u{25CB} ap-dock  offline");
    assert!(!dock[1].contains(" up "), "{dock:?}");
}

#[test]
fn facts_that_do_not_fit_are_dropped_whole() {
    let screen = at(Level::Names, "ap-hall", screen_with(harbor()));
    assert_eq!(
        panel(&screen, 50, 30),
        [
            "\u{25CF} ap-hall  online",
            "access point U7 Pro   IP 10.40.0.4",
            "uplink core port 4 at 2.5G   clients 4"
        ]
    );
}

#[test]
fn with_nothing_selected_the_panel_sums_up_the_site() {
    let facts = |devices| panel(&screen_with(devices), 160, 40)[1].clone();
    assert_eq!(
        facts(harbor()),
        "\u{25CF} 6 online   \u{25CB} ap-dock offline   \u{25D0} ap-attic updating   \
         142 clients   1 gateway   2 switches   5 access points"
    );

    // Too many to name are counted.
    let mut devices = harbor();
    for index in 20..24 {
        let down = json!({ "state": "Offline" });
        devices.push(node(
            index,
            &format!("ap-{index}"),
            ACCESS_POINT,
            Some(2),
            &down,
        ));
    }
    let text = facts(devices);
    assert!(
        text.starts_with("\u{25CF} 6 online   \u{25CB} 5 offline   \u{25D0} 1 updating"),
        "{text}"
    );
}

#[test]
fn c_lists_the_clients_of_the_selected_device() {
    let clients = vec![
        wired(5, "nas", 2),
        wired(3, "printer", 2),
        wired(1, "desk", 3),
        fixtures::client(9, "phone", &fixtures::wireless(-61, &mac(4))),
    ];
    let mut screen = with_clients(at(Level::Names, "core", screen_with(harbor())), clients);
    draw(&screen, 80, 40);
    assert_eq!(panel(&screen, 80, 40).len(), 3, "closed at first");

    press_all(&mut screen, "c");
    let rows = panel(&screen, 80, 40);
    assert_eq!(rows[3], "printer port 3   nas     port 5");
    // A wireless client goes under its access point, with its signal.
    press_all(&mut screen, "jll");
    assert_eq!(selected(&screen), "ap-hall");
    let rows = panel(&screen, 80, 40);
    assert_eq!(rows[3], "phone  -61 dBm");
}

#[test]
fn c_with_no_cursor_places_one_and_opens_the_list() {
    let mut screen = with_clients(screen_with(harbor()), vec![wired(1, "nas", 1)]);
    draw(&screen, 80, 40);
    press_all(&mut screen, "c");
    assert_eq!(selected(&screen), "gw");
    assert!(panel(&screen, 80, 40).join("\n").contains("nas"));
}

#[test]
fn a_long_client_list_says_how_many_it_leaves_out() {
    let clients: Vec<_> = (1..=60)
        .map(|index| wired(index, &format!("desk-{index:02}"), 2))
        .collect();
    let mut screen = with_clients(at(Level::Names, "core", screen_with(harbor())), clients);
    draw(&screen, 80, 24);
    press_all(&mut screen, "c");
    let text = panel(&screen, 80, 24).join("\n");
    let shown = text.matches("desk-").count();
    assert!(shown > 10, "{text}");
    let more = format!("+{} more", 60 - shown);
    assert!(text.contains(&more), "{text}");

    // The rest are a tap away, on the device's own screen.
    let rows = draw(&screen, 80, 24);
    let click = click_label(&rows, &more, &more);
    screen.handle_mouse_input(click);
    let lift = MouseEvent {
        kind: MouseEventKind::Up(MouseButton::Left),
        ..click
    };
    let action = screen.handle_mouse_input(lift);
    assert!(
        matches!(&action, Some(Action::ShowDevice(id)) if id.to_string() == "device-2"),
        "{action:?}"
    );
}

#[test]
fn an_empty_client_list_says_why() {
    let note = |name: &str, screen: TopologyScreen| {
        let mut screen = at(Level::Names, name, screen);
        draw(&screen, 100, 40);
        press_all(&mut screen, "c");
        panel(&screen, 100, 40).last().cloned().unwrap_or_default()
    };
    let site = |count: Value| {
        let patch = json!({ "client_count": count });
        screen_with(vec![
            node(1, "gw", GATEWAY, None, &patch),
            node(2, "core", SWITCH, Some(1), &patch),
        ])
    };
    assert_eq!(note("core", site(json!(0))), "no clients on this device");
    assert_eq!(
        note("core", site(Value::Null)),
        "clients have not been reported yet"
    );
    assert_eq!(
        note("core", site(json!(4))),
        "the client list does not say which clients are on this device"
    );
    assert_eq!(
        note("gw", site(json!(4))),
        "every client reaches the gateway through another device"
    );
}

#[test]
fn a_client_is_only_called_wired_when_the_controller_says_so() {
    let on_core = |index, name: &str, kind: &str| {
        let patch = json!({ "client_type": kind, "uplink_device_id": "device-2" });
        fixtures::client(index, name, &patch)
    };
    let clients = vec![
        on_core(1, "alpha", "Wireless"),
        on_core(2, "bravo", "Wired"),
        on_core(3, "charlie", "Unknown"),
    ];
    let mut screen = with_clients(at(Level::Names, "core", screen_with(harbor())), clients);
    draw(&screen, 80, 40);
    press_all(&mut screen, "c");
    let rows = panel(&screen, 80, 40);
    let words: Vec<&str> = rows[3].split_whitespace().collect();
    assert_eq!(
        words,
        ["alpha", "WiFi", "bravo", "wired", "charlie", "\u{2500}"]
    );
}

#[test]
fn a_client_count_is_unknown_while_a_client_has_no_place() {
    let bare = json!({ "client_count": null });
    let site = |ap_uplink| {
        screen_with(vec![
            node(1, "gw", GATEWAY, None, &bare),
            node(2, "core", SWITCH, Some(1), &bare),
            node(3, "ap", ACCESS_POINT, ap_uplink, &bare),
        ])
    };
    let on = |device: Option<&str>| {
        let patch = json!({ "client_type": "Wireless", "uplink_device_id": device });
        vec![fixtures::client(1, "phone", &patch)]
    };
    let shown = |name: &str, screen: TopologyScreen| {
        let mut screen = at(Level::Names, name, screen);
        draw(&screen, 160, 40);
        press_all(&mut screen, "c");
        panel(&screen, 160, 40).join("\n")
    };

    // The access point hangs somewhere the controller did not say, so how
    // many clients come through the gateway is not known either.
    let stray = || with_clients(site(None), on(Some("device-3")));
    let gateway = shown("gw", stray());
    assert!(!gateway.contains("clients 0"), "{gateway}");
    assert!(!gateway.contains("no clients on this device"), "{gateway}");
    assert!(!gateway.contains("not been reported"), "{gateway}");
    assert!(shown("ap", stray()).contains("clients 1"));
    assert!(shown("core", stray()).contains("clients 0"));

    // A client on no known device could be on any that shows none.
    let core = shown("core", with_clients(site(Some(2)), on(Some("device-9"))));
    assert!(!core.contains("clients 0"), "{core}");
    assert!(!core.contains("no clients on this device"), "{core}");

    let gateway = shown("gw", with_clients(site(Some(2)), on(Some("device-3"))));
    assert!(gateway.contains("clients 1"), "{gateway}");
}

#[test]
fn a_click_on_a_client_opens_it() {
    let clients = vec![wired(3, "printer", 2), wired(5, "nas", 2)];
    let mut screen = with_clients(at(Level::Names, "core", screen_with(harbor())), clients);
    draw(&screen, 80, 40);
    press_all(&mut screen, "c");
    let rows = draw(&screen, 80, 40);
    let action = screen.handle_mouse_input(click_label(&rows, "printer", "nas"));
    let Some(Action::ShowClient(id)) = action else {
        panic!("a client opens: {action:?}");
    };
    assert_eq!(id.to_string(), "client-5");
}

#[test]
fn opening_the_clients_keeps_the_zoom_and_the_cursor_in_view() {
    let clients: Vec<_> = (1..=60)
        .map(|index| wired(index, &format!("desk-{index:02}"), 6))
        .collect();
    let mut screen = with_clients(screen_with(harbor()), clients);
    draw(&screen, 90, 30);
    screen.select(index_of(&screen, "ap-lost"));
    let level = screen.last_scene().map.level;
    press_all(&mut screen, "c");
    let scene = screen.last_scene();
    assert!(scene.map.height > i32::from(scene.canvas.height));
    assert_eq!(scene.map.level, level);
    assert!(scene.shows(index_of(&screen, "ap-lost")));
}

#[test]
fn a_short_screen_gives_every_row_to_the_map() {
    let screen = at(Level::Names, "core", screen_with(harbor()));
    assert_eq!(panel(&screen, 80, 12).len(), 0);
    assert_eq!(panel(&screen, 80, 13).len(), 3);
}
