use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};
use unifly_api::model::Voucher;
use unifly_api::{CreateVouchersRequest, EntityId};

use super::super::NetworksScreen;
use crate::tui::action::{Access, Action, NetworksSubTab, NotificationLevel, ServiceWrite};
use crate::tui::component::Component;
use crate::tui::table::render_lines;

fn voucher(id: &str, code: &str, fields: &Value) -> Arc<Voucher> {
    let mut voucher = json!({
        "id": id, "code": code, "name": "Press day", "created_at": "2026-05-01T09:00:00Z",
        "activated_at": null, "expires_at": null, "expired": false,
        "time_limit_minutes": 1440, "data_usage_limit_mb": null, "authorized_guest_limit": 1,
        "authorized_guest_count": 0, "rx_rate_limit_kbps": null, "tx_rate_limit_kbps": null,
    });
    if let (Some(voucher), Some(fields)) = (voucher.as_object_mut(), fields.as_object()) {
        voucher.extend(fields.clone());
    }
    Arc::new(serde_json::from_value(voucher).expect("voucher fixture"))
}

/// A voucher whose guests came in an hour ago.
fn used(id: &str, code: &str, fields: &Value) -> Arc<Voucher> {
    let now = Timestamp::now();
    let mut all = json!({
        "activated_at": (now - SignedDuration::from_hours(1)).to_string(),
        "expires_at": (now + SignedDuration::from_mins(150)).to_string(),
        "authorized_guest_count": 1,
    });
    if let (Some(all), Some(fields)) = (all.as_object_mut(), fields.as_object()) {
        all.extend(fields.clone());
    }
    voucher(id, code, &all)
}

fn press(screen: &mut NetworksScreen, code: KeyCode) -> Option<Action> {
    screen.handle_key_input(KeyEvent::new(code, KeyModifiers::NONE))
}

fn fill(screen: &mut NetworksScreen, fields: &[&str]) {
    press(screen, KeyCode::Char('c'));
    for text in fields {
        press(screen, KeyCode::End);
        for _ in 0..8 {
            press(screen, KeyCode::Backspace);
        }
        for ch in text.chars() {
            press(screen, KeyCode::Char(ch));
        }
        press(screen, KeyCode::Tab);
    }
}

fn voucher_screen(vouchers: Vec<Arc<Voucher>>, integration: bool) -> NetworksScreen {
    let mut screen = NetworksScreen::new();
    screen.apply_action(&Action::AccessUpdated(Access {
        integration,
        session: true,
        live_events: true,
    }));
    screen.apply_action(&Action::VouchersUpdated(Arc::new(vouchers)));
    let action = press(&mut screen, KeyCode::Char('h'));
    assert!(matches!(
        action,
        Some(Action::NetworksSubTab(NetworksSubTab::Vouchers))
    ));
    screen
}

fn draw(screen: &NetworksScreen, width: u16, height: u16) -> String {
    render_lines(width, height, |frame, area| screen.render(frame, area)).join("\n")
}

/// The request a filled form sends, or the text of the form that kept it.
fn submit(screen: &mut NetworksScreen) -> Result<CreateVouchersRequest, String> {
    match press(screen, KeyCode::Enter) {
        Some(Action::ServiceWrite(ServiceWrite::CreateVouchers(request))) => Ok(*request),
        other => {
            assert!(other.is_none(), "{other:?}");
            Err(draw(screen, 100, 24))
        }
    }
}

fn shelf() -> Vec<Arc<Voucher>> {
    vec![
        voucher("v1", "0000000001", &json!({})),
        used("v2", "0000000002", &json!({"authorized_guest_limit": 3})),
        used("v3", "0000000003", &json!({})),
        used("v4", "0000000004", &json!({"authorized_guest_limit": null})),
        voucher(
            "v5",
            "0000000005",
            &json!({
                "expired": true, "authorized_guest_count": 1,
                "activated_at": "2026-05-01T10:00:00Z", "expires_at": "2026-05-02T10:00:00Z",
            }),
        ),
    ]
}

/// Someone at the front desk needs to know which code still works.
#[test]
fn the_table_says_which_codes_still_let_a_guest_in() {
    let screen = voucher_screen(shelf(), true);
    let text = draw(&screen, 110, 12);
    let row = |code: &str| {
        text.lines()
            .find(|line| line.contains(code))
            .unwrap_or_default()
    };
    for (code, status, guests) in [
        ("0000000001", "unused", "0/1"),
        ("0000000002", "in use", "1/3"),
        ("0000000003", "full", "1/1"),
        ("0000000004", "in use", " 1 "),
        ("0000000005", "expired", "1/1"),
    ] {
        let row = row(code);
        assert!(
            row.contains(status) && row.contains(guests),
            "{row}\n{text}"
        );
    }
    assert!(row("0000000002").contains("in 2h "), "{text}");
    assert!(row("0000000005").contains("d ago"), "{text}");
    assert!(text.contains("Vouchers (5)"), "{text}");
}

#[test]
fn a_code_is_found_however_it_was_written_down() {
    let mut screen = voucher_screen(
        vec![
            voucher("v1", "4861409510", &json!({"name": "Hotel"})),
            voucher("v2", "7700112233", &json!({})),
        ],
        true,
    );
    for query in ["4861409510", "48614-09510", "48614 09510", "hotel"] {
        screen.apply_action(&Action::SearchInput(query.to_owned()));
        let text = draw(&screen, 100, 10);
        assert!(text.contains("4861409510"), "{query}: {text}");
        assert!(!text.contains("7700112233"), "{query}: {text}");
    }
}

#[test]
fn the_detail_keeps_the_code_whole_and_says_when_its_time_starts() {
    let mut screen = voucher_screen(
        vec![voucher(
            "v1",
            "4861409510",
            &json!({"data_usage_limit_mb": 2048, "rx_rate_limit_kbps": 2500}),
        )],
        true,
    );
    press(&mut screen, KeyCode::Enter);
    let text = draw(&screen, 80, 24);
    for shown in [
        "Press day",
        "Code",
        "when the first guest uses it",
        "0 of 1",
        "2 GB",
        "2.5 Mbps",
        "No limit",
    ] {
        assert!(text.contains(shown), "{shown}: {text}");
    }
    assert!(!text.contains("more lines"), "{text}");
}

#[test]
fn a_filled_form_asks_for_what_it_says() {
    let mut screen = voucher_screen(Vec::new(), true);
    fill(&mut screen, &["12", "Press day", "90", "", "2048", "20000"]);
    let text = draw(&screen, 100, 24);
    for meaning in ["= 90m from the first guest", "= 2 GB", "= 20 Mbps"] {
        assert!(text.contains(meaning), "{meaning}: {text}");
    }
    let request = submit(&mut screen).expect("a request");
    assert_eq!(request.count, 12);
    assert_eq!(request.name.as_deref(), Some("Press day"));
    assert_eq!(request.time_limit_minutes, Some(90));
    assert_eq!(request.authorized_guest_limit, None);
    assert_eq!(request.data_usage_limit_mb, Some(2_048));
    assert_eq!(request.rx_rate_limit_kbps, Some(20_000));
    assert_eq!(request.tx_rate_limit_kbps, None);

    // As it opens, the form makes one single-use code for a day.
    let mut screen = voucher_screen(Vec::new(), true);
    fill(&mut screen, &[]);
    let request = submit(&mut screen).expect("a request");
    assert_eq!((request.count, request.name), (1, None));
    assert_eq!(request.time_limit_minutes, Some(1_440));
    assert_eq!(request.authorized_guest_limit, Some(1));
}

#[test]
fn a_draft_past_the_controllers_limits_stays_open_with_the_reason() {
    for (fields, reason) in [
        (&["0"][..], "Enter a number, from 1 to 1000"),
        (&["1", "", ""], "Enter minutes, from 1 to 1000000"),
        (
            &["1", "", "60", "0"],
            "Enter how many guests, or leave it empty",
        ),
        (
            &["1", "", "60", "1", "2000000"],
            "Enter megabytes, or leave it empty, from 1 to 1048576",
        ),
        (
            &["1", "", "60", "1", "", "", "1"],
            "or leave it empty, from 2 to 100000",
        ),
    ] {
        let mut screen = voucher_screen(Vec::new(), true);
        fill(&mut screen, fields);
        let text = submit(&mut screen).expect_err(reason);
        // A long reason wraps inside the form's border.
        let flat = text
            .replace('\u{2502}', " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(flat.contains(reason), "{reason}: {text}");
    }
}

#[test]
fn a_delete_names_the_code_and_what_it_costs() {
    let mut screen = voucher_screen(shelf(), true);
    let mut asked = Vec::new();
    for _ in 0..5 {
        let Some(Action::ShowConfirm(confirm)) = press(&mut screen, KeyCode::Char('D')) else {
            panic!("a delete asks first");
        };
        assert!(matches!(
            &*confirm.action,
            Action::ServiceWrite(ServiceWrite::DeleteVoucher(_))
        ));
        asked.push(format!(
            "{} {}",
            confirm.prompt,
            confirm.detail.unwrap_or_default()
        ));
        press(&mut screen, KeyCode::Char('j'));
    }
    assert!(asked[0].contains("0000000001 (Press day)?"), "{asked:#?}");
    assert!(asked[0].contains("Nobody has used it"), "{asked:#?}");
    assert!(asked[1].contains("1 guest came in on it"), "{asked:#?}");
    assert!(asked[4].contains("run out"), "{asked:#?}");
}

#[test]
fn an_empty_tab_says_why() {
    let mut screen = voucher_screen(Vec::new(), false);
    let text = draw(&screen, 100, 12);
    assert!(text.contains("Integration API"), "{text}");
    assert_eq!(screen.voucher_offers().len(), 0);
    let Some(Action::Notify(refusal)) = press(&mut screen, KeyCode::Char('c')) else {
        panic!("c says why it cannot create one");
    };
    assert_eq!(refusal.level, NotificationLevel::Warning);

    let text = draw(&voucher_screen(Vec::new(), true), 100, 12);
    assert!(text.contains("Press c to make some"), "{text}");
}

/// A search that hides the new code would leave its maker looking at a
/// list without it.
#[test]
fn a_new_voucher_is_selected_even_when_a_search_hides_it() {
    let mut screen = voucher_screen(shelf(), true);
    screen.apply_action(&Action::SearchInput("expired".to_owned()));
    fill(&mut screen, &["1", "Late arrival"]);
    let request = submit(&mut screen).expect("a request");
    screen.apply_action(&Action::ServiceWrite(ServiceWrite::CreateVouchers(
        Box::new(request),
    )));
    let mut listed = shelf();
    listed.push(voucher(
        "v9",
        "9999999999",
        &json!({"name": "Late arrival"}),
    ));
    screen.apply_action(&Action::VouchersUpdated(Arc::new(listed)));
    let id = EntityId::from("v9".to_owned());
    screen.apply_action(&Action::ServiceCreated(Ok(Some(id))));
    let text = draw(&screen, 100, 12);
    let row = text
        .lines()
        .find(|line| line.contains("9999999999"))
        .unwrap_or_default();
    assert!(row.contains('\u{25b8}'), "{text}");
    assert!(!text.contains("New vouchers"), "{text}");
}
