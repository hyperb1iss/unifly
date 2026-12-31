use predicates::prelude::*;
use serde_json::{Value, json};
use wiremock::matchers::{body_partial_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{mock_api_key_controller, mock_cmd};

const SETTINGS: &str = "/proxy/network/api/s/default/rest/setting";

fn read(section: &Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "meta": {"rc": "ok"}, "data": [section],
    }))
}

async fn controller(expected: Value, after: ResponseTemplate) -> MockServer {
    let server = mock_api_key_controller().await;
    Mock::given(method("GET"))
        .and(path(SETTINGS))
        .respond_with(read(
            &json!({"key": "ips", "ips_mode": "ids", "enabled": true}),
        ))
        .with_priority(1)
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/proxy/network/api/s/default/set/setting/ips"))
        .and(body_partial_json(expected))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "meta": {"rc": "ok"}, "data": [],
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path(SETTINGS))
        .respond_with(after)
        .with_priority(2)
        .expect(1)
        .mount(&server)
        .await;
    server
}

#[tokio::test]
async fn set_verifies_a_matching_value_even_when_unchanged() {
    let server = controller(
        json!({"enabled": true}),
        read(&json!({"key": "ips", "enabled": true})),
    )
    .await;
    mock_cmd(&server)
        .args(["settings", "set", "ips", "enabled", "true"])
        .assert()
        .success()
        .stderr(predicate::str::contains("Setting 'ips' updated"));
}

#[tokio::test]
async fn set_rejects_metadata_only_without_writing() {
    let server = mock_api_key_controller().await;
    Mock::given(method("GET"))
        .and(path(SETTINGS))
        .respond_with(read(&json!({"key": "ips"})))
        .with_priority(1)
        .mount(&server)
        .await;
    mock_cmd(&server)
        .args(["settings", "set", "ips", "--data", r#"{"key":"ips"}"#])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("setting field"));
    assert!(
        server
            .received_requests()
            .await
            .expect("requests")
            .iter()
            .all(|r| r.method == "GET")
    );
}

#[tokio::test]
async fn set_checks_only_requested_fields_and_never_prints_credentials() {
    let patch = json!({"ips_mode": "ips", "servers": [{"name": "test", "x_password": "hidden"}]});
    let server = controller(
        patch.clone(),
        read(&json!({"key": "ips", "ips_mode": "ips", "enabled": false,
            "servers": [{"name": "test", "id": 1, "x_password": "***"}]})),
    )
    .await;
    mock_cmd(&server)
        .args(["settings", "set", "ips", "--data", &patch.to_string()])
        .assert()
        .success()
        .stdout("")
        .stderr(predicate::str::contains("hidden").not())
        .stderr(predicate::str::contains("credential"));
}

#[tokio::test]
async fn set_reports_dropped_fields_after_partial_success() {
    let patch = json!({"ips_mode": "ips", "ad_blocking_enabled": true, "dns_filters": ["private"]});
    let server = controller(
        patch.clone(),
        read(&json!({"key": "ips", "ips_mode": "ips", "dns_filters": []})),
    )
    .await;
    mock_cmd(&server)
        .args(["settings", "set", "ips", "--data", &patch.to_string()])
        .assert()
        .code(1)
        .stdout("")
        .stderr(predicate::str::contains("ad_blocking_enabled"))
        .stderr(predicate::str::contains("dns_filters"))
        .stderr(predicate::str::contains("ips_mode").not())
        .stderr(predicate::str::contains("private").not())
        .stderr(predicate::str::contains("updated").not());
}

#[tokio::test]
async fn set_checks_positional_fields_even_when_quiet() {
    let server = controller(
        json!({"enabled": false}),
        read(&json!({"key": "ips", "enabled": true})),
    )
    .await;
    mock_cmd(&server)
        .args(["settings", "set", "ips", "enabled", "false", "--quiet"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("enabled"));
}

#[tokio::test]
async fn failed_read_after_write_distinguishes_an_unknown_result() {
    let server = controller(json!({"enabled": false}), ResponseTemplate::new(403)).await;
    mock_cmd(&server)
        .args(["settings", "set", "ips", "enabled", "false"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("accepted"))
        .stderr(predicate::str::contains("check"))
        .stderr(predicate::str::contains("updated").not());
}
