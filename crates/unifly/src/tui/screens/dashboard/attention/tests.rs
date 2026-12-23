//! What the attention survey reports, and what it stays quiet about.

use std::sync::Arc;

use serde_json::{Value, json};
use unifly_api::model::Alarm;
use unifly_api::{Client, Device, DeviceState, HealthSummary, MacAddress};

use super::super::focus::tests::{client, device};
use super::{Coverage, DashboardScreen, Level, Opens};
use crate::tui::action::{Access, Action};
use crate::tui::component::Component;
use crate::tui::screen::ScreenId;
use crate::tui::table::render_lines;

const GW: &str = "00:00:00:00:00:01";
const SW: &str = "00:00:00:00:00:02";
const AP: &str = "00:00:00:00:00:03";
const AP_2: &str = "00:00:00:00:00:04";

fn full_access() -> Access {
    Access {
        integration: true,
        session: true,
        live_events: true,
    }
}

/// `device`, changed by `edit`.
fn with(name: &str, mac: &str, kind: &str, edit: impl FnOnce(&mut Device)) -> Arc<Device> {
    let mut device = Arc::unwrap_or_clone(device(name, mac, kind));
    edit(&mut device);
    Arc::new(device)
}

fn fleet() -> Vec<Arc<Device>> {
    vec![
        device("gw", GW, "Gateway"),
        device("sw-core", SW, "Switch"),
        device("ap-loft", AP, "AccessPoint"),
    ]
}

fn ok(subsystem: &str) -> Value {
    json!({
        "subsystem": subsystem, "status": "ok", "num_adopted": null, "num_sta": null,
        "tx_bytes_r": null, "rx_bytes_r": null, "latency": null, "wan_ip": null,
        "gateways": null, "extra": {}
    })
}

fn health(reports: &[Value]) -> Action {
    let reports: Vec<HealthSummary> = reports
        .iter()
        .map(|report| serde_json::from_value(report.clone()).expect("health fixture"))
        .collect();
    Action::HealthUpdated(Arc::new(reports))
}

fn alarm(id: &str, severity: &str, message: &str, mac: Option<&str>) -> Alarm {
    serde_json::from_value(json!({
        "id": id, "timestamp": "2026-10-12T08:00:00Z", "category": "Device",
        "severity": severity, "message": message, "archived": false,
        "device_mac": mac, "site_id": null
    }))
    .expect("alarm fixture")
}

fn send(screen: &mut DashboardScreen, action: &Action) {
    screen.update(action).expect("update");
}

fn devices(screen: &mut DashboardScreen, devices: Vec<Arc<Device>>) {
    send(screen, &Action::DevicesUpdated(Arc::new(devices)));
}

fn alarms(screen: &mut DashboardScreen, alarms: Vec<Alarm>) {
    send(screen, &Action::AlarmsLoaded(Arc::new(alarms)));
}

/// A dashboard that has heard everything about a healthy site.
fn healthy() -> DashboardScreen {
    let mut screen = DashboardScreen::new();
    screen.focused = true;
    send(&mut screen, &Action::Connected);
    send(&mut screen, &Action::AccessUpdated(full_access()));
    devices(&mut screen, fleet());
    send(&mut screen, &health(&[ok("wan"), ok("wlan")]));
    alarms(&mut screen, Vec::new());
    screen
}

fn texts(screen: &DashboardScreen) -> Vec<&str> {
    screen
        .attention
        .concerns
        .iter()
        .map(|concern| concern.text.as_str())
        .collect()
}

fn draw(screen: &DashboardScreen, width: u16, height: u16) -> String {
    render_lines(width, height, |frame, area| screen.render(frame, area)).join("\n")
}

#[test]
fn a_down_device_leads_and_says_where_it_plugs_in() {
    let mut screen = healthy();
    devices(
        &mut screen,
        vec![
            with("gw", GW, "Gateway", |gw| gw.firmware_updatable = true),
            device("sw-core", SW, "Switch"),
            with("ap-loft", AP, "AccessPoint", |ap| {
                ap.state = DeviceState::Offline;
                ap.uplink_device_mac = Some(MacAddress::new(SW));
                ap.uplink_port_idx = Some(24);
            }),
        ],
    );

    assert_eq!(
        texts(&screen),
        ["ap-loft is offline", "gw has a firmware update"]
    );
    let worst = &screen.attention.concerns[0];
    assert_eq!(worst.detail.as_deref(), Some("on sw-core port 24"));
    assert_eq!(worst.opens, Opens::Device("id-ap-loft".into()));
}

#[test]
fn devices_down_behind_a_down_switch_are_one_problem() {
    let mut screen = healthy();
    let down = |uplink: Option<&'static str>| {
        move |device: &mut Device| {
            device.state = DeviceState::Offline;
            device.uplink_device_mac = uplink.map(MacAddress::new);
        }
    };
    devices(
        &mut screen,
        vec![
            device("gw", GW, "Gateway"),
            with("ap-loft", AP, "AccessPoint", down(Some(SW))),
            with("ap-mesh", AP_2, "AccessPoint", down(Some(AP))),
            with("sw-core", SW, "Switch", down(Some(GW))),
        ],
    );
    assert_eq!(texts(&screen), ["sw-core is offline"]);
    assert_eq!(
        screen.attention.concerns[0].detail.as_deref(),
        Some("2 devices behind it offline too, on gw")
    );

    // Two that name each other as their uplink are both still reported.
    devices(
        &mut screen,
        vec![
            with("ap-loft", AP, "AccessPoint", down(Some(AP_2))),
            with("ap-mesh", AP_2, "AccessPoint", down(Some(AP))),
        ],
    );
    assert_eq!(texts(&screen), ["ap-loft is offline", "ap-mesh is offline"]);
}

#[test]
fn a_subsystem_is_reported_with_its_reason_unless_a_device_row_explains_it() {
    let wifi = |status: &str| {
        let mut report = ok("wlan");
        report["status"] = json!(status);
        report["num_adopted"] = json!(9);
        report["extra"] = json!({"num_disconnected": 1});
        health(&[ok("wan"), report])
    };
    let mut screen = healthy();
    send(&mut screen, &wifi("warn"));
    assert_eq!(texts(&screen), ["WiFi is not healthy"]);
    let concern = &screen.attention.concerns[0];
    assert_eq!(concern.detail.as_deref(), Some("1 of 9 APs offline"));
    assert_eq!(concern.opens, Opens::Screen(ScreenId::Wifi));

    let mut offline = fleet();
    offline[2] = with("ap-loft", AP, "AccessPoint", |ap| {
        ap.state = DeviceState::Offline;
    });
    devices(&mut screen, offline);
    assert_eq!(texts(&screen), ["ap-loft is offline"]);

    send(&mut screen, &wifi("error"));
    assert_eq!(texts(&screen), ["WiFi is failing", "ap-loft is offline"]);
}

#[test]
fn losing_the_internet_is_critical_and_says_how_far_it_reaches() {
    let mut screen = healthy();
    let mut www = ok("www");
    www["status"] = json!("error");
    send(&mut screen, &health(&[ok("wan"), www]));

    let concern = &screen.attention.concerns[0];
    assert_eq!(concern.text, "The internet is unreachable");
    assert_eq!(concern.level, Level::Critical);
    assert_eq!(
        concern.detail.as_deref(),
        Some("the WAN link is up, nothing past it answers")
    );
    assert_eq!(concern.opens, Opens::Device("id-gw".into()));

    // An unused VPN reports itself as unknown, which is not trouble.
    let mut vpn = ok("vpn");
    vpn["status"] = json!("unknown");
    send(&mut screen, &health(&[ok("wan"), vpn]));
    assert!(
        screen.attention.concerns.is_empty(),
        "{:?}",
        screen.attention.concerns
    );
}

#[test]
fn a_weak_access_point_needs_more_than_one_unhappy_client() {
    let wireless = |index: u32, score: u8| -> Arc<Client> {
        let name = format!("phone-{index}");
        let mac = format!("00:00:00:00:10:{index:02}");
        let mut client = Arc::unwrap_or_clone(client(&name, &mac, 1_000));
        client.uplink_device_mac = Some(MacAddress::new(AP));
        client.wireless = Some(
            serde_json::from_value(json!({
                "ssid": "Home", "bssid": AP, "channel": 36, "frequency_ghz": 5.0,
                "signal_dbm": -70, "noise_dbm": null, "satisfaction": score,
                "tx_rate_kbps": null, "rx_rate_kbps": null
            }))
            .expect("wireless fixture"),
        );
        Arc::new(client)
    };
    let mut screen = healthy();
    let clients = |clients: Vec<Arc<Client>>| Action::ClientsUpdated(Arc::new(clients));
    send(
        &mut screen,
        &clients(vec![wireless(1, 30), wireless(2, 40)]),
    );
    assert!(
        screen.attention.concerns.is_empty(),
        "{:?}",
        screen.attention.concerns
    );

    let few = [(1, 70), (2, 60), (3, 80)];
    let few = few.map(|(index, score)| wireless(index, score));
    send(&mut screen, &clients(few.to_vec()));
    assert_eq!(texts(&screen), ["WiFi on ap-loft is only fair, 70%"]);
    assert_eq!(
        screen.attention.concerns[0].detail.as_deref(),
        Some("3 clients, the weakest phone-2 at 60%")
    );
}

#[test]
fn an_alarm_a_device_row_explains_is_not_repeated() {
    let mut screen = healthy();
    let mut fleet = fleet();
    fleet[2] = with("ap-loft", AP, "AccessPoint", |ap| {
        ap.state = DeviceState::Offline;
    });
    devices(&mut screen, fleet);
    alarms(
        &mut screen,
        vec![
            alarm("a", "Error", "ap-loft lost contact", Some(AP)),
            alarm("b", "Warning", "Port 12 went dark.", Some(SW)),
            alarm("c", "Warning", "Port 12 went dark.", Some(SW)),
        ],
    );

    assert_eq!(texts(&screen), ["ap-loft is offline", "Port 12 went dark"]);
    let again = &screen.attention.concerns[1];
    assert_eq!(again.detail.as_deref(), Some("raised 2 times"));
    assert!(matches!(&again.opens, Opens::Alarm(Some(_))));

    // An update does not explain a fault, so both are listed.
    let mut fleet = self::fleet();
    fleet[2] = with("ap-loft", AP, "AccessPoint", |ap| {
        ap.state = DeviceState::Updating;
    });
    devices(&mut screen, fleet);
    let listed = texts(&screen);
    assert!(listed.contains(&"ap-loft lost contact"), "{listed:?}");
    assert!(listed.contains(&"ap-loft is updating"), "{listed:?}");
}

#[test]
fn a_device_row_hides_only_the_alarm_it_explains() {
    let mut screen = healthy();
    let mut fleet = fleet();
    fleet[1] = with("sw-core", SW, "Switch", |switch| {
        switch.state = DeviceState::Offline;
        switch.firmware_updatable = true;
    });
    fleet[2] = with("ap-loft", AP, "AccessPoint", |ap| {
        ap.firmware_updatable = true;
    });
    devices(&mut screen, fleet);
    alarms(
        &mut screen,
        vec![
            alarm("a", "Warning", "sw-core disconnected.", Some(SW)),
            alarm("b", "Error", "sw-core was disconnected", Some(SW)),
            alarm("c", "Critical", "Power supply 2 failed", Some(SW)),
            alarm("d", "Info", "Firmware 7.1 is available", Some(AP)),
            alarm("e", "Info", "ap-loft changed its channel", Some(AP)),
            alarm("f", "Error", "Port 4 disconnected", Some(SW)),
        ],
    );

    assert_eq!(
        texts(&screen),
        [
            "sw-core is offline",
            "Power supply 2 failed",
            "Port 4 disconnected",
            "ap-loft changed its channel",
            "ap-loft has a firmware update",
        ]
    );
}

#[test]
fn a_backlog_of_alarms_shares_a_row_that_opens_the_list() {
    let mut screen = healthy();
    let backlog = (0..40).map(|index| {
        let severity = if index == 39 { "Error" } else { "Warning" };
        alarm(
            &index.to_string(),
            severity,
            &format!("alarm {index}"),
            None,
        )
    });
    alarms(&mut screen, backlog.collect());

    assert_eq!(screen.attention.concerns.len(), 4);
    assert_eq!(
        screen.attention.concerns[0].text, "alarm 39",
        "the worst is listed"
    );
    let rest = &screen.attention.concerns[3];
    assert_eq!(rest.text, "37 more alarms");
    assert!(matches!(rest.opens.action(), Action::ShowAlarms(None)));
}

#[test]
fn many_devices_doing_one_thing_share_a_row() {
    let mut screen = healthy();
    let outdated = |device: &mut Device| device.firmware_updatable = true;
    devices(
        &mut screen,
        vec![
            with("sw-core", SW, "Switch", outdated),
            with("ap-loft", AP, "AccessPoint", outdated),
        ],
    );
    assert_eq!(texts(&screen), ["2 devices have firmware updates"]);
    let concern = &screen.attention.concerns[0];
    assert_eq!(concern.detail.as_deref(), Some("sw-core, ap-loft"));
    assert_eq!(concern.opens, Opens::Screen(ScreenId::Devices));
}

#[test]
fn all_clear_is_said_only_once_everything_was_looked_at() {
    let mut screen = DashboardScreen::new();
    let says = |screen: &DashboardScreen, gap: &str| {
        for (width, height) in [(80, 22), (120, 34), (185, 50)] {
            let text = draw(screen, width, height);
            assert!(!text.contains("All clear"), "claimed too much:\n{text}");
            let first = gap.split_inclusive(' ').take(5).collect::<String>();
            assert!(text.contains(first.trim_end()), "missing {gap:?}:\n{text}");
        }
    };
    says(&screen, "Connecting");
    send(&mut screen, &Action::Connected);
    says(&screen, "Checking the network");
    send(&mut screen, &Action::AccessUpdated(full_access()));
    devices(&mut screen, fleet());
    says(&screen, "Reading the alarms");
    alarms(&mut screen, Vec::new());
    says(&screen, "Site health has not been read");
    send(&mut screen, &health(&[ok("wan")]));

    let text = draw(&screen, 80, 22);
    assert!(
        text.contains("All clear, 3 devices online and no active alarms"),
        "{text}"
    );

    let mut keyless = full_access();
    keyless.session = false;
    send(&mut screen, &Action::AccessUpdated(keyless));
    says(&screen, "Alarms and site health need a controller session");
}

#[test]
fn a_failed_alarm_read_clears_no_alarm_and_admits_the_gap() {
    let mut screen = healthy();
    alarms(
        &mut screen,
        vec![alarm("a", "Warning", "Port 12 is dark", None)],
    );
    send(&mut screen, &Action::AlarmsFailed("timed out".into()));

    assert_eq!(texts(&screen), ["Port 12 is dark"]);
    assert_eq!(
        screen.coverage(),
        Coverage::Except("Alarms could not be read")
    );
    let text = draw(&screen, 120, 34);
    assert!(text.contains("Alarms could not be read"), "{text}");
}

#[test]
fn health_that_was_not_read_again_or_says_nothing_is_not_all_clear() {
    let gap = |screen: &DashboardScreen, why: &'static str| {
        assert_eq!(screen.coverage(), Coverage::Except(why));
        let text = draw(screen, 185, 50);
        assert!(!text.contains("All clear"), "{text}");
        assert!(text.contains(why), "{text}");
    };
    let mut screen = healthy();
    assert_eq!(screen.coverage(), Coverage::Full);

    let mut failing = ok("wan");
    failing["status"] = json!("warning");
    send(&mut screen, &health(&[failing]));
    send(&mut screen, &Action::HealthFailed);
    // The rest of the site is still fresh, and clears no old problem.
    devices(&mut screen, fleet());
    gap(&screen, "Site health could not be read");
    assert_eq!(texts(&screen), ["The internet connection is unsteady"]);

    let mut unknown = ok("wan");
    unknown["status"] = json!("unknown");
    send(&mut screen, &health(&[unknown.clone()]));
    gap(&screen, "The controller reports no site health");

    // One part it knows nothing of, such as a VPN nobody set up, is no gap.
    send(&mut screen, &health(&[unknown, ok("wlan")]));
    assert_eq!(screen.coverage(), Coverage::Full);
}

#[test]
fn a_controller_that_stopped_answering_is_the_first_problem() {
    let mut screen = healthy();
    send(&mut screen, &Action::Reconnecting { attempt: 1 });
    assert_eq!(texts(&screen), ["The controller stopped answering"]);
    assert!(matches!(
        screen.attention.concerns[0].opens.action(),
        Action::Refresh
    ));

    send(&mut screen, &Action::Connected);
    assert!(screen.attention.concerns.is_empty(), "the link recovered");
}

#[test]
fn the_cursor_stays_on_its_problem_and_until_moved_on_the_worst() {
    let mut screen = healthy();
    let warn = |id: &str, message: &str| alarm(id, "Warning", message, None);
    alarms(&mut screen, vec![warn("a", "first")]);
    alarms(
        &mut screen,
        vec![warn("a", "first"), alarm("b", "Error", "worse", None)],
    );
    assert_eq!(
        screen.attention.concerns[screen.attention.cursor].text,
        "worse"
    );

    draw(&screen, 120, 34);
    let down = crossterm::event::KeyEvent::from(crossterm::event::KeyCode::Down);
    screen.handle_key_event(down).expect("key");
    assert_eq!(
        screen.attention.concerns[screen.attention.cursor].text,
        "first"
    );
    alarms(
        &mut screen,
        vec![
            warn("a", "first"),
            alarm("b", "Error", "worse", None),
            alarm("c", "Critical", "worst", None),
        ],
    );
    assert_eq!(
        screen.attention.concerns[screen.attention.cursor].text,
        "first"
    );
}

#[test]
fn what_does_not_fit_is_counted_and_what_fits_is_not_cut() {
    let long = "gw-harbor WAN2 is down: no link on port 10 since the storm last night";
    let mut screen = healthy();
    let backlog = ["one", "two", "three"].map(|name| alarm(name, "Warning", name, None));
    let mut listed = vec![alarm("long", "Error", long, None)];
    listed.extend(backlog);
    alarms(&mut screen, listed);

    // Three rows for four problems: the longest gets one line, cut.
    let small = draw(&screen, 60, 22);
    assert!(small.contains("+1 more"), "{small}");
    assert!(small.contains("gw-harbor WAN2 is down") && small.contains('\u{2026}'));

    // With rows to spare it is broken over two instead.
    let wide = draw(&screen, 120, 34);
    let panel = wide
        .lines()
        .filter_map(|row| row.split("\u{2502}\u{2502}").nth(1));
    let text = panel.collect::<Vec<_>>().join(" ");
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(words.contains("since the storm"), "{wide}");
    assert!(!wide.contains(" more "), "{wide}");
}

#[test]
fn a_redacted_dashboard_names_nothing_real() {
    use crate::config::DemoConfig;
    use crate::sanitizer::Sanitizer;

    let sanitizer = Sanitizer::new(&DemoConfig {
        redact_names: vec!["hopper".into()],
        redact_macs: true,
        ..DemoConfig::default()
    });
    let mut screen = healthy();
    let attic = with("hopper-attic", AP, "AccessPoint", |ap| {
        ap.state = DeviceState::Offline;
        ap.uplink_device_mac = Some(MacAddress::new(SW));
    });
    let core = device("hopper-core", SW, "Switch");
    let redacted = sanitizer.sanitize_devices(&[attic, core]);
    let stand_in = redacted[1].name.clone().expect("a stand-in");
    send(&mut screen, &Action::DevicesUpdated(redacted));
    let listed = [
        alarm("a", "Error", "hopper-attic lost contact", Some(AP)),
        alarm("b", "Warning", "hopper-core port 12 is dark", Some(SW)),
    ];
    let listed = listed.iter().map(|alarm| sanitizer.sanitize_alarm(alarm));
    alarms(&mut screen, listed.collect());

    // Replaced addresses still tie an alarm and an uplink to a device.
    assert_eq!(screen.attention.concerns.len(), 2, "{:?}", texts(&screen));
    let detail = screen.attention.concerns[0].detail.as_deref();
    assert_eq!(detail, Some(format!("on {stand_in}").as_str()));
    for (width, height) in [(80, 22), (185, 50)] {
        let text = draw(&screen, width, height);
        assert!(!text.contains("hopper"), "{text}");
    }
}
