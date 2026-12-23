use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEventKind};
use serde_json::json;
use unifly_api::model::{EventCategory, EventSeverity};
use unifly_api::{Client, Device, Event};

use super::EventsScreen;
use super::feed::tests::{event, event_at, idless_at};
use crate::tui::action::{Access, Action};
use crate::tui::component::Component;
use crate::tui::table::{day_label, render_lines};
use crate::tui::widgets::click::{click_label, hint_text, mouse};

const FULL: Access = Access {
    integration: true,
    session: true,
    live_events: true,
};

fn connected(access: Access) -> EventsScreen {
    let mut screen = EventsScreen::new();
    screen.update(&Action::Connected).expect("connected");
    screen
        .update(&Action::AccessUpdated(access))
        .expect("access");
    screen
}

fn receive(screen: &mut EventsScreen, minutes: impl IntoIterator<Item = u32>) {
    for minute in minutes {
        screen
            .update(&Action::EventReceived(event(minute)))
            .expect("update");
    }
}

fn press(screen: &mut EventsScreen, code: KeyCode) -> Option<Action> {
    let action = screen.handle_key_event(KeyEvent::from(code)).expect("key");
    // The app hands a pause toggle back to the screen that asked for it.
    if let Some(Action::ToggleEventPause) = action {
        screen.update(&Action::ToggleEventPause).expect("toggle");
    }
    action
}

fn draw(screen: &EventsScreen) -> Vec<String> {
    render_lines(100, 30, |frame, area| screen.render(frame, area))
}

/// What the status bar offers for the screen as it stands.
fn hints(screen: &EventsScreen) -> String {
    hint_text(&screen.hints())
}

/// The event rows a 100x30 frame shows, oldest first.
fn shown_events(screen: &EventsScreen) -> Vec<String> {
    draw(screen)
        .into_iter()
        .filter(|row| row.contains(" connected") && !row.contains("Message "))
        .map(|row| row.trim_matches(['│', ' ']).to_owned())
        .collect()
}

/// An event one minute past `minute`, in `category`, naming a device.
fn custom(minute: u32, category: &str, message: &str, device_mac: Option<&str>) -> Arc<Event> {
    Arc::new(
        serde_json::from_value(json!({
            "id": format!("custom-{minute}"),
            "timestamp": format!("2026-10-12T10:{minute:02}:00Z"),
            "category": category,
            "severity": "Warning",
            "event_type": "EVT_SW_PoeDisconnect",
            "message": message,
            "device_mac": device_mac,
            "client_mac": null,
            "site_id": null,
            "raw_key": null
        }))
        .expect("event fixture should deserialize"),
    )
}

fn device(id: &str, mac: &str, name: &str) -> Arc<Device> {
    Arc::new(
        serde_json::from_value(json!({
            "id": id, "mac": mac, "ip": "10.0.0.2", "wan_ipv6": null, "name": name,
            "model": "USW", "device_type": "Switch", "state": "Online",
            "firmware_version": null, "firmware_updatable": false, "adopted_at": null,
            "provisioned_at": null, "last_seen": null, "serial": null, "supported": true,
            "ports": [], "radios": [], "uplink_device_id": null, "uplink_device_mac": null,
            "has_switching": true, "has_access_point": false,
            "stats": {
                "uptime_secs": null, "cpu_utilization_pct": null,
                "memory_utilization_pct": null, "load_average_1m": null,
                "load_average_5m": null, "load_average_15m": null,
                "uplink_bandwidth": null, "last_heartbeat": null, "next_heartbeat": null
            },
            "client_count": 0, "origin": null
        }))
        .expect("device fixture should deserialize"),
    )
}

#[test]
fn a_replayed_backlog_does_not_duplicate_the_feed() {
    let mut screen = connected(FULL);
    receive(&mut screen, 0..5);
    receive(&mut screen, 0..5);

    let rows = draw(&screen);
    assert!(rows[0].contains("Events (5)"), "{}", rows[0]);
    assert_eq!(shown_events(&screen).len(), 5);
}

#[test]
fn a_batch_delivered_newest_first_is_listed_in_time_order() {
    let mut screen = connected(FULL);
    receive(&mut screen, [4, 2, 3, 0, 1]);

    let shown = shown_events(&screen);
    let order: Vec<_> = (0..5).map(|minute| format!("client-{minute:02}")).collect();
    for (row, expected) in shown.iter().zip(&order) {
        assert!(row.contains(expected.as_str()), "{shown:?}");
    }
}

#[test]
fn switching_controllers_drops_every_event_and_selection() {
    let mut screen = connected(FULL);
    receive(&mut screen, 0..5);
    press(&mut screen, KeyCode::Char('k'));
    press(&mut screen, KeyCode::Enter);

    screen.update(&Action::ControllerChanged).expect("update");

    assert!(screen.feed.is_empty());
    assert!(!screen.paused && !screen.detail_open);
    assert!(screen.access.is_none(), "access is the old controller's");
    assert!(draw(&screen).iter().any(|row| row.contains("Connecting")));
}

#[test]
fn the_wheel_leaves_an_empty_live_feed_running() {
    let mut screen = connected(FULL);
    screen
        .handle_mouse_event(mouse(MouseEventKind::ScrollUp, 5, 5))
        .expect("wheel handling");

    assert!(!screen.paused);
}

#[test]
fn scrolling_back_by_wheel_or_key_pauses_a_live_feed() {
    for scroll_back in [
        |screen: &mut EventsScreen| {
            screen
                .handle_mouse_event(mouse(MouseEventKind::ScrollUp, 5, 5))
                .expect("wheel handling");
        },
        |screen: &mut EventsScreen| {
            press(screen, KeyCode::Char('k'));
        },
        |screen: &mut EventsScreen| {
            press(screen, KeyCode::Up);
        },
    ] {
        let mut screen = connected(FULL);
        receive(&mut screen, 0..5);

        scroll_back(&mut screen);

        assert!(screen.paused);
        let selected = screen.selected().expect("a cursor");
        assert_eq!(selected.message, "client-03 connected");
        assert!(draw(&screen).iter().any(|row| row.contains("paused")));
    }

    // Scrolling forward on a live feed has nowhere to go.
    let mut screen = connected(FULL);
    receive(&mut screen, 0..5);
    press(&mut screen, KeyCode::Char('j'));
    assert!(!screen.paused);
}

#[test]
fn paging_keys_scroll_back_from_a_live_feed() {
    let mut screen = connected(FULL);
    receive(&mut screen, 0..40);
    draw(&screen);

    screen
        .handle_key_event(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL))
        .expect("page up");
    assert!(screen.paused);
    let page = screen.page.get();
    assert_eq!(
        screen.selected().expect("cursor").message,
        format!("client-{:02} connected", 39 - page)
    );

    press(&mut screen, KeyCode::Char('g'));
    assert_eq!(
        screen.selected().expect("cursor").message,
        "client-00 connected"
    );
}

#[test]
fn the_oldest_events_fill_the_list_instead_of_collapsing_it() {
    let mut screen = connected(FULL);
    receive(&mut screen, 0..40);
    let live = shown_events(&screen).len();
    assert!(live > 5, "the fixture needs a list of several rows");

    press(&mut screen, KeyCode::Char(' '));
    press(&mut screen, KeyCode::Char('g'));
    let top = shown_events(&screen);
    assert_eq!(top.len(), live, "{top:?}");
    assert!(top[0].contains("client-00"), "{top:?}");

    // Holding `k` at the top changes nothing.
    for _ in 0..5 {
        press(&mut screen, KeyCode::Char('k'));
    }
    assert_eq!(shown_events(&screen), top);
}

#[test]
fn a_live_list_ends_on_its_newest_event_with_no_row_under_it() {
    let mut screen = connected(FULL);
    receive(&mut screen, 0..40);

    for (width, height) in [(80, 24), (100, 30), (183, 47)] {
        let text = render_lines(width, height, |frame, area| screen.render(frame, area));
        let newest = text
            .iter()
            .position(|row| row.contains("client-39 connected"))
            .unwrap_or_else(|| panic!("newest event missing:\n{}", text.join("\n")));
        assert!(
            text[newest + 1].starts_with('\u{2570}'),
            "newest event not on the last row:\n{}",
            text.join("\n")
        );
        // Live is said once, by the chip or the title, and the border
        // carries a position only while the feed is paused.
        let all = text.join("\n");
        assert_eq!(all.matches("live").count(), 1, "{all}");
        assert!(!all.contains("auto-scrolling"), "{all}");
        assert!(!text[newest + 1].contains("event"), "{}", text[newest + 1]);
    }
}

#[test]
fn pausing_moves_no_row_and_the_border_says_where_the_cursor_is() {
    let mut screen = connected(FULL);
    receive(&mut screen, 0..40);
    let live = shown_events(&screen);

    press(&mut screen, KeyCode::Char('k'));
    let paused: Vec<String> = shown_events(&screen)
        .into_iter()
        .map(|row| row.trim_start_matches(['\u{25B8}', ' ']).to_owned())
        .collect();
    assert_eq!(paused, live, "pausing moved the rows");
    let rows = draw(&screen);
    let border = rows.last().expect("a bottom border");
    assert!(
        border.ends_with("event 39 of 40 \u{256F}"),
        "against the right corner: {border}"
    );
}

#[test]
fn a_paused_feed_holds_still_and_counts_what_arrived() {
    let mut screen = connected(FULL);
    receive(&mut screen, 0..40);

    press(&mut screen, KeyCode::Char(' '));
    let paused = shown_events(&screen);
    assert!(paused.last().is_some_and(|row| row.contains("client-39")));
    receive(&mut screen, 40..45);
    assert_eq!(shown_events(&screen), paused, "new events moved the view");
    assert!(
        draw(&screen).iter().any(|row| row.contains("5 new")),
        "{}",
        draw(&screen).join("\n")
    );

    // Scrolled back, the view holds its place as well.
    for _ in 0..3 {
        press(&mut screen, KeyCode::Char('k'));
    }
    let scrolled = shown_events(&screen);
    receive(&mut screen, 45..50);
    assert_eq!(shown_events(&screen), scrolled, "new events moved the view");

    // The newest event clears the count, and resuming follows the feed.
    press(&mut screen, KeyCode::Char('G'));
    assert!(
        shown_events(&screen)
            .last()
            .is_some_and(|row| row.contains("client-49"))
    );
    assert_eq!(screen.unseen, 0);
    press(&mut screen, KeyCode::Char('k'));
    press(&mut screen, KeyCode::Char(' '));
    assert!(!screen.paused);
    assert!(
        shown_events(&screen)
            .last()
            .is_some_and(|row| row.contains("client-49"))
    );
}

#[test]
fn a_paused_cursor_follows_its_event_through_evictions_and_late_arrivals() {
    let mut screen = connected(FULL);
    screen.feed = super::listing::Listing::new(5);
    receive(&mut screen, 2..7);
    press(&mut screen, KeyCode::Char(' '));
    press(&mut screen, KeyCode::Char('k'));
    assert_eq!(
        screen.selected().expect("cursor").message,
        "client-05 connected"
    );

    // Newer events push the oldest out from under the cursor's index.
    receive(&mut screen, 7..9);
    assert_eq!(
        screen.selected().expect("cursor").message,
        "client-05 connected"
    );

    // Once its own event is gone, the cursor rests on the oldest left.
    receive(&mut screen, 9..14);
    assert_eq!(
        screen.selected().expect("cursor").message,
        "client-09 connected"
    );
}

#[test]
fn enter_opens_the_event_in_full_and_esc_closes_it() {
    let mut screen = connected(FULL);
    receive(&mut screen, 0..3);
    let long = "sw-core port 12 lost PoE: the camera on the loading dock went dark and \
                has not answered since the breaker tripped at the north panel";
    screen
        .update(&Action::EventReceived(custom(5, "Device", long, None)))
        .expect("update");

    // The detail gives the reader's own date for it.
    let at = "2026-10-12T10:05:00Z".parse().expect("timestamp");
    let day = jiff::tz::TimeZone::system()
        .to_datetime(at)
        .strftime("%Y-%m-%d")
        .to_string();

    press(&mut screen, KeyCode::Enter);
    assert!(screen.paused && screen.detail_open);
    let text = draw(&screen).join("\n");
    for expected in [
        "\u{256d} PoE disconnect \u{2500}",
        "Warning",
        day.as_str(),
        "north panel",
    ] {
        assert!(text.contains(expected), "missing {expected:?}:\n{text}");
    }

    // The detail follows the cursor.
    press(&mut screen, KeyCode::Char('k'));
    let text = draw(&screen).join("\n");
    assert!(text.contains("\u{256d} Connected \u{2500}"), "{text}");
    assert!(
        !text.contains("EVT_"),
        "a controller code reached the screen"
    );

    let closed = press(&mut screen, KeyCode::Esc);
    assert!(closed.is_some(), "the screen takes the Esc that closes it");
    assert!(!screen.detail_open);
    let left = press(&mut screen, KeyCode::Esc);
    assert!(left.is_none(), "a second Esc is the app's");
}

#[test]
fn the_detail_jumps_to_the_devices_the_event_names() {
    let mut screen = connected(FULL);
    let core = device("dev-core", "aa:bb:cc:dd:ee:01", "sw-core");
    screen
        .update(&Action::DevicesUpdated(Arc::new(vec![Arc::clone(&core)])))
        .expect("devices");
    screen
        .update(&Action::EventReceived(custom(
            1,
            "Device",
            "sw-core port 12 lost PoE",
            Some("aa:bb:cc:dd:ee:01"),
        )))
        .expect("update");
    screen
        .update(&Action::EventReceived(custom(
            2,
            "Device",
            "a forgotten switch came back",
            Some("aa:bb:cc:dd:ee:99"),
        )))
        .expect("update");

    press(&mut screen, KeyCode::Enter);
    let unknown = press(&mut screen, KeyCode::Char('d'));
    assert!(matches!(unknown, Some(Action::Notify(_))), "{unknown:?}");
    assert!(draw(&screen).join("\n").contains("not on this controller"));
    assert_eq!(hints(&screen), "Esc close", "no device to open");

    press(&mut screen, KeyCode::Char('k'));
    let text = draw(&screen).join("\n");
    assert!(text.contains("Device    sw-core"), "{text}");
    // The key that opens it is offered once, by the status bar.
    assert!(!text.contains("opens it"), "{text}");
    assert_eq!(hints(&screen), "d device  Esc close");
    let jump = press(&mut screen, KeyCode::Char('d'));
    assert!(
        matches!(&jump, Some(Action::ShowDevice(id)) if *id == core.id),
        "{jump:?}"
    );
    let no_client = press(&mut screen, KeyCode::Char('c'));
    assert!(
        matches!(no_client, Some(Action::Notify(_))),
        "{no_client:?}"
    );
}

#[test]
fn the_detail_names_whose_address_a_message_spells_out() {
    let mut screen = connected(FULL);
    let laptop: Arc<Client> = Arc::new(
        serde_json::from_value(json!({
            "id": "client-1", "mac": "82:8b:02:66:7c:01", "ip": "10.4.20.198",
            "name": null, "hostname": "selene", "client_type": "Wireless",
            "connected_at": null, "uplink_device_id": null, "uplink_device_mac": null,
            "switch_port": null, "network_id": null, "vlan": null, "wireless": null,
            "guest_auth": null, "is_guest": false, "tx_bytes": null, "rx_bytes": null,
            "bandwidth": null, "os_name": null, "device_class": null,
            "use_fixedip": false, "fixed_ip": null, "blocked": false
        }))
        .expect("client fixture"),
    );
    screen
        .update(&Action::ClientsUpdated(Arc::new(vec![Arc::clone(&laptop)])))
        .expect("clients");
    screen
        .update(&Action::EventReceived(custom(
            1,
            "Firewall",
            "A network intrusion attempt from 171.25.193.9 to 10.4.20.198 has been detected.",
            None,
        )))
        .expect("update");

    press(&mut screen, KeyCode::Enter);
    let text = draw(&screen).join("\n");
    assert!(text.contains("IP now    selene  10.4.20.198"), "{text}");
    // An address nobody on the network holds gets no line.
    assert_eq!(text.matches("171.25.193.9").count(), 2, "{text}");
    assert_eq!(hints(&screen), "Esc close");
    let jump = press(&mut screen, KeyCode::Char('c'));
    assert!(
        matches!(jump, Some(Action::Notify(_))),
        "an address alone cannot identify a historical client"
    );
    assert!(press(&mut screen, KeyCode::Char('D')).is_none());

    // A historical MAC survives even if another client now has its IP.
    press(&mut screen, KeyCode::Esc);
    let mut old = custom(2, "Client", "Disconnected 10.4.20.198", None);
    let original = unifly_api::MacAddress::new("aa:bb:cc:dd:ee:09");
    Arc::make_mut(&mut old).client_mac = Some(original.clone());
    screen.update(&Action::EventReceived(old)).expect("event");
    press(&mut screen, KeyCode::Char('G'));
    press(&mut screen, KeyCode::Enter);
    assert!(matches!(
        press(&mut screen, KeyCode::Char('c')),
        Some(Action::Notify(_))
    ));
    assert!(
        matches!(press(&mut screen, KeyCode::Char('D')),Some(Action::DiagnoseClient(mac)) if mac == original)
    );
    assert!(hints(&screen).contains("D diagnose"));

    // The current address attribution disappears as the client leaves.
    screen
        .update(&Action::ClientsUpdated(Arc::new(Vec::new())))
        .expect("clients");
    assert!(!draw(&screen).join("\n").contains("selene"));
    assert_eq!(hints(&screen), "D diagnose  Esc close");
}

/// An IPv6 address names its holder however the message spells it.
#[test]
fn the_detail_names_whose_ipv6_address_a_message_spells_out() {
    let mut screen = connected(FULL);
    let laptop: Arc<Client> = Arc::new(
        serde_json::from_value(json!({
            "id": "client-1", "mac": "82:8b:02:66:7c:01", "ip": "10.4.20.198",
            "ipv6_addresses": ["2001:db8:3fa:0:194b:731a:4103:7ab2", "fe80::194b:731a:4103:7ab2"],
            "name": null, "hostname": "selene", "client_type": "Wireless",
            "connected_at": null, "uplink_device_id": null, "uplink_device_mac": null,
            "switch_port": null, "network_id": null, "vlan": null, "wireless": null,
            "guest_auth": null, "is_guest": false, "tx_bytes": null, "rx_bytes": null,
            "bandwidth": null, "os_name": null, "device_class": null,
            "use_fixedip": false, "fixed_ip": null, "blocked": false
        }))
        .expect("client fixture"),
    );
    screen
        .update(&Action::ClientsUpdated(Arc::new(vec![laptop])))
        .expect("clients");
    screen
        .update(&Action::EventReceived(custom(
            1,
            "Firewall",
            "Blocked [2001:DB8:3FA::194B:731A:4103:7AB2]:443 from 2001:db8:77::9.",
            None,
        )))
        .expect("update");

    press(&mut screen, KeyCode::Enter);
    let text = draw(&screen).join("\n");
    assert!(
        text.contains("IP now    selene  2001:db8:3fa:0:194b:731a:4103:7ab2"),
        "{text}"
    );
    assert_eq!(hints(&screen), "Esc close");
}

#[test]
fn h_and_l_step_the_category_filter() {
    let mut screen = connected(FULL);
    receive(&mut screen, 0..4);
    screen
        .update(&Action::EventReceived(custom(
            1,
            "Device",
            "ap-loft upgraded",
            None,
        )))
        .expect("update");
    screen
        .update(&Action::EventReceived(custom(
            2,
            "Network",
            "WAN latency rose",
            None,
        )))
        .expect("update");

    press(&mut screen, KeyCode::Char('l'));
    let rows = draw(&screen);
    assert!(rows[0].contains("Events (1 of 6)"), "{}", rows[0]);
    assert!(rows.iter().any(|row| row.contains("ap-loft upgraded")));
    assert_eq!(shown_events(&screen), Vec::<String>::new());

    press(&mut screen, KeyCode::Right);
    assert!(draw(&screen)[0].contains("Events (4 of 6)"));
    press(&mut screen, KeyCode::Char('h'));
    press(&mut screen, KeyCode::Left);
    assert!(draw(&screen)[0].contains("Events (6)"));
    // The strip wraps.
    press(&mut screen, KeyCode::Char('h'));
    assert_eq!(screen.feed.category(), Some(EventCategory::Unknown));
    assert!(
        draw(&screen)
            .iter()
            .any(|row| row.contains("No events match the filter"))
    );
}

#[test]
fn tapping_a_category_filters_by_it() {
    let mut screen = connected(FULL);
    receive(&mut screen, 0..4);
    screen
        .update(&Action::EventReceived(custom(
            2,
            "Network",
            "WAN latency rose",
            None,
        )))
        .expect("update");

    let rows = draw(&screen);
    screen
        .handle_mouse_event(click_label(&rows, "Device  Client", "Network"))
        .expect("click");
    assert!(draw(&screen)[0].contains("Events (1 of 5)"));
    let rows = draw(&screen);
    screen
        .handle_mouse_event(click_label(&rows, "Device  Client", "All"))
        .expect("click");
    assert!(draw(&screen)[0].contains("Events (5)"));
}

#[test]
fn search_filters_by_message_text() {
    let mut screen = connected(FULL);
    receive(&mut screen, 0..40);
    assert_eq!(screen.search_query(), Some(""), "search opens here");

    screen
        .update(&Action::SearchInput("CLIENT-3".into()))
        .expect("search");
    let rows = draw(&screen);
    assert!(
        rows[0].contains("Events (10 of 40) [\"CLIENT-3\"]"),
        "{}",
        rows[0]
    );
    assert_eq!(screen.search_query(), Some("CLIENT-3"));

    screen.update(&Action::CloseSearch).expect("close");
    assert!(draw(&screen)[0].contains("Events (40)"));
}

#[test]
fn a_filter_that_hides_the_open_event_closes_its_detail() {
    let mut screen = connected(FULL);
    receive(&mut screen, 0..10);
    press(&mut screen, KeyCode::Enter);
    assert!(screen.detail_open);

    screen
        .update(&Action::SearchInput("client-03".into()))
        .expect("search");

    assert!(!screen.detail_open);
    assert_eq!(
        screen.selected().expect("cursor").message,
        "client-03 connected"
    );
}

/// Forty events five hours apart, each naming its number and the local
/// day it happened on, under the day's name as the list writes it.
fn spread_over_days() -> (EventsScreen, Vec<(String, String)>) {
    let timezone = jiff::tz::TimeZone::system();
    let today = timezone.to_datetime(jiff::Timestamp::now()).date();
    let mut screen = connected(FULL);
    let mut expected = Vec::new();
    for step in 0..40_i64 {
        let mut late = (*idless_at("2026-10-03T00:30:00Z")).clone();
        late.timestamp += jiff::SignedDuration::from_hours(5 * step);
        late.message = format!("event-{step:02} connected");
        let day = timezone.to_datetime(late.timestamp).date();
        expected.push((late.message.clone(), day_label(day, today)));
        screen
            .update(&Action::EventReceived(Arc::new(late)))
            .expect("update");
    }
    (screen, expected)
}

#[test]
fn a_list_over_several_days_names_each_day_above_its_events() {
    let (mut screen, expected) = spread_over_days();
    let check = |screen: &EventsScreen, cursor: &str| {
        let rows = draw(screen);
        let text = rows.join("\n");
        let mut day = None;
        let mut shown = 0;
        for row in &rows[3..29] {
            if row.starts_with("\u{2502}\u{2500}\u{2500} ") {
                day = Some(row.clone());
            } else if let Some((_, on)) = expected.iter().find(|(name, _)| row.contains(name)) {
                // An event at the top with no day of its own is older than
                // the day named right under it.
                match &day {
                    Some(day) => assert!(day.contains(on), "{row} under {day}:\n{text}"),
                    None => assert_eq!(shown, 0, "no day above {row}:\n{text}"),
                }
                shown += 1;
            }
        }
        assert!(
            !rows[28].trim_matches(['\u{2502}', ' ']).is_empty(),
            "{text}"
        );
        assert!(shown > 10, "{shown} events:\n{text}");
        assert!(text.contains(cursor), "{cursor} is off screen:\n{text}");
        rows
    };

    // A live list ends on its newest event, on the last row.
    let live = check(&screen, "event-39");
    assert!(live[28].contains("event-39"), "{}", live.join("\n"));
    // The cursor stays in view all the way up and back.
    for step in (0..39).rev() {
        press(&mut screen, KeyCode::Char('k'));
        check(&screen, &format!("event-{step:02}"));
    }
    press(&mut screen, KeyCode::Char('G'));
    let rows = check(&screen, "event-39");

    // A tap lands on the event drawn there, day lines or not.
    let tap = click_label(&rows, "event-30", "event-30");
    screen.handle_mouse_event(tap).expect("tap");
    let tapped = screen.selected().expect("cursor");
    assert_eq!(tapped.message, "event-30 connected");
}

#[test]
fn an_event_that_needs_attention_is_marked_by_shape() {
    let mut screen = connected(FULL);
    receive(&mut screen, 0..1);
    screen
        .update(&Action::EventReceived(custom(
            2,
            "Device",
            "port lost PoE",
            None,
        )))
        .expect("update");
    let mut lost = (*custom(3, "Device", "ap-dock lost contact", None)).clone();
    lost.severity = EventSeverity::Error;
    screen
        .update(&Action::EventReceived(Arc::new(lost)))
        .expect("update");

    let rows = draw(&screen);
    let lead = |message: &str| {
        let row = rows.iter().find(|row| row.contains(message));
        let row = row.unwrap_or_else(|| panic!("no {message}: {rows:#?}"));
        row.chars().skip(2).take(2).collect::<String>()
    };
    assert_eq!(lead("client-00"), "  ");
    assert_eq!(lead("lost PoE"), "\u{25b2} ");
    assert_eq!(lead("lost contact"), "\u{25a0} ");
}

#[test]
fn a_list_from_today_alone_names_no_day() {
    let mut today = connected(FULL);
    let mut now: Event = (*event(1)).clone();
    now.timestamp = jiff::Timestamp::now();
    today
        .update(&Action::EventReceived(Arc::new(now)))
        .expect("update");
    let rows = shown_events(&today);
    assert!(rows[0].chars().nth(2) == Some(':'), "time only: {rows:?}");
    let text = draw(&today).join("\n");
    assert!(!text.contains("Today"), "{text}");
}

#[test]
fn the_feed_chip_says_how_events_arrive() {
    let none = EventsScreen::new();
    assert!(draw(&none).join("\n").contains("connecting"));

    let live = connected(FULL);
    let text = draw(&live).join("\n");
    assert!(text.contains("\u{25CF} live"), "{text}");
    assert!(text.contains("No events yet"), "{text}");

    let polling = connected(Access {
        live_events: false,
        ..FULL
    });
    assert!(draw(&polling).join("\n").contains("polling"));

    let cloud = connected(Access {
        session: false,
        live_events: false,
        ..FULL
    });
    let text = draw(&cloud).join("\n");
    assert!(text.contains("\u{25CB} no access"), "{text}");
    assert!(text.contains("need a direct controller session"), "{text}");
    assert!(!text.contains("live"), "{text}");

    let mut down = connected(FULL);
    down.update(&Action::Disconnected("timed out".into()))
        .expect("update");
    assert!(draw(&down).join("\n").contains("not connected"));
}

#[test]
fn the_chips_sit_against_the_right_edge_and_hold_still_when_the_feed_pauses() {
    let mut screen = with_alarms();
    let toolbar = |screen: &EventsScreen| draw(screen)[1].clone();

    let live = toolbar(&screen);
    assert!(
        live.trim_end()
            .ends_with("Space \u{25CF} live     v alarms 2 \u{2502}"),
        "{live}"
    );
    assert!(live.starts_with("\u{2502} All  Device  Client"), "{live}");

    press(&mut screen, KeyCode::Char(' '));
    let paused = toolbar(&screen);
    assert!(
        paused.contains("Space \u{2016} paused   v alarms 2"),
        "{paused}"
    );
    assert_eq!(live.find("Space"), paused.find("Space"), "the chip moved");
    assert_eq!(live.find("v alarms"), paused.find("v alarms"));

    // Each chip is a button for its own key.
    let rows = draw(&screen);
    let tap = click_label(&rows, "v alarms", "paused");
    let action = screen.handle_mouse_event(tap).expect("tap");
    assert!(
        matches!(action, Some(Action::PressKey(key)) if key.code == KeyCode::Char(' ')),
        "{action:?}"
    );
    let tap = click_label(&rows, "v alarms", "alarms");
    let action = screen.handle_mouse_event(tap).expect("tap");
    assert!(
        matches!(action, Some(Action::PressKey(key)) if key.code == KeyCode::Char('v')),
        "{action:?}"
    );
}

#[test]
fn a_screen_too_narrow_for_the_chips_says_the_same_in_the_title_and_the_bar() {
    let mut screen = with_alarms();
    let narrow =
        |screen: &EventsScreen| render_lines(80, 22, |frame, area| screen.render(frame, area));

    let rows = narrow(&screen);
    assert!(
        rows[0].contains("Events (3)  \u{00B7}  \u{25CF} live  \u{00B7}  2 alarms"),
        "{}",
        rows[0]
    );
    assert!(!rows[1].contains("Space"), "{}", rows[1]);
    assert!(
        rows[1].contains("VPN  Other"),
        "the strip is whole: {}",
        rows[1]
    );
    let bar = hints(&screen);
    assert!(
        bar.contains("Space pause") && bar.contains("v alarms"),
        "{bar}"
    );

    press(&mut screen, KeyCode::Char(' '));
    assert!(narrow(&screen)[0].contains("\u{2016} paused"));
    assert!(hints(&screen).contains("Space resume"));

    // With room for the chips the bar leaves their keys to them.
    draw(&screen);
    let bar = hints(&screen);
    assert!(!bar.contains("Space") && !bar.contains("v alarms"), "{bar}");
}

#[test]
fn one_failed_refresh_leaves_the_feed_live() {
    let mut screen = connected(FULL);
    receive(&mut screen, 0..3);
    screen
        .update(&Action::Reconnecting { attempt: 1 })
        .expect("a refresh failed");

    let text = draw(&screen).join("\n");
    assert!(text.contains("live"), "{text}");
    assert!(!text.contains("connecting"), "{text}");
    assert_eq!(shown_events(&screen).len(), 3);
    // History can still be asked for.
    assert!(matches!(
        press(&mut screen, KeyCode::Char('o')),
        Some(Action::RequestEventHistory { .. })
    ));
}

/// The history request a key press asked for.
fn asked(action: Option<Action>) -> (u64, unifly_api::EventHistoryQuery) {
    match action {
        Some(Action::RequestEventHistory { id, query }) => (id, query),
        other => panic!("expected a history request, got {other:?}"),
    }
}

fn loaded(
    screen: &mut EventsScreen,
    (id, query): (u64, unifly_api::EventHistoryQuery),
    events: Vec<Arc<Event>>,
) -> Option<Action> {
    screen
        .update(&Action::EventHistoryLoaded {
            id,
            query,
            events: Arc::new(events),
        })
        .expect("loaded")
}

/// `count` events a second apart, ending a minute before `event(0)`.
fn older_events(count: usize) -> Vec<Arc<Event>> {
    let first = event(0).timestamp - jiff::SignedDuration::from_mins(1);
    (0..count)
        .map(|back| {
            let mut older = (*event(0)).clone();
            older.id = Some(format!("old-{back}").as_str().into());
            older.timestamp =
                first - jiff::SignedDuration::from_secs(i64::try_from(back).unwrap_or(0));
            older.message = format!("older-{back} connected");
            Arc::new(older)
        })
        .collect()
}

#[test]
fn history_preserves_repeated_clock_times_and_deduplicates_replays() {
    let first = idless_at("2026-11-01T01:30:00.001-07:00");
    let next = idless_at("2026-11-01T01:30:00.002-07:00");
    let live = idless_at("2026-11-01T01:30:00.001-08:00");
    let mut screen = connected(FULL);
    screen
        .update(&Action::EventReceived(Arc::clone(&live)))
        .expect("live event");
    let request = asked(press(&mut screen, KeyCode::Char('o')));
    assert_eq!(request.1.until, Some(live.timestamp));

    let replay = idless_at("2026-11-01T09:30:00.001Z");
    loaded(&mut screen, request, vec![replay, next, Arc::clone(&first)]);
    assert_eq!(screen.feed.len(), 3);
    assert_eq!(screen.history_reach(), Some(first.timestamp));
    let older = asked(press(&mut screen, KeyCode::Char('o')));
    assert_eq!(older.1.until, Some(first.timestamp));
}

#[test]
fn older_history_pages_back_from_the_oldest_event_held() {
    let mut screen = connected(FULL);
    receive(&mut screen, 3..6);

    let first = asked(press(&mut screen, KeyCode::Char('o')));
    assert_eq!(
        first.1,
        unifly_api::EventHistoryQuery {
            within_hours: 24,
            limit: 500,
            include_firewall: false,
            until: Some(event(3).timestamp),
        }
    );
    let rows = draw(&screen);
    assert!(
        rows[0]
            .trim_end()
            .ends_with("loading 24h of older events\u{2026} \u{256E}"),
        "against the top right corner: {}",
        rows[0]
    );
    assert_eq!(hints(&screen), "Enter details  Esc cancel");
    // A second press while the load is in flight asks for nothing.
    let busy = press(&mut screen, KeyCode::Char('o'));
    assert!(matches!(busy, Some(Action::Invalidate)), "{busy:?}");

    assert!(loaded(&mut screen, first, (0..6).map(event).collect()).is_none());
    assert_eq!(screen.feed.len(), 6);
    let text = draw(&screen).join("\n");
    assert!(text.contains("3 more events"), "{text}");
    assert!(shown_events(&screen)[0].contains("client-00"));
    // The status names the oldest event's own time, not a window.
    let oldest = jiff::tz::TimeZone::system()
        .to_datetime(event(0).timestamp)
        .strftime("back to %m-%d %H:%M")
        .to_string();
    assert!(text.contains(&oldest), "{text}");

    // The window came back short, so the next one reaches further, from
    // the event that is the oldest now.
    let second = asked(press(&mut screen, KeyCode::Char('o')));
    assert_eq!(second.1.within_hours, 72);
    assert_eq!(second.1.until, Some(event(0).timestamp));
    assert_ne!(second.0, first.0);

    // A failure for a request that is no longer waited on changes nothing.
    screen
        .update(&Action::EventHistoryFailed {
            id: first.0,
            message: "stale".into(),
        })
        .expect("stale failure");
    assert!(screen.history.loading.is_some());
    screen
        .update(&Action::EventHistoryFailed {
            id: second.0,
            message: "session expired".into(),
        })
        .expect("failed");
    assert!(
        draw(&screen)
            .join("\n")
            .contains("history: session expired")
    );
    // The failed window is asked for again.
    let retry = asked(press(&mut screen, KeyCode::Char('o')));
    assert_eq!(retry.1.within_hours, 72);
}

#[test]
fn a_full_page_stays_on_its_window_and_says_more_remain() {
    let mut screen = connected(FULL);
    receive(&mut screen, 0..3);

    let first = asked(press(&mut screen, KeyCode::Char('o')));
    let page = older_events(500);
    let oldest = page.last().expect("a page").timestamp;
    loaded(&mut screen, first, page);

    let text = draw(&screen).join("\n");
    assert!(text.contains("500 more events, o for more"), "{text}");
    let next = asked(press(&mut screen, KeyCode::Char('o')));
    assert_eq!(next.1.within_hours, 24, "the window is not spent yet");
    assert_eq!(next.1.until, Some(oldest));
}

#[test]
fn an_empty_window_widens_by_itself_until_there_is_nothing_older() {
    let mut screen = connected(FULL);
    receive(&mut screen, 0..3);

    let mut request = asked(press(&mut screen, KeyCode::Char('o')));
    let mut windows = vec![request.1.within_hours];
    // Each empty answer asks for the next window without another press.
    while let Some(next) = loaded(&mut screen, request, Vec::new()) {
        assert!(screen.history.loading.is_some(), "still shown as loading");
        request = asked(Some(next));
        windows.push(request.1.within_hours);
    }

    assert_eq!(windows, [24, 72, 168, 720]);
    let text = draw(&screen).join("\n");
    assert!(text.contains("no older events in 30d"), "{text}");
    assert!(!text.contains("nothing more"), "{text}");
}

#[test]
fn a_full_feed_says_the_limit_is_why_nothing_older_shows() {
    let mut screen = connected(FULL);
    screen.feed = super::listing::Listing::new(6);
    receive(&mut screen, 10..14);

    // The page fills the feed and its oldest rows have nowhere to go.
    let request = asked(press(&mut screen, KeyCode::Char('o')));
    loaded(&mut screen, request, (0..10).map(event).collect());
    assert_eq!(screen.feed.len(), 6);
    let text = draw(&screen).join("\n");
    assert!(
        text.contains("limit reached: the newest 6 events are kept"),
        "{text}"
    );

    // Asking again reads nothing from the controller.
    let again = press(&mut screen, KeyCode::Char('o'));
    assert!(matches!(again, Some(Action::Invalidate)), "{again:?}");
    assert!(screen.history.loading.is_none());
}

#[test]
fn esc_cancels_a_load_and_its_late_result_is_dropped() {
    let mut screen = connected(FULL);
    receive(&mut screen, 3..6);
    let first = asked(press(&mut screen, KeyCode::Char('o')));
    assert!(screen.help().iter().any(|(key, _)| *key == "Esc"));

    let cancel = press(&mut screen, KeyCode::Esc);
    assert!(
        matches!(cancel, Some(Action::CancelEventHistory)),
        "{cancel:?}"
    );
    assert!(draw(&screen).join("\n").contains("load cancelled"));
    // With nothing to cancel, Esc is the app's again.
    assert!(press(&mut screen, KeyCode::Esc).is_none());

    // The result was already on its way: nobody is waiting for it.
    assert!(loaded(&mut screen, first, (0..3).map(event).collect()).is_none());
    assert_eq!(screen.feed.len(), 3);

    let second = asked(press(&mut screen, KeyCode::Char('o')));
    assert_ne!(second.0, first.0);
    assert_eq!(
        second.1.within_hours, 24,
        "the cancelled window is not skipped"
    );
}

#[test]
fn history_needs_session_access() {
    let mut screen = connected(Access {
        session: false,
        live_events: false,
        ..FULL
    });
    for key in ['o', 'f'] {
        let action = press(&mut screen, KeyCode::Char(key));
        assert!(
            matches!(action, Some(Action::Notify(_))),
            "{key}: {action:?}"
        );
    }
    assert!(screen.history.loading.is_none());
}

#[test]
fn firewall_blocks_come_and_go_with_f() {
    let mut screen = connected(FULL);
    receive(&mut screen, 0..3);

    let on = asked(press(&mut screen, KeyCode::Char('f')));
    assert!(on.1.include_firewall);
    assert_eq!(on.1.until, None, "the blocks of the span on screen");
    let block = custom(4, "Firewall", "Blocked 203.0.113.9 to nas-vault:445", None);
    loaded(&mut screen, on, vec![event(1), block]);
    assert_eq!(screen.feed.len(), 4);
    let text = draw(&screen).join("\n");
    assert!(text.contains("+ blocks"), "{text}");
    assert!(text.contains("1 firewall block"), "{text}");
    assert!(!text.contains("1 firewall blocks"), "{text}");

    // Older pages bring their blocks along while blocks are on.
    let older = asked(press(&mut screen, KeyCode::Char('o')));
    assert!(older.1.include_firewall);
    press(&mut screen, KeyCode::Esc);

    let off = press(&mut screen, KeyCode::Char('f'));
    assert!(matches!(off, Some(Action::Invalidate)), "{off:?}");
    assert_eq!(screen.feed.len(), 3);
    assert!(!draw(&screen).join("\n").contains("Blocked 203.0.113.9"));
}

#[test]
fn firewall_blocks_are_on_only_once_their_load_succeeds() {
    let mut screen = connected(FULL);
    receive(&mut screen, 0..3);

    let on = asked(press(&mut screen, KeyCode::Char('f')));
    assert!(!screen.history.include_firewall, "asking is not having");
    let text = draw(&screen).join("\n");
    assert!(text.contains("loading firewall blocks"), "{text}");
    assert!(!text.contains("+ blocks"), "{text}");
    // `f` does nothing while the load runs, in either direction.
    let busy = press(&mut screen, KeyCode::Char('f'));
    assert!(matches!(busy, Some(Action::Invalidate)), "{busy:?}");
    assert!(screen.history.loading.is_some());

    screen
        .update(&Action::EventHistoryFailed {
            id: on.0,
            message: "forbidden".into(),
        })
        .expect("failed");
    assert!(!screen.history.include_firewall);
    let text = draw(&screen).join("\n");
    assert!(text.contains("history: forbidden"), "{text}");
    assert!(!text.contains("firewall blocks"), "{text}");

    // The next press asks again, and an older page leaves blocks out.
    let older = asked(press(&mut screen, KeyCode::Char('o')));
    assert!(!older.1.include_firewall);
    press(&mut screen, KeyCode::Esc);
    let again = asked(press(&mut screen, KeyCode::Char('f')));
    assert!(again.1.include_firewall);
}

#[test]
fn a_paused_feed_holds_its_rows_when_older_history_lands() {
    let mut screen = connected(FULL);
    receive(&mut screen, 20..50);
    press(&mut screen, KeyCode::Char(' '));
    for _ in 0..8 {
        press(&mut screen, KeyCode::Char('k'));
    }
    let before = shown_events(&screen);
    let cursor = screen.selected().expect("cursor").message.clone();

    let request = asked(press(&mut screen, KeyCode::Char('o')));
    loaded(&mut screen, request, (0..20).map(event).collect());

    assert_eq!(screen.feed.len(), 50);
    assert_eq!(shown_events(&screen), before, "no row moved");
    assert_eq!(screen.selected().expect("cursor").message, cursor);
}

#[test]
fn a_paused_feed_at_its_cap_holds_its_rows_as_new_events_arrive() {
    let mut screen = connected(FULL);
    screen.feed = super::listing::Listing::new(40);
    receive(&mut screen, 10..50);
    press(&mut screen, KeyCode::Char(' '));
    let before = shown_events(&screen);
    let cursor = screen.selected().expect("cursor").message.clone();

    // Each arrival pushes the oldest event out of a full feed.
    receive(&mut screen, 50..55);

    assert_eq!(screen.feed.len(), 40);
    assert_eq!(shown_events(&screen), before, "no row moved");
    assert_eq!(screen.selected().expect("cursor").message, cursor);
}

#[test]
fn a_detail_closes_when_its_event_falls_off_a_full_feed() {
    let mut screen = connected(FULL);
    screen.feed = super::listing::Listing::new(5);
    receive(&mut screen, 0..5);
    press(&mut screen, KeyCode::Char('g'));
    press(&mut screen, KeyCode::Enter);
    assert!(screen.detail_open);
    assert_eq!(
        screen.selected().expect("cursor").message,
        "client-00 connected"
    );

    receive(&mut screen, [5]);

    assert!(!screen.detail_open, "the event it described is gone");
    assert_eq!(
        screen.selected().expect("cursor").message,
        "client-01 connected"
    );
}

#[test]
fn p_says_why_the_heatmap_cannot_show_on_a_small_terminal() {
    let mut screen = connected(FULL);
    receive(&mut screen, 0..40);
    render_lines(100, 12, |frame, area| screen.render(frame, area));

    let refused = press(&mut screen, KeyCode::Char('p'));
    assert!(matches!(refused, Some(Action::Notify(_))), "{refused:?}");
    assert_eq!(screen.heatmap, None, "nothing was toggled");

    render_lines(100, 30, |frame, area| screen.render(frame, area));
    let toggled = press(&mut screen, KeyCode::Char('p'));
    assert!(matches!(toggled, Some(Action::Invalidate)), "{toggled:?}");
}

#[test]
fn a_tapped_row_takes_the_cursor_and_a_second_tap_opens_it() {
    let mut screen = connected(FULL);
    receive(&mut screen, 0..6);

    let rows = draw(&screen);
    let tap = click_label(&rows, "client-02", "client-02");
    screen.handle_mouse_event(tap).expect("tap");
    assert!(screen.paused);
    assert_eq!(
        screen.selected().expect("cursor").message,
        "client-02 connected"
    );
    assert!(!screen.detail_open);

    screen.handle_mouse_event(tap).expect("second tap");
    assert!(screen.detail_open);
}

#[test]
fn the_heatmap_yields_to_the_list_on_short_terminals_and_p_toggles_it() {
    let mut screen = connected(FULL);
    receive(&mut screen, 0..40);
    let heatmap = |screen: &EventsScreen, height| {
        render_lines(100, height, |frame, area| screen.render(frame, area))
            .iter()
            .any(|row| row.contains("  Mon "))
    };

    assert!(heatmap(&screen, 40));
    assert!(!heatmap(&screen, 22), "a short list keeps its rows");

    press(&mut screen, KeyCode::Char('p'));
    assert!(heatmap(&screen, 22), "asked for, it shows where it fits");
    press(&mut screen, KeyCode::Char('p'));
    assert!(!heatmap(&screen, 40));
}

#[test]
fn a_detail_beside_the_list_leaves_the_heatmap_and_the_rows_in_place() {
    let mut screen = connected(FULL);
    receive(&mut screen, 0..40);
    let draw = |screen: &EventsScreen, width| {
        render_lines(width, 50, |frame, area| screen.render(frame, area))
    };
    let events = |rows: &[String]| rows.iter().filter(|row| row.contains(" connected")).count();
    let list = events(&draw(&screen, 183));

    press(&mut screen, KeyCode::Enter);
    let wide = draw(&screen, 183);
    let header = wide
        .iter()
        .find(|row| row.contains("Category  Message"))
        .unwrap_or_else(|| panic!("no header: {wide:#?}"));
    assert!(header.contains("\u{256d} Connected "), "{header}");
    assert!(wide.iter().any(|row| row.contains("  Mon ")), "{wide:#?}");
    assert!(events(&wide) >= list, "{wide:#?}");

    let narrow = draw(&screen, 100);
    assert!(!narrow.iter().any(|row| row.contains("  Mon ")));
    let pane = narrow
        .iter()
        .position(|row| row.contains("\u{256d} Connected "))
        .unwrap_or_else(|| panic!("no detail: {narrow:#?}"));
    assert!(narrow[pane - 1].contains(" connected"), "{narrow:#?}");
}

#[test]
fn the_heatmap_takes_one_row_above_its_weekdays() {
    let mut screen = connected(FULL);
    receive(&mut screen, 0..40);

    let rows = render_lines(100, 40, |frame, area| screen.render(frame, area));
    // The axis sits right under the toolbar, with the scale at its end,
    // lined up under the chips.
    assert!(
        rows[2].contains("00") && rows[2].contains("22"),
        "{}",
        rows[2]
    );
    assert!(
        rows[2]
            .trim_end()
            .ends_with("less \u{2591}\u{2592}\u{2593}\u{2588} more \u{2502}"),
        "{}",
        rows[2]
    );
    assert_eq!(
        rows[1].trim_end().chars().count(),
        rows[2].trim_end().chars().count()
    );
    assert!(rows[3].contains("  Mon "), "{}", rows[3]);
    assert!(rows[10].contains("Category"), "{}", rows[10]);

    // A narrower screen keeps the axis and gives up the scale.
    let rows = render_lines(80, 40, |frame, area| screen.render(frame, area));
    assert!(
        rows[2].contains("22") && !rows[2].contains("less"),
        "{}",
        rows[2]
    );
}

#[test]
fn the_hints_and_help_follow_the_mode() {
    let mut screen = connected(FULL);
    assert_eq!(
        hints(&screen),
        "o older  f firewall blocks  p heatmap",
        "an empty feed has nothing to open"
    );

    receive(&mut screen, 0..6);
    draw(&screen);
    assert_eq!(
        hints(&screen),
        "Enter details  o older  f firewall blocks  p heatmap"
    );
    assert!(screen.help().iter().any(|(key, _)| *key == "Enter"));
    // The screen draws no hint row of its own.
    let text = draw(&screen).join("\n");
    assert!(!text.contains("Enter details"), "{text}");

    press(&mut screen, KeyCode::Char(' '));
    press(&mut screen, KeyCode::Enter);
    assert_eq!(hints(&screen), "Esc close", "no device to open");
    assert!(!draw(&screen).join("\n").contains("Esc close"));
    assert!(screen.help().iter().any(|(key, _)| *key == "Esc"));
    assert!(!screen.help().iter().any(|(key, _)| *key == "Enter"));

    // Navigation and the keys the chips carry stay in the help overlay.
    press(&mut screen, KeyCode::Esc);
    let help = screen.help();
    for key in ["Space", "v", "h/l \u{2190}/\u{2192}", "p", "o", "f"] {
        assert!(help.iter().any(|(keys, _)| *keys == key), "{key}");
    }

    // A session-less profile is offered no load it cannot run.
    let cloud = connected(Access {
        session: false,
        live_events: false,
        ..FULL
    });
    assert_eq!(hints(&cloud), "p heatmap");
}

#[test]
fn a_key_storm_on_a_tiny_terminal_draws_without_panicking() {
    let mut screen = connected(FULL);
    receive(&mut screen, 0..30);
    screen
        .update(&Action::EventReceived(event_at(31, None)))
        .expect("update");
    for code in [
        KeyCode::Char('k'),
        KeyCode::Enter,
        KeyCode::Char('g'),
        KeyCode::Char('l'),
        KeyCode::Char('p'),
        KeyCode::Char('G'),
        KeyCode::Char('h'),
        KeyCode::Char(' '),
        KeyCode::Enter,
        KeyCode::Esc,
    ] {
        press(&mut screen, code);
        for (width, height) in [(40, 10), (20, 6), (8, 3), (1, 1)] {
            render_lines(width, height, |frame, area| screen.render(frame, area));
        }
    }
}

#[test]
fn list_header_lines_up_with_the_rows() {
    let mut screen = connected(FULL);
    receive(&mut screen, [5]);

    let text = draw(&screen);
    let header = text
        .iter()
        .find(|row| row.contains("Category"))
        .expect("list header");
    let row = text
        .iter()
        .find(|row| row.contains("client-05"))
        .expect("event row");
    assert_eq!(header.find("Category"), row.find("Client"));
    assert_eq!(header.find("Message"), row.find("client-05"));
}

fn alarm(id: &str, minute: u32, message: &str, archived: bool) -> unifly_api::model::Alarm {
    serde_json::from_value(json!({
        "id": id,
        "timestamp": format!("2026-10-12T08:{minute:02}:00Z"),
        "category": "Device",
        "severity": "Error",
        "message": message,
        "archived": archived,
        "device_mac": "aa:bb:cc:dd:ee:01",
        "site_id": null
    }))
    .expect("alarm fixture should deserialize")
}

fn with_alarms() -> EventsScreen {
    let mut screen = connected(FULL);
    receive(&mut screen, 0..3);
    screen
        .update(&Action::AlarmsLoaded(Arc::new(vec![
            alarm("alarm-old", 5, "ap-dock lost contact", false),
            alarm("alarm-new", 40, "sw-core port 12 lost PoE", false),
            alarm("alarm-done", 50, "WAN2 came back", true),
        ])))
        .expect("alarms");
    screen
}

#[test]
fn an_alarm_list_adds_its_age_and_category_only_beside_whole_messages() {
    let long = "a camera on the loading dock went dark: sw-core port 12 link down";
    let mut screen = with_alarms();
    let mut recent = alarm("alarm-now", 41, long, false);
    recent.timestamp = jiff::Timestamp::now() - jiff::SignedDuration::from_hours(3);
    screen
        .update(&Action::AlarmsLoaded(Arc::new(vec![recent])))
        .expect("alarms");
    press(&mut screen, KeyCode::Char('v'));

    let at = |width| render_lines(width, 5, |frame, area| screen.render(frame, area));
    let narrow = at(100);
    assert!(narrow[2].contains(long), "{narrow:#?}");
    assert!(!narrow[1].contains("Category") && !narrow[1].contains("Age"));
    let wide = at(140);
    assert!(wide[2].contains("3 h ago"), "{wide:#?}");
    assert!(wide[1].contains("Category"), "{wide:#?}");
}

#[test]
fn v_opens_the_alarms_view_and_reads_them_again() {
    let mut screen = with_alarms();
    let feed = draw(&screen).join("\n");
    assert!(feed.contains("v alarms 2"), "the feed counts them: {feed}");

    let opened = press(&mut screen, KeyCode::Char('v'));
    assert!(matches!(opened, Some(Action::RequestAlarms)), "{opened:?}");
    let rows = draw(&screen);
    assert!(rows[0].contains("Alarms (2)"), "{}", rows[0]);
    assert!(
        rows[0].trim_end().ends_with("1 archived \u{256E}"),
        "{}",
        rows[0]
    );
    // The count is said once, and the list starts under the title.
    let text = rows.join("\n");
    assert!(!text.contains("active"), "{text}");
    assert!(rows[1].contains("Severity"), "{}", rows[1]);
    assert_eq!(
        hints(&screen),
        "x archive  X archive all  r reload  v events"
    );
    assert!(
        !text.contains("WAN2 came back"),
        "archived alarms are out: {text}"
    );
    let newest = text.find("sw-core port 12").expect("newest alarm");
    let oldest = text.find("ap-dock lost contact").expect("oldest alarm");
    assert!(newest < oldest, "newest first:\n{text}");
    assert!(
        screen.search_query().is_none(),
        "search has nothing to filter"
    );

    // Esc and `v` both return to the feed.
    let back = press(&mut screen, KeyCode::Esc);
    assert!(back.is_some() && screen.view == super::View::Feed);
    press(&mut screen, KeyCode::Char('v'));
    press(&mut screen, KeyCode::Char('v'));
    assert!(draw(&screen)[0].contains("Events (3)"));
}

#[test]
fn x_asks_to_archive_the_alarm_under_the_cursor() {
    use unifly_api::Command;

    let mut screen = with_alarms();
    press(&mut screen, KeyCode::Char('v'));
    press(&mut screen, KeyCode::Char('j'));

    let asked = press(&mut screen, KeyCode::Char('x'));
    let Some(Action::ShowConfirm(confirm)) = asked else {
        panic!("expected a confirmation, got {asked:?}");
    };
    let detail = confirm.detail.as_deref().unwrap_or_default();
    assert!(detail.starts_with("ap-dock lost contact"), "{detail}");
    assert!(detail.contains("groups with it"), "{detail}");
    let Action::Run { command, .. } = *confirm.action else {
        panic!("expected a command");
    };
    assert!(
        matches!(&*command, Command::ArchiveAlarm { id } if id.to_string() == "alarm-old"),
        "{command:?}"
    );

    let all = press(&mut screen, KeyCode::Char('X'));
    let Some(Action::ShowConfirm(confirm)) = all else {
        panic!("expected a confirmation, got {all:?}");
    };
    assert!(
        confirm.prompt.contains("all 2 active alarms"),
        "{}",
        confirm.prompt
    );
    assert!(matches!(
        *confirm.action,
        Action::Run { ref command, .. } if matches!(**command, Command::ArchiveAllAlarms)
    ));
}

#[test]
fn the_alarm_cursor_stays_on_its_alarm_when_the_list_changes() {
    let mut screen = with_alarms();
    press(&mut screen, KeyCode::Char('v'));
    press(&mut screen, KeyCode::Char('j'));

    // The newer alarm is archived out from above the cursor.
    screen
        .update(&Action::AlarmsLoaded(Arc::new(vec![
            alarm("alarm-old", 5, "ap-dock lost contact", false),
            alarm("alarm-new", 40, "sw-core port 12 lost PoE", true),
        ])))
        .expect("alarms");

    let rows = draw(&screen);
    let cursor = rows
        .iter()
        .find(|row| row.contains('\u{25B8}'))
        .expect("a cursor row");
    assert!(cursor.contains("ap-dock lost contact"), "{cursor}");

    // With nothing left there is nothing to archive.
    screen
        .update(&Action::AlarmsLoaded(Arc::new(Vec::new())))
        .expect("alarms");
    let text = draw(&screen).join("\n");
    assert!(text.contains("No active alarms"), "{text}");
    assert!(press(&mut screen, KeyCode::Char('x')).is_none());
    assert!(press(&mut screen, KeyCode::Char('X')).is_none());
    assert!(press(&mut screen, KeyCode::Enter).is_none());
    // Keys that do nothing here are not offered.
    assert_eq!(hints(&screen), "r reload  v events");
    let help = screen.help();
    assert!(help.iter().all(|(keys, _)| *keys != "x" && *keys != "X"));
}

#[test]
fn an_alarm_opened_from_elsewhere_is_under_the_cursor() {
    let mut screen = with_alarms();
    let cursor_row = |screen: &EventsScreen| {
        let rows = draw(screen);
        let row = rows.iter().find(|row| row.contains('\u{25B8}'));
        row.cloned().unwrap_or_default()
    };
    for (alarm, shown) in [
        (Some("alarm-old"), "ap-dock lost contact"),
        // One that has been archived since leaves the newest selected, and
        // the view already being open does not close it.
        (Some("alarm-done"), "sw-core port 12 lost PoE"),
        (None, "sw-core port 12 lost PoE"),
    ] {
        let read = screen
            .update(&Action::ShowAlarms(alarm.map(Into::into)))
            .expect("show");
        assert!(matches!(read, Some(Action::RequestAlarms)), "{read:?}");
        let row = cursor_row(&screen);
        assert!(row.contains(shown), "{alarm:?}: {row}");
    }
}

#[test]
fn enter_opens_the_device_an_alarm_names() {
    let mut screen = with_alarms();
    let core = device("dev-core", "aa:bb:cc:dd:ee:01", "sw-core");
    screen
        .update(&Action::DevicesUpdated(Arc::new(vec![Arc::clone(&core)])))
        .expect("devices");
    press(&mut screen, KeyCode::Char('v'));
    assert!(hints(&screen).starts_with("Enter device  x archive"));

    let opened = press(&mut screen, KeyCode::Enter);
    assert!(
        matches!(&opened, Some(Action::ShowDevice(id)) if *id == core.id),
        "{opened:?}"
    );
}

#[test]
fn the_alarms_view_says_why_it_is_empty() {
    let mut cloud = connected(Access {
        session: false,
        live_events: false,
        ..FULL
    });
    let opened = press(&mut cloud, KeyCode::Char('v'));
    assert!(
        matches!(opened, Some(Action::Invalidate)),
        "nothing is read without session access: {opened:?}"
    );
    assert!(
        draw(&cloud)
            .join("\n")
            .contains("need a direct controller session")
    );

    let mut loading = connected(FULL);
    press(&mut loading, KeyCode::Char('v'));
    assert!(draw(&loading).join("\n").contains("Loading alarms"));
    loading
        .update(&Action::AlarmsFailed("forbidden".into()))
        .expect("failed");
    let text = draw(&loading).join("\n");
    assert!(text.contains("could not read alarms: forbidden"), "{text}");
    assert!(text.contains("Press r to try again"), "{text}");
    let retry = press(&mut loading, KeyCode::Char('r'));
    assert!(matches!(retry, Some(Action::RequestAlarms)), "{retry:?}");
}
