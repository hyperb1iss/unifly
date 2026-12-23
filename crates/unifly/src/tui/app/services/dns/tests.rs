use std::time::Duration;

use crossterm::event::KeyCode;
use serde_json::{Value, json};
use uuid::Uuid;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use unifly_api::{Controller, DemoFleetOptions};

use crate::tui::action::{NetworksSubTab, Notification, NotificationLevel, ServiceWrite};
use crate::tui::app::App;
use crate::tui::app::firewall::tests::{SITE, controller, mount_refresh, page};
use crate::tui::app::services::tests::{drawn, open, press, toast, write};

const NAME: &str = "vault.studio.example";

/// Fill the form for an A record named [`NAME`] and send it.
fn fill_and_send(app: &mut App) {
    press(app, [KeyCode::Char('c'), KeyCode::Tab]);
    press(app, NAME.chars().map(KeyCode::Char));
    press(app, [KeyCode::Tab]);
    press(app, "10.40.20.5".chars().map(KeyCode::Char));
    press(app, [KeyCode::Enter]);
}

/// Create the record of [`fill_and_send`] on a controller that answers `created`, and lists `listed` from then on.
async fn create(created: Value, listed: &[Value]) -> (App, Notification) {
    let server = MockServer::start().await;
    let controller = controller(&server).await;
    mount_refresh(&server).await;
    let records = format!("/proxy/network/integration/v1/sites/{SITE}/dns/policies");
    Mock::given(method("POST"))
        .and(path(records.clone()))
        .respond_with(ResponseTemplate::new(200).set_body_json(created))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path(records))
        .respond_with(ResponseTemplate::new(200).set_body_json(page(listed)))
        .with_priority(1)
        .mount(&server)
        .await;

    let mut app = App::new(Some(controller), None, false, true);
    open(&mut app, NetworksSubTab::Dns);
    fill_and_send(&mut app);
    let toast = toast(&mut app).await;
    server.verify().await;
    (app, toast)
}

fn record(fields: &Value) -> Value {
    let mut record = json!({
        "id": Uuid::from_u128(0xd45), "type": "A_RECORD", "enabled": true, "domain": NAME,
        "ipv4Address": "10.40.20.5", "ttlSeconds": 3600, "metadata": {"origin": "USER_DEFINED"},
    });
    if let (Some(record), Some(fields)) = (record.as_object_mut(), fields.as_object()) {
        record.extend(fields.clone());
    }
    record
}

#[tokio::test]
async fn a_record_counts_as_created_only_once_it_is_listed_as_asked() {
    let exact = record(&json!({}));
    let level = |toast: &Notification| toast.level;

    // The list decides, however the answer reads.
    for answer in [
        exact.clone(),
        record(&json!({ "type": "NEXT_RECORD" })),
        json!({}),
    ] {
        let (app, said) = create(
            answer.clone(),
            &[record(&json!({ "domain": "Vault.Studio.Example." }))],
        )
        .await;
        assert_eq!(level(&said), NotificationLevel::Success, "{answer}");
        assert_eq!(said.message, format!("Created {NAME}"), "{answer}");
        assert!(!drawn(&app).contains("New DNS record"), "{answer}");
    }

    // An answer nobody can read, and no such record: the form closes, so
    // that a second Enter does not add it twice, and the toast says to look.
    for answer in [record(&json!({ "type": "NEXT_RECORD" })), json!({})] {
        let (app, said) = create(answer.clone(), &[]).await;
        assert_eq!(level(&said), NotificationLevel::Warning, "{answer}");
        assert!(
            said.message.contains("Look for it before"),
            "{}",
            said.message
        );
        assert!(!drawn(&app).contains("New DNS record"), "{answer}");
    }

    let (_, said) = create(exact.clone(), &[]).await;
    assert_eq!(level(&said), NotificationLevel::Warning);
    assert!(
        said.message.contains("does not list it"),
        "{}",
        said.message
    );

    for (kept, what) in [
        (json!({ "ipv4Address": "10.40.20.6" }), "answer"),
        (json!({ "enabled": false }), "state"),
        (
            json!({ "domain": "vault.example", "ttlSeconds": 60 }),
            "name and TTL",
        ),
    ] {
        let kept = record(&kept);
        let (_, said) = create(kept.clone(), &[kept]).await;
        assert_eq!(level(&said), NotificationLevel::Warning, "{what}");
        assert_eq!(
            said.message,
            format!("The controller added {NAME} with a different {what}")
        );
    }
}

/// A record the controller already had is not one this create made, even
/// when the answer to the create names none. The screen here has yet to
/// hear of it, as when redaction shows it under another name.
#[tokio::test]
async fn a_record_that_was_there_before_is_refused_and_never_called_created() {
    let server = MockServer::start().await;
    let controller = controller(&server).await;
    mount_refresh(&server).await;
    let records = format!("/proxy/network/integration/v1/sites/{SITE}/dns/policies");
    Mock::given(method("POST"))
        .and(path(records.clone()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .expect(0)
        .mount(&server)
        .await;
    let older = record(&json!({ "domain": "Vault.Studio.Example." }));
    Mock::given(method("GET"))
        .and(path(records))
        .respond_with(ResponseTemplate::new(200).set_body_json(page(&[older])))
        .with_priority(1)
        .mount(&server)
        .await;
    controller.refresh_dns_policies().await.expect("records");

    let mut app = App::new(Some(controller), None, false, true);
    open(&mut app, NetworksSubTab::Dns);
    fill_and_send(&mut app);
    let settled = tokio::time::timeout(Duration::from_secs(10), app.action_rx.recv()).await;
    let settled = settled.expect("the form hears back").expect("an answer");
    app.process_action(&settled).expect("action");
    let form = drawn(&app);
    assert!(form.contains("New DNS record"), "{form}");
    assert!(
        form.contains("Vault.Studio.Example. already answers with 10.40.20.5"),
        "{form}"
    );
    server.verify().await;
}

/// Every type is read back from fields of its own, so each could differ
/// from its request without anything being wrong.
#[tokio::test]
async fn a_record_of_any_type_that_was_kept_as_asked_is_created() {
    let demo = Controller::demo(DemoFleetOptions::default());
    demo.connect().await.expect("demo fleet connects");
    let mut app = App::new(Some(demo), None, false, true);
    for (kind, fields) in [
        ("A", json!({ "value": "10.40.20.9", "ttl_seconds": 60 })),
        (
            "AAAA",
            json!({ "value": "2001:0db8:0:0::21", "ttl_seconds": 60 }),
        ),
        (
            "CNAME",
            json!({ "value": "nas.studio.example", "ttl_seconds": 60 }),
        ),
        (
            "MX",
            json!({ "value": "mail.studio.example", "priority": 10 }),
        ),
        ("TXT", json!({ "value": "\"one, two\"" })),
        (
            "SRV",
            json!({
                "value": "dir.studio.example", "service": "_ldap", "protocol": "_tcp",
                "port": 389, "priority": 10, "weight": 5,
            }),
        ),
        ("FORWARD", json!({ "value": "10.40.20.1" })),
    ] {
        let mut request = json!({
            "name": NAME, "domain": NAME, "policy_type": kind, "enabled": true,
        });
        if let (Some(request), Some(fields)) = (request.as_object_mut(), fields.as_object()) {
            request.extend(fields.clone());
        }
        let request = serde_json::from_value(request).expect("a DNS record request");
        write(&mut app, ServiceWrite::CreateDns(Box::new(request)));
        let said = toast(&mut app).await;
        assert_eq!(said.message, format!("Created {NAME}"), "{kind}");
    }
}
