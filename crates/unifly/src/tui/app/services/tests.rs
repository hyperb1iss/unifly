use std::sync::Arc;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::json;
use uuid::Uuid;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use unifly_api::{
    Command, CommandResult, Controller, CreateDnsPolicyRequest, CreateVouchersRequest,
    DemoFleetOptions, EntityId,
};

use crate::config::DemoConfig;
use crate::sanitizer::Sanitizer;
use crate::tui::action::{
    Access, Action, NetworksSubTab, Notification, NotificationLevel, ServiceWrite,
};
use crate::tui::app::App;
use crate::tui::app::firewall::tests::{SITE, controller, mount_refresh, page};
use crate::tui::screen::ScreenId;
use crate::tui::table::render_lines;

async fn demo() -> Controller {
    let demo = Controller::demo(DemoFleetOptions::default());
    demo.connect().await.expect("demo fleet connects");
    demo
}

/// Process queued actions until one carries a toast, and return it.
pub(super) async fn toast(app: &mut App) -> Notification {
    loop {
        let action = tokio::time::timeout(Duration::from_secs(10), app.action_rx.recv())
            .await
            .expect("the write reports back")
            .expect("the action channel stays open");
        app.process_action(&action).expect("action");
        if let Action::OpFinished { notification, .. } | Action::Notify(notification) =
            action.inner()
        {
            return notification.clone();
        }
    }
}

pub(super) fn write(app: &mut App, write: ServiceWrite) {
    app.process_action(&Action::ServiceWrite(write))
        .expect("write");
}

/// The Networks screen on `sub_tab`, as a connected app shows it.
pub(super) fn open(app: &mut App, sub_tab: NetworksSubTab) {
    app.process_action(&Action::SwitchScreen(ScreenId::Networks))
        .expect("screen");
    app.process_action(&Action::AccessUpdated(Access {
        integration: true,
        session: true,
        live_events: true,
    }))
    .expect("access");
    app.process_action(&Action::NetworksSubTab(sub_tab))
        .expect("sub-tab");
}

/// Press keys on the active screen, processing what each returns.
pub(super) fn press(app: &mut App, keys: impl IntoIterator<Item = KeyCode>) {
    for code in keys {
        app.frame(100, 30);
        let action = app
            .handle_key_event(KeyEvent::new(code, KeyModifiers::NONE))
            .expect("key");
        if let Some(action) = action {
            app.process_action(&action).expect("action");
        }
    }
}

fn type_text(app: &mut App, text: &str) {
    press(app, text.chars().map(KeyCode::Char));
}

pub(super) fn drawn(app: &App) -> String {
    let screen = app
        .screens
        .get(&ScreenId::Networks)
        .expect("the Networks screen");
    render_lines(120, 30, |frame, area| screen.render(frame, area)).join("\n")
}

pub(super) fn a_record(domain: &str, address: &str) -> CreateDnsPolicyRequest {
    serde_json::from_value(json!({
        "name": domain, "policy_type": "A", "enabled": true, "domain": domain,
        "value": address, "ttl_seconds": 3600,
    }))
    .expect("an A record request")
}

fn dns_record(controller: &Controller, domain: &str) -> Option<(EntityId, bool)> {
    controller
        .dns_policies_snapshot()
        .iter()
        .find(|record| record.domain == domain)
        .map(|record| (record.id.clone(), record.enabled))
}

#[tokio::test]
async fn a_dns_record_can_be_switched_off_and_deleted() {
    let demo = demo().await;
    let mut app = App::new(Some(demo.clone()), None, false, true);
    let name = "nas.neonharbor.example";
    let (id, _) = dns_record(&demo, name).expect("the demo record");

    write(
        &mut app,
        ServiceWrite::SetDnsEnabled {
            id: id.clone(),
            on: false,
        },
    );
    assert_eq!(
        app.notices.messages(),
        [format!("Disabling {name}\u{2026}")]
    );
    let notification = toast(&mut app).await;
    assert_eq!(notification.message, format!("Disabled {name}"));
    assert_eq!(dns_record(&demo, name), Some((id.clone(), false)));

    write(&mut app, ServiceWrite::DeleteDns(id.clone()));
    let notification = toast(&mut app).await;
    assert_eq!(notification.level, NotificationLevel::Success);
    assert_eq!(notification.message, format!("Deleted {name}"));
    assert_eq!(dns_record(&demo, name), None);

    // The record is gone, so nothing more is sent for it.
    write(&mut app, ServiceWrite::DeleteDns(id));
    assert_eq!(
        app.notices.latest().map(|toast| toast.message.as_str()),
        Some("That DNS record is no longer on the controller")
    );
}

#[tokio::test]
async fn a_new_dns_record_closes_its_form_and_a_refused_one_keeps_it() {
    let demo = demo().await;
    let mut app = App::new(Some(demo.clone()), None, false, true);
    open(&mut app, NetworksSubTab::Dns);

    let fill = |app: &mut App, name: &str| {
        press(app, [KeyCode::Char('c'), KeyCode::Tab]);
        type_text(app, name);
        press(app, [KeyCode::Tab]);
        type_text(app, "10.40.20.5");
        press(app, [KeyCode::Enter]);
    };
    fill(&mut app, "vault.neonharbor.example");
    assert!(drawn(&app).contains("Saving"), "{}", drawn(&app));
    let notification = toast(&mut app).await;
    assert_eq!(notification.message, "Created vault.neonharbor.example");
    assert!(!drawn(&app).contains("New DNS record"));
    assert!(dns_record(&demo, "vault.neonharbor.example").is_some());

    // Someone else added a record the screen does not list yet, so the
    // controller is the one to refuse the duplicate, and its reason lands
    // in the form.
    let theirs = a_record("attic.neonharbor.example", "10.40.20.5");
    demo.execute(Command::CreateDnsPolicy(theirs))
        .await
        .expect("the other admin's record");
    fill(&mut app, "attic.neonharbor.example");
    let refusal = tokio::time::timeout(Duration::from_secs(10), app.action_rx.recv())
        .await
        .expect("an answer")
        .expect("open channel");
    app.process_action(&refusal).expect("answer");
    let refusal = refusal.inner();
    let refused = matches!(refusal, Action::ServiceCreated(Err(_)));
    let text = drawn(&app);
    let kept = text.contains("New DNS record") && !text.contains("Saving");
    assert!(refused && kept, "{refusal:?}\n{text}");
}

#[tokio::test]
async fn without_a_connection_a_create_form_says_nothing_was_sent() {
    let mut app = App::new(None, None, false, true);
    open(&mut app, NetworksSubTab::Dns);
    press(&mut app, [KeyCode::Char('c'), KeyCode::Tab]);
    type_text(&mut app, "nas.example");
    press(&mut app, [KeyCode::Tab]);
    type_text(&mut app, "10.0.0.5");
    press(&mut app, [KeyCode::Enter]);
    let answer = app.action_rx.try_recv().expect("the form hears back");
    app.process_action(&answer).expect("answer");
    assert!(
        drawn(&app).contains("Not connected to a controller"),
        "{}",
        drawn(&app)
    );
}

const RECORD: u128 = 0xd45;

/// The controller answers 200 to both writes and changes nothing. The
/// toasts must say so, not "Disabled" and "Deleted".
#[tokio::test]
async fn a_dns_write_the_controller_accepted_but_did_not_make_is_an_error() {
    let server = MockServer::start().await;
    let controller = controller(&server).await;
    mount_refresh(&server).await;
    let id = Uuid::from_u128(RECORD);
    let held = json!({
        "id": id, "type": "A_RECORD", "enabled": true, "domain": "nas.studio.example",
        "ipv4Address": "10.40.20.5", "ttlSeconds": 300,
        "metadata": {"origin": "USER_DEFINED"},
    });
    let list = format!("/proxy/network/integration/v1/sites/{SITE}/dns/policies");
    Mock::given(method("GET"))
        .and(path(list.clone()))
        .respond_with(ResponseTemplate::new(200).set_body_json(page(std::slice::from_ref(&held))))
        .with_priority(1)
        .mount(&server)
        .await;
    for verb in ["GET", "PUT", "DELETE"] {
        Mock::given(method(verb))
            .and(path(format!("{list}/{id}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(held.clone()))
            .expect(1)
            .mount(&server)
            .await;
    }
    controller
        .refresh_dns_policies()
        .await
        .expect("first read of the records");
    let mut app = App::new(Some(controller), None, false, true);
    let id = EntityId::Uuid(id);

    write(
        &mut app,
        ServiceWrite::SetDnsEnabled {
            id: id.clone(),
            on: false,
        },
    );
    let notification = toast(&mut app).await;
    assert_eq!(notification.level, NotificationLevel::Error);
    assert_eq!(
        notification.message,
        "The controller accepted the change, but nas.studio.example is still enabled"
    );

    write(&mut app, ServiceWrite::DeleteDns(id));
    let notification = toast(&mut app).await;
    assert_eq!(notification.level, NotificationLevel::Error);
    assert_eq!(
        notification.message,
        "The controller accepted the delete, but nas.studio.example is still there"
    );
    server.verify().await;
}

/// Whoever switches to another controller while a write is running is no
/// longer looking at the one it went to. Nothing of it may show there: not
/// its toast, not a form's answer, not a selected row.
#[tokio::test]
async fn a_write_that_outlives_its_controller_says_nothing_on_the_next_one() {
    let demo = demo().await;
    let (id, _) = dns_record(&demo, "nas.neonharbor.example").expect("the demo record");
    let voucher = demo.vouchers_snapshot()[0].id.clone();
    let vouchers: CreateVouchersRequest =
        serde_json::from_value(json!({ "count": 2, "time_limit_minutes": 60 }))
            .expect("a voucher request");
    let writes = [
        ServiceWrite::SetDnsEnabled {
            id: id.clone(),
            on: false,
        },
        ServiceWrite::CreateDns(Box::new(a_record("vault.example", "10.40.20.5"))),
        ServiceWrite::DeleteDns(id),
        ServiceWrite::CreateVouchers(Box::new(vouchers)),
        ServiceWrite::DeleteVoucher(voucher),
        ServiceWrite::RestartVpn {
            id: truck(&demo).await,
            name: "Location truck".into(),
        },
    ];
    for sent in writes {
        let mut app = App::new(Some(demo.clone()), None, false, true);
        open(&mut app, NetworksSubTab::Dns);
        let label = format!("{sent:?}");
        write(&mut app, sent);
        app.process_action(&Action::ControllerChanged)
            .expect("change");
        assert!(app.notices.is_empty(), "{label}: {:?}", app.notices);
        toast(&mut app).await;
        while let Ok(action) = app.action_rx.try_recv() {
            app.process_action(&action).expect("action");
        }
        assert!(app.notices.is_empty(), "{label}: {:?}", app.notices);
        assert!(drawn(&app).contains("DNS (0)"), "{label}\n{}", drawn(&app));
    }
}

/// A change that failed is worth knowing about after the switch too, in
/// words that name nothing on the controller that was left.
#[tokio::test]
async fn a_write_that_fails_behind_a_switch_is_reported_without_names() {
    let demo = demo().await;
    let refused = a_record("vault.example", "10.40.20.5");
    demo.execute(Command::CreateDnsPolicy(refused.clone()))
        .await
        .expect("the first of two alike");
    let gone = ServiceWrite::RestartVpn {
        id: EntityId::from("nobody"),
        name: "Harbor truck".into(),
    };
    for sent in [ServiceWrite::CreateDns(Box::new(refused)), gone] {
        let mut app = App::new(Some(demo.clone()), None, false, true);
        open(&mut app, NetworksSubTab::Dns);
        let label = format!("{sent:?}");
        write(&mut app, sent);
        app.process_action(&Action::ControllerChanged)
            .expect("change");
        while app.notices.is_empty() {
            let action = tokio::time::timeout(Duration::from_secs(10), app.action_rx.recv())
                .await
                .unwrap_or_else(|_| panic!("{label}: nothing was said"))
                .expect("the action channel stays open");
            app.process_action(&action).expect("action");
        }
        assert_eq!(
            app.notices.messages(),
            [Notification::left_behind().message.as_str()],
            "{label}"
        );
    }
}

/// The VPN client connection the demo has down.
async fn truck(demo: &Controller) -> EntityId {
    let vpn = demo.vpn_inventory().await.expect("inventory");
    vpn.clients
        .iter()
        .find(|client| client.name == "Location truck")
        .map(|client| client.id.clone())
        .expect("the demo's truck")
}

/// Under redaction the store still holds the real name, so a toast has to
/// go through the sanitizer like the list did.
#[tokio::test]
async fn a_redacted_record_is_named_by_its_stand_in() {
    let demo = demo().await;
    let (id, _) = dns_record(&demo, "nas.neonharbor.example").expect("the demo record");
    let sanitizer = Arc::new(Sanitizer::new(&DemoConfig {
        redact_names: vec!["neonharbor".into()],
        ..DemoConfig::default()
    }));
    let mut app = App::new(Some(demo), Some(sanitizer), false, true);
    write(&mut app, ServiceWrite::DeleteDns(id));
    let notification = toast(&mut app).await;
    assert!(notification.message.starts_with("Deleted "));
    assert!(
        !notification.message.to_lowercase().contains("neonharbor"),
        "{}",
        notification.message
    );
}

/// An address copied off a redacted screen into the form is a stand-in too.
#[tokio::test]
async fn a_record_for_a_masked_address_answers_with_the_real_one() {
    let demo = demo().await;
    let sanitizer = Arc::new(Sanitizer::new(&DemoConfig::default()));
    let shown = sanitizer.sanitize_ip("8.8.4.1".parse().expect("address"));
    let mut app = App::new(Some(demo.clone()), Some(sanitizer), false, true);
    // A text is what was typed, also when it looks like an address.
    let text = CreateDnsPolicyRequest {
        policy_type: unifly_api::model::DnsPolicyType::TxtRecord,
        ..a_record("text.neonharbor.example", &format!("{shown}/24"))
    };
    let address = a_record("edge.neonharbor.example", &shown.to_string());
    for request in [address, text] {
        write(&mut app, ServiceWrite::CreateDns(Box::new(request)));
        toast(&mut app).await;
    }
    let records = demo.dns_policies_snapshot();
    let value = |domain: &str| {
        let made = records.iter().find(|record| record.domain == domain);
        made.expect("the new record").value.clone()
    };
    assert_eq!(value("edge.neonharbor.example"), "8.8.4.1");
    assert_eq!(value("text.neonharbor.example"), format!("{shown}/24"));
}

/// Process actions until the VPN tab has an answer, and draw it.
async fn read_vpns(app: &mut App) -> String {
    loop {
        let action = tokio::time::timeout(Duration::from_secs(10), app.action_rx.recv())
            .await
            .expect("the read answers")
            .expect("open channel");
        app.process_action(&action).expect("action");
        if matches!(action.inner(), Action::VpnFetched(_)) {
            return drawn(app);
        }
    }
}

#[tokio::test]
async fn a_vpn_connection_restarts_and_the_tab_follows_it() {
    let mut app = App::new(Some(demo().await), None, false, true);
    open(&mut app, NetworksSubTab::Vpn);
    app.process_action(&Action::Tick).expect("tick");
    let text = read_vpns(&mut app).await;
    let row = |text: &str| {
        text.lines()
            .find(|line| line.contains("Location truck"))
            .map(ToOwned::to_owned)
            .unwrap_or_default()
    };
    assert!(row(&text).contains("down"), "{text}");

    press(
        &mut app,
        [KeyCode::Char('G'), KeyCode::Char('k'), KeyCode::Char('R')],
    );
    press(&mut app, [KeyCode::Char('y')]);
    let text = read_vpns(&mut app).await;
    assert!(row(&text).contains("connecting"), "{text}");
    assert!(
        app.notices
            .messages()
            .contains(&"Restart requested for Location truck"),
        "{:?}",
        app.notices.messages()
    );
}

/// The VPN reads that have answered once nothing is left running.
async fn vpn_answers(app: &mut App) -> usize {
    let mut answers = 0;
    while let Ok(Some(action)) =
        tokio::time::timeout(Duration::from_millis(200), app.action_rx.recv()).await
    {
        app.process_action(&action).expect("action");
        answers += usize::from(matches!(action.inner(), Action::VpnFetched(_)));
    }
    answers
}

/// The palette reads the VPNs when it opens and the tab does on its next
/// tick. Two reads at once could answer in the wrong order, and the older
/// would stay on screen.
#[tokio::test]
async fn one_vpn_read_runs_at_a_time_and_a_new_controller_starts_its_own() {
    let mut app = App::new(Some(demo().await), None, false, true);
    open(&mut app, NetworksSubTab::Vpn);
    let ask = |app: &mut App, action: Action| app.process_action(&action).expect("request");
    ask(&mut app, Action::RequestVpn);
    ask(&mut app, Action::RequestVpn);
    assert_eq!(vpn_answers(&mut app).await, 1);
    ask(&mut app, Action::RequestVpn);
    assert_eq!(vpn_answers(&mut app).await, 1, "the first has ended");

    // A read that was stuck on a lost link does not hold up the one after
    // the link is back.
    ask(&mut app, Action::RequestVpn);
    ask(&mut app, Action::Connected);
    assert_eq!(vpn_answers(&mut app).await, 1);

    // What the controller just left still has to say is dropped, and does
    // not keep the next one from being asked.
    ask(&mut app, Action::RequestVpn);
    ask(&mut app, Action::ControllerChanged);
    assert_eq!(vpn_answers(&mut app).await, 0);
    assert!(!drawn(&app).contains("Crew VPN"), "{}", drawn(&app));
    ask(&mut app, Action::RequestVpn);
    ask(&mut app, Action::ControllerChanged);
    ask(&mut app, Action::RequestVpn);
    assert_eq!(vpn_answers(&mut app).await, 1);
    assert!(drawn(&app).contains("Crew VPN"), "{}", drawn(&app));
}

#[tokio::test]
async fn a_redacted_vpn_tab_shows_no_public_end_or_name() {
    let sanitizer = Arc::new(Sanitizer::new(&DemoConfig {
        redact_names: vec!["crew".into(), "colorist".into()],
        redact_wan_ips: true,
        ..DemoConfig::default()
    }));
    let mut app = App::new(Some(demo().await), Some(sanitizer), false, true);
    open(&mut app, NetworksSubTab::Vpn);
    app.process_action(&Action::RequestVpn).expect("request");
    let text = read_vpns(&mut app).await;
    assert!(text.contains("Soundstage B"), "{text}");
    for hidden in ["Crew", "crew", "colorist"] {
        assert!(!text.contains(hidden), "{hidden} in\n{text}");
    }
}

#[tokio::test]
async fn new_vouchers_are_listed_and_one_can_be_deleted() {
    let demo = demo().await;
    let mut app = App::new(Some(demo.clone()), None, false, true);
    open(&mut app, NetworksSubTab::Vouchers);
    app.process_action(&Action::VouchersUpdated(demo.vouchers_snapshot()))
        .expect("vouchers");
    let before = demo.vouchers_snapshot().len();

    press(&mut app, [KeyCode::Char('c'), KeyCode::Backspace]);
    type_text(&mut app, "3");
    press(&mut app, [KeyCode::Tab]);
    type_text(&mut app, "Wrap party");
    press(&mut app, [KeyCode::Enter]);
    assert!(drawn(&app).contains("Saving"), "{}", drawn(&app));
    let notification = toast(&mut app).await;
    assert_eq!(notification.message, "Created 3 vouchers");
    assert_eq!(demo.vouchers_snapshot().len(), before + 3);

    // The cursor waits on the first of them, so `D` is about that one.
    app.process_action(&Action::VouchersUpdated(demo.vouchers_snapshot()))
        .expect("vouchers");
    press(&mut app, [KeyCode::Char('D'), KeyCode::Char('y')]);
    let notification = toast(&mut app).await;
    assert_eq!(notification.level, NotificationLevel::Success);
    let left = demo.vouchers_snapshot();
    let party = left
        .iter()
        .filter(|voucher| voucher.name.as_deref() == Some("Wrap party"));
    assert_eq!(party.count(), 2, "{}", notification.message);
}

/// A code without the limit it was asked to have lets in more guests than
/// whoever hands it out thinks.
#[tokio::test]
async fn vouchers_kept_with_other_limits_are_not_reported_as_created() {
    let server = MockServer::start().await;
    let controller = controller(&server).await;
    mount_refresh(&server).await;
    let held = json!({
        "id": Uuid::from_u128(0x0c0d), "code": "4861409510", "name": "Press day",
        "expired": false, "createdAt": "2026-05-01T09:00:00Z", "timeLimitMinutes": 60,
        "authorizedGuestCount": 0,
    });
    let list = format!("/proxy/network/integration/v1/sites/{SITE}/hotspot/vouchers");
    Mock::given(method("POST"))
        .and(path(list.clone()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "vouchers": [held] })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path(list))
        .respond_with(ResponseTemplate::new(200).set_body_json(page(std::slice::from_ref(&held))))
        .with_priority(1)
        .mount(&server)
        .await;
    let mut app = App::new(Some(controller), None, false, true);
    for (limits, level) in [
        (
            json!({ "count": 1, "time_limit_minutes": 60 }),
            NotificationLevel::Success,
        ),
        (
            json!({ "count": 1, "time_limit_minutes": 60, "authorized_guest_limit": 1 }),
            NotificationLevel::Warning,
        ),
    ] {
        let request: CreateVouchersRequest =
            serde_json::from_value(limits).expect("a voucher request");
        write(&mut app, ServiceWrite::CreateVouchers(Box::new(request)));
        let said = toast(&mut app).await;
        assert_eq!(said.level, level, "{}", said.message);
        assert!(!said.message.contains("4861409510"), "{}", said.message);
    }
}

/// The vouchers exist, so the form must not stay open for a second Enter
/// to make them again.
#[tokio::test]
async fn vouchers_made_with_an_unreadable_answer_close_the_form() {
    let server = MockServer::start().await;
    let controller = controller(&server).await;
    mount_refresh(&server).await;
    let list = format!("/proxy/network/integration/v1/sites/{SITE}/hotspot/vouchers");
    Mock::given(method("POST"))
        .and(path(list))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "data": 7 })))
        .expect(1)
        .mount(&server)
        .await;
    let mut app = App::new(Some(controller), None, false, true);
    open(&mut app, NetworksSubTab::Vouchers);
    press(&mut app, [KeyCode::Char('c'), KeyCode::Enter]);
    assert!(drawn(&app).contains("Saving"), "{}", drawn(&app));
    let said = toast(&mut app).await;
    assert_eq!(said.level, NotificationLevel::Warning, "{}", said.message);
    assert!(
        said.message.contains("could not be read"),
        "{}",
        said.message
    );
    assert!(!drawn(&app).contains("Saving"), "{}", drawn(&app));
    press(&mut app, [KeyCode::Enter]);
    server.verify().await;
}

/// The controller takes the delete and keeps the voucher. Its code would
/// go on letting people in, so the toast must not say it is gone.
#[tokio::test]
async fn a_voucher_that_outlives_its_delete_is_an_error() {
    let server = MockServer::start().await;
    let controller = controller(&server).await;
    mount_refresh(&server).await;
    let id = Uuid::from_u128(0x0c0d);
    let held = json!({
        "id": id, "code": "4861409510", "name": "Press day", "expired": false,
        "createdAt": "2026-05-01T09:00:00Z", "timeLimitMinutes": 60, "authorizedGuestCount": 0,
    });
    let list = format!("/proxy/network/integration/v1/sites/{SITE}/hotspot/vouchers");
    Mock::given(method("GET"))
        .and(path(list.clone()))
        .respond_with(ResponseTemplate::new(200).set_body_json(page(std::slice::from_ref(&held))))
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path(format!("{list}/{id}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"vouchersDeleted": 0})))
        .expect(1)
        .mount(&server)
        .await;
    controller.refresh_vouchers().await.expect("first read");
    let mut app = App::new(Some(controller), None, false, true);

    write(&mut app, ServiceWrite::DeleteVoucher(EntityId::Uuid(id)));
    let notification = toast(&mut app).await;
    assert_eq!(notification.level, NotificationLevel::Error);
    assert_eq!(
        notification.message,
        "The controller accepted the delete, but the Press day voucher is still there"
    );
    server.verify().await;
}

/// Toasts are kept in a history and warnings in the log, and neither is a
/// place for a code. The voucher goes by its note, as this session draws
/// it, and by nothing more when it has none.
#[tokio::test]
async fn a_toast_never_names_a_voucher_by_its_code() {
    let demo = demo().await;
    let sanitizer = Arc::new(Sanitizer::new(&DemoConfig {
        redact_names: vec!["press day".into()],
        ..DemoConfig::default()
    }));
    for (name, sanitizer, shown) in [
        (Some("Press day"), None, "Deleted the Press day voucher"),
        (Some("Press day"), Some(sanitizer), "Deleted the "),
        (None, None, "Deleted the voucher"),
    ] {
        let made: CreateVouchersRequest =
            serde_json::from_value(json!({ "count": 1, "name": name, "time_limit_minutes": 60 }))
                .expect("a voucher request");
        let made = demo.execute(Command::CreateVouchers(made)).await;
        let Ok(CommandResult::Vouchers(made)) = made else {
            panic!("the demo makes vouchers: {made:?}");
        };
        demo.refresh_vouchers().await.expect("refresh");
        let redacting = sanitizer.is_some();
        let mut app = App::new(Some(demo.clone()), sanitizer, false, true);
        write(&mut app, ServiceWrite::DeleteVoucher(made[0].id.clone()));
        let progress = app.notices.messages().join(" ");
        let done = toast(&mut app).await.message;
        assert!(done.starts_with(shown), "{done}");
        for text in [&progress, &done] {
            assert!(!text.contains(&made[0].code), "{text}");
            assert!(!redacting || !text.contains("Press day"), "{text}");
        }
    }
}

/// The rest of a refresh succeeds without these two lists, so nothing but
/// the tab can say that one is missing or old.
#[tokio::test]
async fn a_list_that_could_not_be_read_is_neither_empty_nor_fresh() {
    let server = MockServer::start().await;
    mount_refresh(&server).await;
    let controller = controller(&server).await;
    controller.full_refresh().await.expect("refresh");
    let mut app = App::new(Some(controller.clone()), None, false, true);
    let tabs = [
        (
            NetworksSubTab::Dns,
            "dns/policies",
            "DNS records could not be read",
        ),
        (
            NetworksSubTab::Vouchers,
            "hotspot/vouchers",
            "Vouchers could not be read",
        ),
    ];
    for (sub_tab, _, why) in tabs {
        open(&mut app, sub_tab);
        app.process_action(&Action::Tick).expect("tick");
        let text = drawn(&app);
        assert!(text.contains(why), "{text}");
        assert!(!text.contains("last read"), "there is nothing old: {text}");
    }

    let rows = [
        json!({
            "id": Uuid::from_u128(1), "type": "A_RECORD", "enabled": true,
            "domain": "nas.example", "ipv4Address": "192.168.1.9", "ttlSeconds": 300,
            "metadata": {"origin": "USER_DEFINED"},
        }),
        json!({
            "id": Uuid::from_u128(2), "name": "Front desk", "code": "4819203374",
            "createdAt": "2026-01-01T00:00:00Z", "expired": false, "timeLimitMinutes": 60,
            "authorizedGuestCount": 0,
        }),
    ];
    for ((_, route, _), row) in tabs.iter().zip(&rows) {
        Mock::given(method("GET"))
            .and(path(format!(
                "/proxy/network/integration/v1/sites/{SITE}/{route}"
            )))
            .respond_with(ResponseTemplate::new(200).set_body_json(page(std::slice::from_ref(row))))
            .up_to_n_times(1)
            .mount(&server)
            .await;
    }
    // The first reads both lists, and the second fails to again.
    for old in [false, true] {
        controller.full_refresh().await.expect("refresh");
        app.hand_over_services().expect("lists");
        app.process_action(&Action::Tick).expect("tick");
        for ((sub_tab, ..), entry) in tabs.iter().zip(["nas.example", "Front desk"]) {
            open(&mut app, *sub_tab);
            let text = drawn(&app);
            assert!(text.contains(entry), "{text}");
            assert_eq!(text.contains("last read failed"), old, "{text}");
        }
    }

    app.process_action(&Action::ControllerChanged)
        .expect("switch");
    app.controller = Some(demo().await);
    app.process_action(&Action::Tick).expect("tick");
    for (sub_tab, _, why) in tabs {
        open(&mut app, sub_tab);
        assert!(!drawn(&app).contains(why), "that was the one before");
    }
}
