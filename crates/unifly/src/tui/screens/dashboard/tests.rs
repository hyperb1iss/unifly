use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use unifly_api::{Device, DeviceState, HealthSummary};

use super::DashboardScreen;
use super::focus::tests::{client, device};
use crate::tui::action::{Access, Action};
use crate::tui::component::Component;
use crate::tui::table::render_lines;

fn draw(screen: &DashboardScreen, width: u16, height: u16) -> String {
    render_lines(width, height, |frame, area| screen.render(frame, area)).join("\n")
}

fn connected() -> DashboardScreen {
    let mut screen = DashboardScreen::new();
    screen.update(&Action::Connected).expect("connected");
    screen
        .update(&Action::AccessUpdated(Access {
            integration: true,
            session: true,
            live_events: true,
        }))
        .expect("access");
    screen
}

fn health(subsystem: &str, fields: &serde_json::Value) -> HealthSummary {
    let mut summary = json!({
        "subsystem": subsystem, "status": "ok", "num_adopted": null, "num_sta": null,
        "tx_bytes_r": null, "rx_bytes_r": null, "latency": null, "wan_ip": null,
        "gateways": null, "extra": {}
    });
    if let (Some(summary), Some(fields)) = (summary.as_object_mut(), fields.as_object()) {
        summary.extend(fields.clone());
    }
    serde_json::from_value(summary).expect("health fixture")
}

/// An access point with one radio per `(GHz, channel)`.
fn access_point(name: &str, mac: &str, radios: &[(f32, u32)]) -> Arc<Device> {
    let mut ap = Arc::unwrap_or_clone(device(name, mac, "AccessPoint"));
    ap.radios = radios
        .iter()
        .map(|(frequency_ghz, channel)| unifly_api::model::Radio {
            frequency_ghz: *frequency_ghz,
            channel: Some(*channel),
            channel_width_mhz: None,
            wlan_standard: None,
            tx_retries_pct: None,
            channel_utilization_pct: None,
        })
        .collect();
    Arc::new(ap)
}

#[test]
fn panels_say_connecting_before_they_say_empty() {
    let mut screen = DashboardScreen::new();
    let text = draw(&screen, 120, 40);
    assert!(text.matches("Connecting").count() >= 5, "{text}");
    for claim in [
        "No gateway",
        "No networks",
        "No access points",
        "No clients",
    ] {
        assert!(!text.contains(claim), "{claim} before any data:\n{text}");
    }

    screen.update(&Action::Connected).expect("connected");
    let text = draw(&screen, 120, 40);
    for claim in [
        "No networks",
        "No access points",
        "No clients",
        "No events yet",
    ] {
        assert!(text.contains(claim), "missing {claim}:\n{text}");
    }

    screen
        .update(&Action::Disconnected("timed out".into()))
        .expect("disconnected");
    assert!(draw(&screen, 120, 40).contains("Not connected"));
}

#[test]
fn panels_name_the_access_they_are_missing() {
    let mut screen = connected();
    screen
        .update(&Action::AccessUpdated(Access {
            integration: false,
            session: false,
            live_events: false,
        }))
        .expect("access");

    let text = draw(&screen, 185, 50);
    assert!(text.contains("Networks need the Integration API"), "{text}");
    assert!(text.contains("Events need a controller session"), "{text}");
    assert!(
        text.contains("Site health needs a controller session"),
        "{text}"
    );
}

#[test]
fn missing_health_is_not_drawn_as_measured_zeros() {
    let mut screen = connected();
    screen
        .update(&Action::DevicesUpdated(Arc::new(vec![
            device("gw", "00:00:00:00:00:01", "Gateway"),
            device("sw-a", "00:00:00:00:00:02", "Switch"),
            device("ap-a", "00:00:00:00:00:03", "AccessPoint"),
            device("ap-b", "00:00:00:00:00:04", "AccessPoint"),
        ])))
        .expect("devices");

    let text = draw(&screen, 120, 40);
    // No health at all: no subsystem is given a state or a rate, and the
    // device list still counts what is online.
    assert!(text.contains("No health reported yet"), "{text}");
    assert!(text.contains("4 of 4 online"), "{text}");
    for claim in ["LAN", "VPN", "bps "] {
        let health = text.lines().filter(|row| row.contains(claim));
        let claimed = health.filter(|row| !row.contains("WAN Traffic")).count();
        assert_eq!(claimed, 0, "{claim:?} is claimed:\n{text}");
    }

    // Health that reports a rate for one link draws that link alone.
    screen
        .update(&Action::HealthUpdated(Arc::new(vec![
            health(
                "wan",
                &json!({"tx_bytes_r": 125_000, "rx_bytes_r": 250_000}),
            ),
            health("wlan", &json!({"num_adopted": 7})),
        ])))
        .expect("health");
    let text = draw(&screen, 120, 40);
    let row = |label: &str| {
        let label = format!("\u{2502} {label} ");
        let row = text.lines().find_map(|row| row.split_once(&label));
        row.map(|(_, rest)| rest.split('\u{2502}').next().unwrap_or(rest).trim())
            .unwrap_or_default()
            .to_owned()
    };
    assert!(row("Internet").ends_with("3.0 Mbps"), "{text}");
    assert_eq!(
        row("WiFi    "),
        "\u{25CF} 7 APs",
        "health counts win:\n{text}"
    );
    assert_eq!(row("LAN     "), "\u{25CF} unknown", "{text}");
}

#[test]
fn the_client_total_is_the_sum_of_its_parts() {
    use unifly_api::ClientType;

    let mut screen = connected();
    let kinds = [
        ClientType::Wireless,
        ClientType::Wireless,
        ClientType::Wired,
        ClientType::Vpn,
        ClientType::Teleport,
        ClientType::Unknown,
    ];
    let clients = kinds.into_iter().enumerate().map(|(index, kind)| {
        let mac = format!("00:00:00:00:10:{index:02}");
        let mut client = Arc::unwrap_or_clone(client(&format!("c{index}"), &mac, 0));
        client.client_type = kind;
        Arc::new(client)
    });
    for action in [
        Action::DevicesUpdated(Arc::new(vec![device("gw", "00:00:00:00:00:01", "Gateway")])),
        Action::ClientsUpdated(Arc::new(clients.collect())),
    ] {
        screen.update(&action).expect("update");
    }
    let text = draw(&screen, 185, 50);
    assert!(
        text.contains("6 total, 2 WiFi, 1 wired, 2 VPN, 1 other"),
        "{text}"
    );
}

#[test]
fn a_wan_rate_that_stopped_updating_is_not_sampled_or_shown_as_live() {
    let mut screen = connected();
    let first = Instant::now();
    let start = first + Duration::from_secs(10);
    let measure = |screen: &mut DashboardScreen, at| {
        screen.wan_rate.take_gateway(Some(((10_000, 40_000), at)));
    };
    measure(&mut screen, first);
    measure(&mut screen, start);

    // Within three refreshes the rate is live and sampled.
    assert!(
        screen
            .sample_bandwidth_if_due(start + Duration::from_secs(20))
            .is_some()
    );
    assert_eq!(screen.bandwidth_tx.len(), 1);

    // Past that it is neither sampled nor reported as the rate now.
    let late = start + Duration::from_secs(40);
    assert!(screen.sample_bandwidth_if_due(late).is_none());
    assert_eq!(screen.bandwidth_tx.len(), 1, "no flat line is invented");
    assert_eq!(screen.live_bandwidth(late), None);
    assert!(screen.bandwidth_missing_for(late).is_some());

    // When rates resume the chart starts over instead of bridging the gap.
    measure(&mut screen, late);
    assert!(
        screen
            .sample_bandwidth_if_due(late + Duration::from_secs(1))
            .is_some()
    );
    assert_eq!(screen.bandwidth_tx.len(), 1);
}

#[test]
fn a_gateway_that_stopped_measuring_goes_stale_while_its_record_keeps_coming() {
    let gateway = |rate: Option<u64>, secs_ago: i64| {
        let mut gateway = Arc::unwrap_or_clone(device("gw", "00:00:00:00:00:01", "Gateway"));
        gateway.stats.uplink_bandwidth = rate.map(|rate| unifly_api::model::Bandwidth {
            tx_bytes_per_sec: rate,
            rx_bytes_per_sec: rate,
        });
        gateway.stats.uplink_measured_at =
            Some(jiff::Timestamp::now() - jiff::SignedDuration::from_secs(secs_ago));
        Action::DevicesUpdated(Arc::new(vec![Arc::new(gateway)]))
    };
    let mut screen = connected();
    screen.update(&gateway(Some(125_000), 0)).expect("devices");
    assert_eq!(
        screen.live_bandwidth(Instant::now()),
        Some((125_000, 125_000))
    );

    // The record is new, the rate on it two minutes old.
    let mut screen = connected();
    screen
        .update(&gateway(Some(125_000), 120))
        .expect("devices");
    assert_eq!(screen.live_bandwidth(Instant::now()), None);
    let text = draw(&screen, 120, 40);
    assert!(text.contains("no rate for 2m"), "{text}");

    // An older reading never hides that a newer one came.
    screen.update(&gateway(Some(0), 0)).expect("devices");
    assert_eq!(screen.live_bandwidth(Instant::now()), Some((0, 0)));
}

#[test]
fn half_a_wan_rate_is_not_drawn_with_a_zero() {
    let mut screen = connected();
    screen
        .update(&Action::HealthUpdated(Arc::new(vec![health(
            "wan",
            &json!({"tx_bytes_r": 125_000}),
        )])))
        .expect("health");
    assert_eq!(screen.live_bandwidth(Instant::now()), None);
}

#[test]
fn a_lost_link_marks_the_wan_rate_stale_at_once() {
    let mut screen = connected();
    screen
        .update(&Action::HealthUpdated(Arc::new(vec![health(
            "wan",
            &json!({"tx_bytes_r": 125_000, "rx_bytes_r": 250_000}),
        )])))
        .expect("health");
    assert!(draw(&screen, 120, 40).contains("TX 1.0 Mbps"));

    screen
        .update(&Action::Disconnected("lost the connection".into()))
        .expect("disconnected");

    let text = draw(&screen, 120, 40);
    assert!(text.contains("not connected"), "{text}");
    assert!(!text.contains("no rate for"), "{text}");
    assert!(!text.contains("TX 1.0 Mbps"), "{text}");
}

#[test]
fn one_failed_refresh_keeps_the_wan_rate_and_the_chart() {
    let mut screen = connected();
    screen
        .update(&Action::HealthUpdated(Arc::new(vec![health(
            "wan",
            &json!({"tx_bytes_r": 125_000, "rx_bytes_r": 250_000}),
        )])))
        .expect("health");
    screen.update(&Action::Tick).expect("tick");
    let samples = screen.bandwidth_tx.len();
    assert!(samples > 0, "the chart has a sample");

    screen
        .update(&Action::Reconnecting { attempt: 1 })
        .expect("a refresh failed");
    screen.update(&Action::Tick).expect("tick");

    let text = draw(&screen, 120, 40);
    assert!(text.contains("TX 1.0 Mbps"), "{text}");
    assert!(!screen.chart_stalled, "the chart is not marked for a wipe");
    assert!(screen.bandwidth_tx.len() >= samples);

    screen.update(&Action::Connected).expect("recovered");
    screen.update(&Action::Tick).expect("tick");
    assert!(screen.bandwidth_tx.len() >= samples, "nothing was cleared");
}

#[test]
fn a_rate_that_stopped_arriving_reads_its_real_age() {
    let mut screen = connected();
    assert_eq!(
        screen.stale_rate_text(std::time::Duration::from_secs(47)),
        "no rate for 47s"
    );
    assert_eq!(
        screen.stale_rate_text(std::time::Duration::from_secs(150)),
        "no rate for 2m"
    );
    screen
        .update(&Action::Disconnected("gone".into()))
        .expect("disconnected");
    assert_eq!(
        screen.stale_rate_text(std::time::Duration::from_secs(1)),
        "not connected"
    );
}

#[test]
fn the_gateway_panel_shows_the_last_speed_test_from_site_health() {
    let mut screen = connected();
    screen
        .update(&Action::DevicesUpdated(Arc::new(vec![device(
            "gw-harbor",
            "00:00:00:00:00:01",
            "Gateway",
        )])))
        .expect("devices");
    assert!(!draw(&screen, 120, 40).contains(" Speed "));

    let ran = jiff::Timestamp::now().as_second() - 2 * 3600;
    screen
        .update(&Action::HealthUpdated(Arc::new(vec![
            health("wan", &json!({})),
            health(
                "www",
                &json!({"extra": {
                    "xput_down": 913.4, "xput_up": 41.2,
                    "speedtest_ping": 9, "speedtest_lastrun": ran
                }}),
            ),
        ])))
        .expect("health");

    let wide = draw(&screen, 160, 40);
    assert!(
        wide.contains("Speed   \u{2193} 913 Mbps  \u{2191} 41 Mbps  9 ms  2h ago"),
        "{wide}"
    );
    // A narrow panel keeps both rates.
    let narrow = draw(&screen, 66, 30);
    assert!(narrow.contains("\u{2193}913M \u{2191}41M"), "{narrow}");
}

#[test]
fn health_without_a_wan_rate_reports_none_instead_of_zero() {
    let mut screen = connected();
    screen
        .update(&Action::DevicesUpdated(Arc::new(vec![device(
            "ap-a",
            "00:00:00:00:00:03",
            "AccessPoint",
        )])))
        .expect("devices");
    screen
        .update(&Action::HealthUpdated(Arc::new(vec![health(
            "wan",
            &json!({}),
        )])))
        .expect("health");

    assert_eq!(screen.wan_rate.latest(), None);
    let text = draw(&screen, 120, 40);
    assert!(
        text.contains("This controller reports no WAN rate"),
        "{text}"
    );
    assert!(text.contains("TX ─  RX ─"), "{text}");
}

#[test]
fn the_ap_table_writes_every_channel_whole_and_one_way() {
    let mut screen = connected();
    screen
        .update(&Action::DevicesUpdated(Arc::new(vec![
            access_point(
                "ap-lounge",
                "00:00:00:00:00:03",
                &[(2.4, 11), (5.0, 132), (6.0, 197)],
            ),
            access_point(
                "ap-beacon",
                "00:00:00:00:00:04",
                &[(2.4, 1), (5.0, 36), (6.0, 37)],
            ),
        ])))
        .expect("devices");

    // Wide enough for band labels on every row.
    let wide = draw(&screen, 200, 40);
    assert!(wide.contains("2G:11 5G:132 6G:197"), "{wide}");
    assert!(wide.contains("2G:1 5G:36 6G:37"), "{wide}");

    // Narrower, every row drops to bare channels together.
    let medium = draw(&screen, 80, 40);
    assert!(medium.contains("11/132/197"), "{medium}");
    assert!(medium.contains("1/36/37"), "{medium}");
    assert!(!medium.contains("2G:"), "one form per column: {medium}");

    // Too narrow for the widest row, the column goes rather than clipping.
    let narrow = draw(&screen, 60, 40);
    assert!(!narrow.contains("Chan"), "{narrow}");
    assert!(!narrow.contains("11/1"), "{narrow}");
}

#[test]
fn top_clients_keep_a_gap_before_their_bars_and_rank_only_measured_ones() {
    let mut screen = connected();
    screen
        .update(&Action::ClientsUpdated(Arc::new(vec![
            client("dailies-review", "00:00:00:00:10:01", 9_000_000_000),
            client("nas", "00:00:00:00:10:02", 5_000_000_000),
            client("idle-printer", "00:00:00:00:10:03", 0),
        ])))
        .expect("clients");

    let text = draw(&screen, 120, 40);
    assert!(text.contains("dailies-review ▄"), "{text}");
    assert!(!text.contains("idle-printer"), "{text}");

    screen
        .update(&Action::ClientsUpdated(Arc::new(vec![client(
            "idle-printer",
            "00:00:00:00:10:03",
            0,
        )])))
        .expect("clients");
    assert!(draw(&screen, 120, 40).contains("No client traffic reported"));
}

#[test]
fn top_clients_rank_as_many_as_the_panel_has_rows_for() {
    let mut screen = connected();
    let clients = (0..30).map(|index| {
        let mac = format!("00:00:00:00:20:{index:02}");
        client(&format!("host-{index:02}"), &mac, 9_000_000 - index * 1_000)
    });
    screen
        .update(&Action::ClientsUpdated(Arc::new(clients.collect())))
        .expect("clients");

    let text = draw(&screen, 185, 50);
    let ranked = text.matches("host-").count();
    assert!(ranked > 12, "only {ranked} ranked:\n{text}");
}

#[test]
fn a_short_terminal_still_shows_the_isp_and_every_subsystem() {
    let mut screen = connected();
    screen
        .update(&Action::DevicesUpdated(Arc::new(vec![
            device("gw", "00:00:00:00:00:01", "Gateway"),
            device("ap-a", "00:00:00:00:00:03", "AccessPoint"),
        ])))
        .expect("devices");
    screen
        .update(&Action::HealthUpdated(Arc::new(vec![
            health(
                "wan",
                &json!({
                    "tx_bytes_r": 125_000, "rx_bytes_r": 250_000, "wan_ip": "203.0.113.42",
                    "extra": {"isp_name": "Tidewater Fiber", "nameservers": ["192.0.2.53"]}
                }),
            ),
            health("www", &json!({"latency": 11.0})),
            health("wlan", &json!({"tx_bytes_r": 1_250_000, "rx_bytes_r": 0})),
            health(
                "lan",
                &json!({"tx_bytes_r": 250_000, "rx_bytes_r": 0, "status": "warn"}),
            ),
        ])))
        .expect("health");
    for minute in 0..3 {
        screen
            .update(&Action::EventReceived(
                crate::tui::screens::events::feed::tests::event(minute),
            ))
            .expect("event");
    }

    // 80x24 leaves the screen 80x22 between the tab and status bars.
    let text = draw(&screen, 80, 22);
    for expected in [
        "ISP     Tidewater Fiber",
        "Internet \u{25CF} 11 ms latency",
        "WiFi     \u{25CF} 1 AP",
        "10.0 Mbps",
        // Trouble the report gives no reason for is still trouble.
        "LAN      \u{25CF} warning",
        "VPN      \u{25CF} unknown",
        "client-02 connected",
    ] {
        assert!(text.contains(expected), "missing {expected:?}:\n{text}");
    }
}

#[test]
fn the_age_label_keeps_counting_on_a_dashboard_with_no_traffic_chart() {
    let mut screen = connected();
    screen.focused = true;
    screen
        .update(&Action::DevicesUpdated(Arc::new(vec![device(
            "ap-a",
            "00:00:00:00:00:03",
            "AccessPoint",
        )])))
        .expect("devices");
    draw(&screen, 120, 40);
    assert!(
        screen.update(&Action::Tick).expect("tick").is_none(),
        "nothing changed since the frame"
    );

    screen.last_data_update = Instant::now().checked_sub(Duration::from_secs(30));

    let redraw = screen.update(&Action::Tick).expect("tick");
    assert!(matches!(redraw, Some(Action::Invalidate)), "{redraw:?}");
    assert!(draw(&screen, 120, 40).contains("30s ago"));
}

#[test]
fn a_key_storm_on_a_tiny_terminal_draws_without_panicking() {
    use crossterm::event::{KeyCode, KeyEvent};

    let mut screen = connected();
    screen.focused = true;
    for code in [
        KeyCode::Down,
        KeyCode::Right,
        KeyCode::Char('j'),
        KeyCode::Char('l'),
        KeyCode::Char('G'),
        KeyCode::Char('k'),
        KeyCode::Char('h'),
        KeyCode::Char('g'),
        KeyCode::Enter,
        KeyCode::Char('S'),
    ] {
        screen.handle_key_event(KeyEvent::from(code)).expect("key");
        for (width, height) in [(40, 10), (42, 12), (20, 6), (1, 1)] {
            draw(&screen, width, height);
        }
    }
}

/// A network on `vlan` with a /24 subnet, with or without IPv6.
fn network(name: &str, vlan: u16, ipv6: bool) -> Arc<unifly_api::Network> {
    let mut network = Arc::unwrap_or_clone(crate::tui::screens::devices::fixtures::network(
        name, name, vlan,
    ));
    network.subnet = Some(format!("10.40.{vlan}.0/24"));
    network.ipv6_enabled = ipv6;
    network.ipv6_prefix = ipv6.then(|| format!("2001:db8:4e48:{vlan}::/64"));
    Arc::new(network)
}

fn with_networks() -> DashboardScreen {
    let mut screen = connected();
    screen
        .update(&Action::NetworksUpdated(Arc::new(vec![
            network("Cameras", 50, false),
            network("Mgmt", 1, true),
            network("Studio", 10, false),
        ])))
        .expect("networks");
    let mut on_studio = Arc::unwrap_or_clone(client("render-03", "00:00:00:00:10:02", 9_000));
    on_studio.vlan = Some(10);
    screen
        .update(&Action::ClientsUpdated(Arc::new(vec![Arc::new(on_studio)])))
        .expect("clients");
    screen
}

/// The ranking and the counts are kept between draws, so each has to
/// follow whichever list changes, in whatever order they come.
#[test]
fn top_clients_and_network_counts_follow_the_lists_they_are_from() {
    let on = |name: &str, traffic: u64, address: &str| {
        let mut client = Arc::unwrap_or_clone(client(name, "00:00:00:00:10:02", traffic));
        client.ip = Some(address.parse().expect("an address"));
        Arc::new(client)
    };
    let clients = |list: Vec<_>| Action::ClientsUpdated(Arc::new(list));
    let ranking = |screen: &DashboardScreen| {
        let names = screen.busiest.iter().map(|client| client.name.clone());
        names.map(Option::unwrap_or_default).collect::<Vec<_>>()
    };
    let on_studio = |screen: &DashboardScreen| {
        let panel = networks_panel(screen, 80, 60);
        let row = panel.iter().find(|row| row.contains("Studio"));
        let count = row.and_then(|row| row.split_whitespace().nth(3));
        count.expect("a count").to_owned()
    };

    let mut screen = connected();
    // Only the subnet tells where these are.
    screen.apply_action(&clients(vec![
        on("nas", 10, "10.40.10.5"),
        on("render", 900, "10.40.10.6"),
        on("idle", 0, "10.40.10.7"),
    ]));
    assert_eq!(ranking(&screen), ["render", "nas"]);
    let networks = vec![network("Studio", 10, false)];
    screen.apply_action(&Action::NetworksUpdated(Arc::new(networks)));
    assert_eq!(on_studio(&screen), "3");

    screen.apply_action(&clients(vec![on("nas", 2_000, "10.40.10.5")]));
    assert_eq!(ranking(&screen), ["nas"]);
    assert_eq!(on_studio(&screen), "1");

    // Clients of whom none is on a listed network leave it unknown.
    screen.apply_action(&clients(vec![on("guest", 5, "192.0.2.9")]));
    assert_eq!(on_studio(&screen), "\u{2500}");
}

/// The rows of the Networks panel, without its frame.
fn networks_panel(screen: &DashboardScreen, width: u16, height: u16) -> Vec<String> {
    let rows = render_lines(width, height, |frame, area| screen.render(frame, area));
    let top = rows
        .iter()
        .position(|row| row.contains("Networks"))
        .expect("the panel is drawn");
    rows[top + 1..]
        .iter()
        .map_while(|row| {
            let row = row.strip_prefix('\u{2502}')?;
            Some(row.split('\u{2502}').next().unwrap_or(row).to_owned())
        })
        .collect()
}

#[test]
fn a_network_is_one_headed_line_and_its_ipv6_is_only_a_mark() {
    let screen = with_networks();
    let panel = networks_panel(&screen, 80, 60);

    // A bar in the spare columns shows each network's share of clients.
    assert_eq!(panel[0].trim_end(), " Name  VLAN Subnet  Clients        v6");
    assert_eq!(panel[1].trim_end(), " Mgmt     1 10.40.1.0/24  0        on");
    assert_eq!(
        panel[2].trim_end(),
        " Studio  10 10.40.10.0/24 1 \u{2584}\u{2584}\u{2584}\u{2584}\u{2584}\u{2584}"
    );
    assert_eq!(panel[3].trim_end(), " Cameras 50 10.40.50.0/24 0");
    let text = panel.join("\n");
    for gone in ["2001:db8", "\u{2026}", "\u{2B21}", "1c"] {
        assert!(!text.contains(gone), "{gone:?} is drawn:\n{text}");
    }
}

#[test]
fn a_narrow_networks_panel_drops_columns_whole() {
    let screen = with_networks();
    let headers: Vec<String> = [60, 54, 48, 42]
        .into_iter()
        .map(|width| networks_panel(&screen, width, 60)[0].trim_end().to_owned())
        .collect();
    assert_eq!(
        headers,
        [
            " Name  VLAN Subnet  Clients",
            " Name  VLAN Subnet",
            " Name    Subnet",
            " Name"
        ]
    );
    // Whatever is dropped, what is left is drawn whole.
    for width in [42, 54, 66, 80, 109] {
        let panel = networks_panel(&screen, width, 60);
        let text = panel.join("\n");
        assert!(text.contains("Cameras"), "{width}:\n{text}");
        assert!(!text.contains('\u{2026}'), "{width}:\n{text}");
        if panel[0].contains("Subnet") {
            assert!(text.contains("10.40.50.0/24"), "{width}:\n{text}");
        }
    }
}

#[test]
fn a_network_counts_clients_by_whatever_ties_them_to_it() {
    let mut screen = with_networks();
    let mut by_name = Arc::unwrap_or_clone(client("cam-dock", "00:00:00:00:10:03", 9_000));
    by_name.network_name = Some("Cameras".into());
    let mut by_id = Arc::unwrap_or_clone(client("cam-lobby", "00:00:00:00:10:04", 9_000));
    by_id.network_id = screen
        .networks
        .iter()
        .find(|network| network.name == "Cameras")
        .map(|network| network.id.clone());
    // The ID settles it when the VLAN points somewhere else.
    by_id.vlan = Some(10);
    screen
        .update(&Action::ClientsUpdated(Arc::new(vec![
            Arc::new(by_name),
            Arc::new(by_id),
        ])))
        .expect("clients");
    let panel = networks_panel(&screen, 80, 60);
    assert!(panel[2].contains("10.40.10.0/24 0"), "{panel:?}");
    assert!(panel[3].contains("10.40.50.0/24 2 "), "{panel:?}");

    // Clients that say nothing of their network, or give an ID the list
    // does not use, have not said that the networks are empty.
    let unplaced = client("nas", "00:00:00:00:10:05", 9_000);
    let mut elsewhere = Arc::unwrap_or_clone(client("tv", "00:00:00:00:10:06", 9_000));
    elsewhere.network_id = Some("5f0c".into());
    screen
        .update(&Action::ClientsUpdated(Arc::new(vec![
            unplaced,
            Arc::new(elsewhere),
        ])))
        .expect("clients");
    let panel = networks_panel(&screen, 80, 60);
    assert!(panel[3].trim_end().ends_with(" \u{2500}"), "{panel:?}");
}

#[test]
fn an_access_point_out_of_service_says_so_instead_of_showing_figures() {
    let mut screen = connected();
    let ap = |name: &str, mac: &str, state: DeviceState, clients: Option<u32>| {
        let mut ap = Arc::unwrap_or_clone(access_point(name, mac, &[(5.0, 36)]));
        ap.state = state;
        ap.client_count = clients;
        Arc::new(ap)
    };
    screen
        .update(&Action::DevicesUpdated(Arc::new(vec![
            ap(
                "ap-dock",
                "00:00:00:00:00:03",
                DeviceState::Offline,
                Some(0),
            ),
            ap(
                "ap-loft",
                "00:00:00:00:00:04",
                DeviceState::Updating,
                Some(9),
            ),
            ap("ap-new", "00:00:00:00:00:05", DeviceState::Online, None),
            ap("ap-roof", "00:00:00:00:00:06", DeviceState::Online, Some(6)),
        ])))
        .expect("devices");

    let rows = render_lines(80, 60, |frame, area| screen.render(frame, area));
    let top = rows
        .iter()
        .position(|row| row.contains("WiFi / APs"))
        .expect("the panel is drawn");
    let listed: Vec<String> = rows[top + 2..top + 6]
        .iter()
        .map(|row| {
            let cells = row.split('\u{2502}').nth(1).unwrap_or_default();
            cells.split_whitespace().collect::<Vec<_>>().join(" ")
        })
        .collect();
    assert_eq!(
        listed,
        [
            "\u{25CF} ap-roof 6 \u{2500} 5G:36",
            // A count nobody reported is not zero clients.
            "\u{25CF} ap-new \u{2500} \u{2500} 5G:36",
            "\u{25D0} ap-loft updating",
            "\u{25CB} ap-dock offline",
        ]
    );

    // Where the list is cut, the count says what kind of rows it hides.
    let small = draw(&screen, 80, 22);
    assert!(small.contains("+2 more, 2 not online"), "{small}");
}

#[test]
fn events_from_an_earlier_day_say_which() {
    let mut screen = connected();
    let now = jiff::Timestamp::now();
    for (index, hours, message) in [
        (1, 72, "old news"),
        (2, 71, "older still"),
        (3, 0, "just happened"),
    ] {
        let event = crate::tui::screens::events::feed::tests::event(index);
        let mut event = Arc::unwrap_or_clone(event);
        event.timestamp = now - jiff::SignedDuration::from_hours(hours);
        event.message = message.into();
        screen
            .update(&Action::EventReceived(Arc::new(event)))
            .expect("event");
    }
    let rows = render_lines(120, 40, |frame, area| screen.render(frame, area));
    let row = |text: &str| rows.iter().position(|row| row.contains(text)).expect(text);
    let day = jiff::tz::TimeZone::system()
        .to_datetime(now - jiff::SignedDuration::from_hours(71))
        .strftime("%A, %B %-d")
        .to_string();
    assert_eq!(row(&day), row("just happened") + 1, "{}", rows.join("\n"));
    assert_eq!(row("older still"), row(&day) + 1);
}
