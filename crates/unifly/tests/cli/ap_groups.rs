use predicates::prelude::*;
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{mock_api_key_controller, mock_cmd};

async fn controller(body: Value) -> MockServer {
    let server = mock_api_key_controller().await;
    Mock::given(method("GET"))
        .and(path("/proxy/network/v2/api/site/default/apgroups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .with_priority(1)
        .mount(&server)
        .await;
    server
}

#[tokio::test]
async fn ap_groups_list_and_resolve_by_name_or_id() {
    let server = controller(json!([
        {"_id":"all", "name":"All APs", "device_macs":["02:00:00:00:00:01"], "attr_no_delete":true},
        {"_id":"empty", "name":"192.0.2.1", "device_macs":[]}
    ]))
    .await;
    mock_cmd(&server)
        .args(["wifi", "ap-groups", "list", "--limit", "1", "-o", "plain"])
        .assert()
        .success()
        .stdout("all\n");
    for needle in ["ALL aps", "all"] {
        let output = mock_cmd(&server)
            .args(["wifi", "ap-groups", "get", needle, "-o", "json"])
            .assert()
            .success();
        assert_eq!(
            serde_json::from_slice::<Value>(&output.get_output().stdout).expect("group"),
            json!({"id":"all", "name":"All APs", "device_macs":["02:00:00:00:00:01"]})
        );
    }
    mock_cmd(&server)
        .args(["wifi", "ap-groups", "get", "192.0.2.1"])
        .assert()
        .success()
        .stdout(predicate::str::contains("None"));
}

#[tokio::test]
async fn ambiguous_or_unknown_ap_groups_report_the_lookup_command() {
    let server = controller(json!([
        {"_id":"a", "name":"East", "device_macs":[]},
        {"_id":"b", "name":"EAST", "device_macs":[]}
    ]))
    .await;
    for needle in ["east", "West"] {
        mock_cmd(&server)
            .args(["wifi", "ap-groups", "get", needle])
            .assert()
            .failure()
            .stderr(predicate::str::contains("wifi ap-groups list"));
    }
}

#[tokio::test]
async fn ap_group_errors_cannot_look_like_an_empty_or_partial_inventory() {
    for body in [
        json!({"error":{"message":"unavailable"}}),
        json!([{"_id":"a","name":"East","device_macs":[]},{"_id":"b","name":"West"}]),
        json!([{"_id":"a","name":"East","device_macs":["broken"]}]),
        json!([{"_id":"","name":"East","device_macs":[]}]),
    ] {
        let server = controller(body).await;
        mock_cmd(&server)
            .args(["wifi", "ap-groups", "list", "-o", "json"])
            .assert()
            .failure()
            .stdout("");
    }
}
