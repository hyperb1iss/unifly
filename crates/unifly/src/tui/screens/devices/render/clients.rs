//! The Clients tab: who is connected through the device, with a cursor
//! that reaches every one of them.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;

use unifly_api::model::ClientType;
use unifly_api::{Client, Device};

use super::grid;
use super::ports::register_rows;
use crate::tui::screens::devices::DevicesScreen;
use crate::tui::screens::devices::detail::Detail;
use crate::tui::screens::devices::view::counted;
use crate::tui::table::{Sheet, known, marker};
use crate::tui::theme;
use crate::tui::widgets::signal_bars;

pub(super) fn render(
    screen: &DevicesScreen,
    frame: &mut Frame,
    area: Rect,
    device: &Device,
    detail: &Detail,
) {
    let Some(rows) = screen.detail_rows().filter(|rows| !rows.is_empty()) else {
        grid::note(frame, area, &empty_note(screen, device));
        return;
    };

    let selected = detail.cursor_index();
    let len = rows.len();
    let client = |row: usize| &*rows[row].client;
    let mut sheet = Sheet::new(len, Some(selected));
    sheet.column("", |row| marker(row == selected)).tight();
    sheet
        .column("Name", |row| {
            let name = client_name(client(row)).to_owned();
            Line::styled(name, theme::row_name(row == selected))
        })
        .max(32)
        .shrink_to(10);
    sheet
        .column("IP", |row| {
            let address = Style::default().fg(theme::accent_tertiary());
            let ip = client(row).primary_address();
            known(ip.map(|ip| Line::styled(ip.to_string(), address)))
        })
        .max(39)
        .shrink_to(15);
    sheet
        .column("MAC", |row| {
            known(client(row).hardware_mac().map(ToString::to_string))
        })
        .rank(1);
    // A gateway lists the clients of the devices behind it, so each row
    // says which one; a list that is all this device's own needs no column.
    if rows.iter().any(|listed| listed.via.is_some()) {
        sheet
            .column("Via", |row| known(rows[row].via.clone()))
            .max(24)
            .shrink_to(8);
    }
    sheet.column("Link", |row| known(link_label(client(row))));
    // A switch's clients are wired: a column of dashes says nothing.
    if rows.iter().any(|listed| listed.client.wireless.is_some()) {
        sheet
            .column("Signal", |row| {
                let wireless = client(row).wireless.as_ref();
                let dbm = wireless.and_then(|wireless| wireless.signal_dbm);
                known(dbm.map(signal_bars::signal_reading))
            })
            .number();
    }

    let drawn = sheet.draw(frame, area, &detail.scroll, rows);
    register_rows(screen, area, drawn.offset(), len);
}

pub(super) fn client_name(client: &Client) -> &str {
    client
        .name
        .as_deref()
        .or(client.hostname.as_deref())
        .unwrap_or("unknown")
}

/// How `client` connects: its switch port, or the kind of link.
fn link_label(client: &Client) -> Option<String> {
    Some(match (client.client_type, client.switch_port) {
        (ClientType::Wired, Some(port)) => format!("port {port}"),
        (ClientType::Wired, None) => "Wired".to_owned(),
        (ClientType::Wireless, _) => "WiFi".to_owned(),
        (ClientType::Vpn, _) => "VPN".to_owned(),
        (ClientType::Teleport, _) => "Teleport".to_owned(),
        _ => return None,
    })
}

/// What stands in for the list when it is empty. A device can report
/// clients the list cannot place: before the client list arrives, or where
/// the controller's client records carry no uplink.
fn empty_note(screen: &DevicesScreen, device: &Device) -> String {
    let reported = match device.client_count {
        Some(0) => return "No clients connected through this device".to_owned(),
        Some(count) => {
            let count = usize::try_from(count).unwrap_or(usize::MAX);
            counted(count, "client", "clients")
        }
        None => return "The client list has no one on this device".to_owned(),
    };
    if screen.clients.is_empty() {
        format!("{reported} reported, the client list has not loaded yet")
    } else {
        format!("{reported} reported, but the client list links none to this device")
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crossterm::event::{KeyCode, KeyEvent};
    use serde_json::json;
    use unifly_api::{Client, Device};

    use crate::tui::action::{Access, Action, DeviceDetailTab};
    use crate::tui::screens::devices::DevicesScreen;
    use crate::tui::screens::devices::fixtures::{client, device, switch, wireless};
    use crate::tui::table::render_lines;

    const GATEWAY_MAC: &str = "aa:bb:cc:dd:ee:01";
    const SWITCH_MAC: &str = "aa:bb:cc:dd:ee:02";
    const AP_MAC: &str = "aa:bb:cc:dd:ee:03";

    /// ap-loft behind sw-core behind gw-harbor, which reports `count`
    /// clients. They sort in that order.
    fn fleet(count: u32) -> Vec<Arc<Device>> {
        let gateway = device(
            1,
            "gw-harbor",
            &json!({
                "model": "UCG Max",
                "device_type": "Gateway",
                "has_access_point": false,
                "client_count": count
            }),
        );
        let core = device_behind(&switch(2, "sw-core", 8), GATEWAY_MAC);
        let loft = device_behind(&device(3, "ap-loft", &json!({})), SWITCH_MAC);
        vec![gateway, core, loft]
    }

    fn device_behind(device: &Arc<Device>, uplink: &str) -> Arc<Device> {
        let mut value = serde_json::to_value(device.as_ref()).expect("device as JSON");
        value["uplink_device_mac"] = json!(uplink);
        Arc::new(serde_json::from_value(value).expect("device fixture"))
    }

    /// The Clients tab open on the device on row `row`.
    fn open_tab(devices: Vec<Arc<Device>>, clients: Vec<Arc<Client>>, row: usize) -> DevicesScreen {
        let mut screen = DevicesScreen::new();
        screen.apply_action(&Action::AccessUpdated(Access {
            integration: true,
            session: true,
            live_events: true,
        }));
        screen.apply_action(&Action::DevicesUpdated(Arc::new(devices)));
        screen.apply_action(&Action::ClientsUpdated(Arc::new(clients)));
        screen.select(row);
        screen.handle_key_input(KeyEvent::from(KeyCode::Enter));
        screen.set_detail_tab(DeviceDetailTab::Clients);
        screen
    }

    fn text(screen: &DevicesScreen) -> String {
        render_lines(120, 30, |frame, area| screen.render_screen(frame, area)).join("\n")
    }

    /// The same tab, as text.
    fn clients_tab(devices: Vec<Arc<Device>>, clients: Vec<Arc<Client>>, row: usize) -> String {
        text(&open_tab(devices, clients, row))
    }

    fn renamed(device: &Arc<Device>, name: &str) -> Arc<Device> {
        let mut device = Device::clone(device);
        device.name = Some(name.to_owned());
        Arc::new(device)
    }

    fn everyone() -> Vec<Arc<Client>> {
        vec![
            client(
                1,
                "nas-vault",
                &json!({ "uplink_device_mac": SWITCH_MAC, "switch_port": 3 }),
            ),
            client(2, "phone", &wireless(-58, AP_MAC)),
            client(
                3,
                "console",
                &json!({ "uplink_device_mac": GATEWAY_MAC, "switch_port": 4 }),
            ),
        ]
    }

    #[test]
    fn a_gateway_lists_the_clients_of_the_devices_behind_it() {
        let text = clients_tab(fleet(3), everyone(), 1);
        assert!(text.contains("client 1 of 3"), "{text}");
        for name in ["nas-vault", "phone", "console"] {
            assert!(text.contains(name), "{name} is missing:\n{text}");
        }
        // Each row names the device its client attaches to.
        assert!(text.contains("Via"), "{text}");
        let row = |name: &str| {
            text.lines()
                .find(|line| line.contains(name))
                .unwrap_or_default()
                .to_owned()
        };
        assert!(row("nas-vault").contains("sw-core"), "{text}");
        assert!(row("phone").contains("ap-loft"), "{text}");
        assert!(!row("console").contains("gw-harbor"), "{text}");
    }

    #[test]
    fn a_switch_lists_only_its_own_clients() {
        let text = clients_tab(fleet(3), everyone(), 2);
        assert!(text.contains("client 1 of 1"), "{text}");
        assert!(text.contains("nas-vault"), "{text}");
        assert!(!text.contains("phone"), "an access point's client:\n{text}");
        assert!(!text.contains("Via"), "a column of dashes:\n{text}");
    }

    #[test]
    fn the_list_follows_a_device_that_is_renamed_or_taken_off_the_gateway() {
        let mut screen = open_tab(fleet(3), everyone(), 1);
        assert!(text(&screen).contains("client 1 of 3"));

        let mut devices = fleet(3);
        devices[1] = renamed(&devices[1], "sw-core-basement-rack");
        screen.apply_action(&Action::DevicesUpdated(Arc::new(devices.clone())));
        // The table above names the switch as well, so look at the row.
        let shown = text(&screen);
        let vault = shown.lines().find(|line| line.contains("nas-vault"));
        assert!(
            vault.is_some_and(|row| row.contains("sw-core-basement-rack")),
            "{shown}"
        );

        devices[2] = device(3, "ap-loft", &json!({}));
        screen.apply_action(&Action::DevicesUpdated(Arc::new(devices)));
        let shown = text(&screen);
        assert!(shown.contains("client 1 of 2"), "{shown}");
        assert!(!shown.contains("phone"), "{shown}");
    }

    #[test]
    fn a_client_whose_uplink_mac_is_not_here_is_not_placed_by_its_uplink_id() {
        let elsewhere = client(
            1,
            "nas-vault",
            &json!({
                "uplink_device_mac": "aa:bb:cc:dd:ee:99",
                "uplink_device_id": "device-2",
                "switch_port": 3
            }),
        );
        let shown = clients_tab(fleet(3), vec![elsewhere], 2);
        assert!(!shown.contains("nas-vault"), "{shown}");
    }

    #[test]
    fn a_count_the_list_cannot_place_does_not_blame_loading() {
        let unplaced = vec![client(1, "nas-vault", &json!({}))];
        let text = clients_tab(fleet(41), unplaced, 1);
        assert!(
            text.contains("41 clients reported, but the client list links none to this device"),
            "{text}"
        );

        let text = clients_tab(fleet(41), Vec::new(), 1);
        assert!(
            text.contains("41 clients reported, the client list has not loaded yet"),
            "{text}"
        );
    }

    #[test]
    fn a_device_that_reports_no_count_is_not_said_to_have_no_clients() {
        let mut devices = fleet(0);
        let said = clients_tab(devices.clone(), Vec::new(), 1);
        assert!(said.contains("No clients connected"), "{said}");

        let mut gateway = Device::clone(&devices[0]);
        gateway.client_count = None;
        devices[0] = Arc::new(gateway);
        let unplaced = vec![client(1, "nas-vault", &json!({}))];
        for clients in [Vec::new(), unplaced] {
            let said = clients_tab(devices.clone(), clients, 1);
            assert!(said.contains("The client list has no one on"), "{said}");
            assert!(!said.contains("No clients connected"), "{said}");
        }
    }

    #[test]
    fn uplinks_that_loop_end_the_walk() {
        let mut devices = fleet(1);
        // sw-core and ap-loft name each other and never reach the gateway.
        devices[1] = device_behind(&devices[1], AP_MAC);
        let text = clients_tab(devices, everyone(), 1);
        assert!(text.contains("client 1 of 1"), "{text}");
        assert!(text.contains("console"), "{text}");
    }
}
