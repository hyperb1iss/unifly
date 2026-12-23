use crossterm::event::KeyModifiers;
use jiff::{SignedDuration, Timestamp, tz};
use ratatui::text::Line;
use unifly_api::{Controller, DemoFleetOptions};

use super::*;
use crate::cli::diagnosis::{Conclusion, Current, Gap, Link, Observation};
use crate::tui::screen::ScreenId;

const MAC: &str = "26:9c:cf:9d:58:55";

fn report(timeline: Vec<Observation>) -> Diagnosis {
    let observed_at = Timestamp::from_second(1_800_000_000).expect("fixture timestamp");
    Diagnosis {
        site: "studio".into(),
        mac: MacAddress::new(MAC),
        since: observed_at - SignedDuration::from_hours(168),
        observed_at,
        current: Some(Current {
            name: Some("laptop".into()),
            addresses: vec![],
            connected_at: None,
            link: Link {
                uplink: Some("ap-east".into()),
                wireless: Some(unifly_api::model::WirelessInfo {
                    ssid: Some("Studio".into()),
                    bssid: None,
                    channel: None,
                    frequency_ghz: None,
                    signal_dbm: Some(-48),
                    noise_dbm: None,
                    satisfaction: None,
                    tx_rate_kbps: None,
                    rx_rate_kbps: None,
                }),
                ..Link::default()
            },
            last_observed_link: None,
        }),
        timeline,
        unavailable_sources: vec![],
        gaps: vec![],
        conclusion: Conclusion::Unexplained,
    }
}

/// A record `hours` before the report.
fn record(source: &'static str, hours: i64, key: &str, message: &str) -> Observation {
    let observed_at = Timestamp::from_second(1_800_000_000).expect("fixture timestamp");
    Observation {
        timestamp: observed_at - SignedDuration::from_hours(hours),
        source,
        event_type: key.into(),
        client_mac: Some(MacAddress::new(MAC)),
        device_mac: None,
        message: message.into(),
        from_ap: None,
        to_ap: None,
        ssid: None,
        signal_dbm: None,
    }
}

/// The report as the panel takes it in.
fn merged(mut report: Diagnosis) -> Diagnosis {
    view::merge_logs(&mut report);
    report
}

/// The report as text, in a zone where its last moment is 00:00 on Friday
/// 15 January 2027.
fn text(report: &Diagnosis, part: impl Fn(&View<'_>) -> Vec<Line<'static>>) -> Vec<String> {
    let view = View::new(report, tz::TimeZone::fixed(tz::offset(-8)));
    part(&view).iter().map(ToString::to_string).collect()
}

#[test]
fn the_history_is_local_newest_first_and_split_by_day() {
    let report = report(vec![
        record(
            "events",
            26,
            "EVT_WU_Connected",
            "laptop connected to ap-west",
        ),
        record(
            "events",
            2,
            "EVT_WU_Roam",
            "laptop roamed from ap-west to ap-east",
        ),
        record(
            "events",
            0,
            "EVT_WU_Kicked",
            "laptop was disconnected by an admin",
        ),
    ]);
    let lines = text(&report, |view| view.timeline(70));
    assert!(lines[0].starts_with("── Today ──"), "{lines:#?}");
    assert_eq!(
        lines[1].trim_end(),
        " 00:00:00  ⊘ Kicked     was disconnected by an admin"
    );
    assert!(lines[3].starts_with("── Yesterday ──"), "{lines:#?}");
    assert_eq!(
        lines[4].trim_end(),
        " 22:00:00  → Roamed     from ap-west to ap-east"
    );
    assert!(lines[6].starts_with("── Wednesday 01-13 ──"), "{lines:#?}");
    assert_eq!(lines[7].trim_end(), " 22:00:00  ● Connected  to ap-west");
}

#[test]
fn a_disconnect_in_both_logs_counts_and_shows_once() {
    let mut roam = record("roams", 3, "CLIENT_DISCONNECTED_WIRELESS", "from ap-east");
    roam.from_ap = Some("ap-east".into());
    roam.signal_dbm = Some(-71);
    let logged = "laptop disconnected from ap-east";
    let report = merged(report(vec![
        record("events", 3, "EVT_WU_Disconnected", logged),
        roam,
    ]));
    let verdict = text(&report, |view| view.verdict(80));
    assert_eq!(
        verdict[0].trim(),
        "● Disconnected once in the last 7 days, cause unknown"
    );
    let history = text(&report, |view| view.timeline(80)).join("\n");
    assert_eq!(history.matches("Disconnected").count(), 1, "{history}");
    assert!(history.contains("-71 dBm"), "{history}");

    // The record holds the signal at the disconnect, so it is not missing.
    let unknowns = text(&report, |view| view.unknowns(80));
    assert_eq!(unknowns, Vec::<String>::new());
}

/// Two drops within the seconds the logs may differ by are still two, and
/// one roam record cannot answer for both.
#[test]
fn each_record_of_one_log_pairs_with_one_of_the_other() {
    let at = |source, offset: i64, key: &str| {
        let mut item = record(source, 3, key, "");
        item.timestamp += SignedDuration::from_secs(offset);
        item
    };
    let logged = |offset| at("events", offset, "EVT_WU_Disconnected");
    let roam = |offset| at("roams", offset, "CLIENT_DISCONNECTED_WIRELESS");
    for (timeline, times) in [
        (vec![logged(0), roam(0), logged(1)], "twice"),
        (vec![logged(0), roam(1), logged(2), roam(3)], "twice"),
        (vec![roam(0), logged(0), logged(1), logged(2)], "3 times"),
        (vec![logged(0), roam(3)], "twice"),
        (
            vec![logged(0), at("roams", 0, "CLIENT_ROAMED"), roam(1)],
            "once",
        ),
    ] {
        let report = merged(report(timeline));
        let verdict = text(&report, |view| view.verdict(100)).join("\n");
        assert!(
            verdict.contains(&format!("Disconnected {times} in")),
            "{times}: {verdict}"
        );
    }
}

#[test]
fn a_disconnect_without_a_reading_does_not_borrow_the_current_signal() {
    let report = report(vec![record(
        "events",
        3,
        "EVT_WU_Disconnected",
        "laptop disconnected from ap-east",
    )]);
    let unknowns = text(&report, |view| view.unknowns(80)).join("\n");
    assert!(unknowns.contains("is from now"), "{unknowns}");
}

#[test]
fn a_broken_trail_never_contradicts_a_later_entry_in_the_other_log() {
    let mut roam = record("roams", 5, "CLIENT_ROAMED", "");
    roam.to_ap = Some("ap-west".into());
    let message = "laptop roamed from ap-west to ap-north";
    let mut report = report(vec![roam, record("events", 2, "EVT_WU_Roam", message)]);
    report.gaps.push(Gap::BrokenTrail {
        last: "ap-west".into(),
        now: "ap-east".into(),
    });

    let history = text(&report, |view| view.timeline(100)).join("\n");
    assert!(history.contains("ap-north"), "{history}");
    let unknowns = text(&report, |view| view.unknowns(100)).join("\n");
    assert!(unknowns.contains("How it reached ap-east"), "{unknowns}");
    assert!(!unknowns.contains("ap-west"), "{unknowns}");
}

#[test]
fn a_log_that_could_not_be_read_is_never_a_clean_record() {
    let mut report = report(vec![record("roams", 5, "CLIENT_ROAMED", "")]);
    report.gaps.push(Gap::Unread {
        source: "events",
        reason: "access denied",
    });
    let verdict = text(&report, |view| view.verdict(100)).join("\n");
    assert!(verdict.contains("the part of the last 7 days"), "{verdict}");
    let unknowns = text(&report, |view| view.unknowns(100)).join("\n");
    assert!(
        unknowns.contains("event log could not be read: access denied"),
        "{unknowns}"
    );

    report.timeline.clear();
    let verdict = text(&report, |view| view.verdict(100)).join("\n");
    assert!(verdict.contains("No history to go on"), "{verdict}");
}

/// Records the controller left out, or that carry no time, may hold more
/// disconnects: a count is a minimum and an absence is not a clean record.
#[test]
fn records_that_are_missing_qualify_every_claim() {
    for gap in [
        || Gap::CappedRoams,
        || Gap::UndatedRoams,
        || Gap::Unread {
            source: "events",
            reason: "access denied",
        },
    ] {
        let drawn = |timeline: Vec<Observation>| {
            let mut report = report(timeline);
            report.gaps.push(gap());
            text(&report, |view| {
                [view.verdict(100), view.facts(100), view.timeline(100)].concat()
            })
            .join("\n")
        };
        let roamed = drawn(vec![record("roams", 5, "CLIENT_ROAMED", "")]);
        assert!(
            roamed.contains("No disconnects in the part of the last 7 days"),
            "{roamed}"
        );
        assert!(roamed.contains("none in what could be read"), "{roamed}");
        assert!(roamed.contains("at least 1"), "{roamed}");

        let dropped = drawn(vec![record("events", 5, "EVT_WU_Disconnected", "")]);
        assert!(dropped.contains("Disconnected at least once"), "{dropped}");
        let removed = drawn(vec![record("events", 5, "EVT_WU_Kicked", "")]);
        assert!(removed.contains("administrator at least once"), "{removed}");

        let empty = drawn(vec![]);
        assert!(empty.contains("No history to go on"), "{empty}");
        assert!(!empty.contains("Nothing recorded"), "{empty}");
    }
}

#[test]
fn an_uplink_failure_is_shown_beside_the_other_clients_it_took_down() {
    let mut failure = record(
        "events",
        3,
        "DEVICE_UPLINK_FAILED",
        "ap-east lost its uplink",
    );
    failure.client_mac = None;
    let mut peer = record("events", 3, "EVT_WU_Disconnected", "phone disconnected");
    peer.client_mac = Some(MacAddress::new("02:00:00:00:00:09"));
    let own = record("events", 3, "EVT_WU_Disconnected", "laptop disconnected");
    let mut report = report(vec![failure, peer, own]);
    report.conclusion = Conclusion::AfterUplinkFailure;

    let verdict = text(&report, |view| view.verdict(100)).join("\n");
    assert!(verdict.contains("Disconnected once"), "{verdict}");
    assert!(verdict.contains("within 30 seconds"), "{verdict}");
    let history = text(&report, |view| view.timeline(90)).join("\n");
    assert!(history.contains("▲ Device uplink failed"), "{history}");
    assert!(history.contains("phone disconnected"), "{history}");
    let unknowns = text(&report, |view| view.unknowns(100)).join("\n");
    assert!(
        unknowns.contains("Whether the uplink failure"),
        "{unknowns}"
    );
}

async fn demo() -> Controller {
    let controller = Controller::demo(DemoFleetOptions::with_seed(42));
    controller
        .connect_inventory()
        .await
        .expect("synthetic inventory");
    controller
}

/// An app with the diagnosis of the demo's `mbp-edit-07` read and open.
async fn open(controller: &Controller) -> App {
    let mut app = App::new(Some(controller.clone()), None, false, false);
    app.active_screen = ScreenId::Clients;
    app.process_action(&Action::DiagnoseClient(MacAddress::new(MAC)))
        .expect("open");
    let panel = app.diagnosis.as_mut().expect("panel");
    (&mut panel.request).await.expect("request");
    app
}

fn draw(app: &mut App, width: u16, height: u16) -> String {
    app.frame(width, height).join("\n")
}

#[tokio::test]
async fn redaction_reaches_every_part_of_the_view() {
    use crate::config::DemoConfig;
    use crate::sanitizer::Sanitizer;

    let controller = demo().await;
    let sanitizer = Sanitizer::new(&DemoConfig {
        redact_macs: true,
        redact_ssids: true,
        redact_names: vec!["mbp-edit-07".into(), "ap-render".into()],
        ..DemoConfig::default()
    });
    let mac = MacAddress::new(MAC);
    let shown = sanitizer.sanitize_mac(&mac);
    assert_eq!(sanitizer.client_mac(&shown), Some(mac.clone()));
    let report = collect(&controller, mac, HOURS, Some(&sanitizer)).await;
    let drawn = |view: &View<'_>| {
        [
            view.verdict(120),
            view.facts(120),
            view.unknowns(120),
            view.timeline(120),
        ]
        .concat()
    };
    let text = [text(&report, drawn), report.lines()].concat().join("\n");
    assert!(text.contains(shown.as_str()));
    assert!(text.contains("Roamed"));
    for needle in [MAC, "mbp-edit-07", "ap-render", "NeonHarbor"] {
        assert!(!text.contains(needle), "exposed {needle} in {text}");
    }
    controller.disconnect().await;
}

#[tokio::test]
async fn the_view_reads_in_words_and_keeps_the_app_around_it() {
    let controller = demo().await;
    let mut app = open(&controller).await;
    for (width, height) in [(185, 52), (118, 36), (80, 24)] {
        let text = draw(&mut app, width, height);
        for needle in [
            "Diagnosis · mbp-edit-07",
            "Disconnected twice in the last 7 days",
            "ap-atrium via sw-core",
            "Esc back",
            "y copy",
            "^k jump",
            "connected",
        ] {
            assert!(text.contains(needle), "no {needle} at {width}: {text}");
        }
        // How far down it stands depends on the hour: each day has a heading.
        if height > 24 {
            assert!(
                text.contains("from ap-gallery to ap-loft"),
                "at {width}: {text}"
            );
        }
        for raw in ["EVT_", "CLIENT_", "UTC", "b block", "/ search"] {
            assert!(!text.contains(raw), "{raw} at {width}: {text}");
        }
    }
    controller.disconnect().await;
}

#[tokio::test]
async fn copying_takes_the_client_in_view_and_the_palette_opens_over_it() {
    let controller = demo().await;
    let mut app = open(&controller).await;
    let press = |app: &mut App, key: KeyEvent| {
        if let Some(action) = app.handle_key_event(key).expect("key") {
            app.process_action(&action).expect("action");
        }
    };

    press(&mut app, KeyCode::Char('y').into());
    assert_eq!(app.clipboard.take().as_deref(), Some(MAC));

    press(
        &mut app,
        KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL),
    );
    assert!(draw(&mut app, 120, 30).contains("Jump to"));
    press(&mut app, KeyCode::Esc.into());
    assert!(app.overlay.is_none());
    assert!(app.diagnosis.is_some(), "Esc closes one thing at a time");
    controller.disconnect().await;
}

#[tokio::test]
async fn a_wide_screen_keeps_the_facts_in_view_while_the_history_scrolls() {
    let controller = demo().await;
    let mut app = open(&controller).await;
    // Short enough that the history overflows at any hour. The events fall
    // under fewer day headings late in the evening.
    let oldest = "from ap-atrium";
    let text = draw(&mut app, 160, 17);
    assert!(text.contains("Access point"), "{text}");
    assert!(!text.contains(oldest), "{text}");

    app.handle_key_event(KeyCode::End.into()).expect("end");
    let text = draw(&mut app, 160, 17);
    assert!(text.contains("Access point"), "{text}");
    assert!(text.contains(oldest), "{text}");
    controller.disconnect().await;
}

#[tokio::test]
async fn keys_close_or_leave_the_view_and_never_reach_the_list_behind_it() {
    let controller = demo().await;
    let mut app = open(&controller).await;
    draw(&mut app, 120, 30);

    for key in ['b', 'x', 'F', '/'] {
        let action = app
            .handle_key_event(KeyCode::Char(key).into())
            .expect("key");
        assert!(action.is_none(), "{key} gave {action:?}");
        assert!(app.diagnosis.is_some());
    }
    app.handle_key_event(KeyCode::Esc.into()).expect("escape");
    assert!(app.diagnosis.is_none());
    assert_eq!(app.active_screen, ScreenId::Clients);

    let mut app = open(&controller).await;
    let switch = app
        .handle_key_event(KeyCode::Tab.into())
        .expect("tab")
        .expect("a switch");
    app.process_action(&switch).expect("switch");
    assert!(app.diagnosis.is_none());
    assert_eq!(app.active_screen, ScreenId::Networks);
    controller.disconnect().await;
}
