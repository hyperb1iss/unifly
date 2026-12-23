use super::*;

use unifly_api::{Command, CommandResult, CreateVouchersRequest};

fn voucher(id: u128, code: &str) -> serde_json::Value {
    json!({
        "id": uuid::Uuid::from_u128(id), "code": code, "name": "Crew day pass",
        "createdAt": "2026-12-01T09:00:00Z", "authorizedGuestCount": 0,
        "timeLimitMinutes": 480, "expired": false,
    })
}

async fn connected(server: &MockServer) -> Controller {
    mock_api_key_with_legacy(server).await;
    let controller = Controller::new(base_config(
        Url::parse(&server.uri()).unwrap(),
        AuthCredentials::ApiKey(secret("the-key")),
        LEGACY_SITE_NAME,
        false,
    ));
    controller.connect_lightweight().await.unwrap();
    controller
}

#[tokio::test]
async fn created_vouchers_come_back_and_unset_limits_are_not_sent() {
    let server = MockServer::start().await;
    let controller = connected(&server).await;
    Mock::given(method("POST"))
        .and(path(integration_route("hotspot/vouchers")))
        .and(body_json(json!({
            "name": "Crew day pass", "count": 2, "timeLimitMinutes": 480,
        })))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({
            "vouchers": [voucher(1, "4861409510"), voucher(2, "7305518264")],
        })))
        .expect(1)
        .mount(&server)
        .await;

    let result = controller
        .execute(Command::CreateVouchers(CreateVouchersRequest {
            count: 2,
            name: Some("Crew day pass".into()),
            time_limit_minutes: Some(480),
            data_usage_limit_mb: None,
            rx_rate_limit_kbps: None,
            tx_rate_limit_kbps: None,
            authorized_guest_limit: None,
        }))
        .await
        .expect("the controller made the vouchers");

    let CommandResult::Vouchers(created) = result else {
        panic!("expected the new vouchers, got {result:?}");
    };
    let codes: Vec<&str> = created.iter().map(|v| v.code.as_str()).collect();
    assert_eq!(codes, ["4861409510", "7305518264"]);
    controller.disconnect().await;
}

#[tokio::test]
async fn a_voucher_refresh_reads_the_list_again() {
    let server = MockServer::start().await;
    let controller = connected(&server).await;
    assert!(controller.vouchers_snapshot().is_empty());
    Mock::given(method("GET"))
        .and(path(integration_route("hotspot/vouchers")))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(integration_page(&voucher(1, "4861409510"))),
        )
        .with_priority(1)
        .mount(&server)
        .await;

    controller.refresh_vouchers().await.unwrap();

    let vouchers = controller.vouchers_snapshot();
    assert_eq!(vouchers.len(), 1);
    assert_eq!(vouchers[0].code, "4861409510");
    controller.disconnect().await;
}
