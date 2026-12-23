//! DNS updates by flag, and NAT rules that name their network.

use predicates::prelude::*;
use predicates::str::contains;
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{MOCK_SITE_ID, mock_api_key_controller, mock_cmd, unifly_cmd};

const RECORD: &str = "a65e1179-63d4-44c0-bafe-34aef05e4a53";
const WAN: &str = "5f1a0000000000000000000a";

async fn serve_record(server: &MockServer, record: &Value) {
    let route = format!("/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/dns/policies/{RECORD}");
    for verb in ["GET", "PUT"] {
        Mock::given(method(verb))
            .and(path(route.clone()))
            .respond_with(ResponseTemplate::new(200).set_body_json(record))
            .with_priority(1)
            .mount(server)
            .await;
    }
}

async fn writes(server: &MockServer, verb: &str) -> Vec<Value> {
    server
        .received_requests()
        .await
        .expect("requests")
        .iter()
        .filter(|request| request.method.as_str() == verb)
        .map(|request| serde_json::from_slice(&request.body).expect("a JSON body"))
        .collect()
}

#[tokio::test]
async fn a_dns_record_is_switched_and_moved_by_flag() {
    let server = mock_api_key_controller().await;
    serve_record(
        &server,
        &json!({
            "id": RECORD, "metadata": {"origin": "USER_DEFINED"}, "type": "A_RECORD", "enabled": false,
            "domain": "staging.example", "ipv4Address": "10.40.20.45", "ttlSeconds": 300,
        }),
    )
    .await;
    mock_cmd(&server)
        .args(["dns", "update", RECORD, "--enabled", "true"])
        .assert()
        .success();
    mock_cmd(&server)
        .args(["dns", "update", RECORD, "--value", "10.40.20.50"])
        .args(["--ttl", "60"])
        .assert()
        .success();
    let sent = writes(&server, "PUT").await;
    assert_eq!(
        sent,
        [
            json!({"type": "A_RECORD", "enabled": true, "domain": "staging.example",
                "ipv4Address": "10.40.20.45", "ttlSeconds": 300}),
            json!({"type": "A_RECORD", "enabled": false, "domain": "staging.example",
                "ipv4Address": "10.40.20.50", "ttlSeconds": 60}),
        ]
    );
}

#[tokio::test]
async fn a_field_the_record_type_lacks_is_refused_before_a_write() {
    let server = mock_api_key_controller().await;
    serve_record(
        &server,
        &json!({
            "id": RECORD, "metadata": {"origin": "USER_DEFINED"}, "type": "MX_RECORD", "enabled": true,
            "domain": "example", "mailServerDomain": "mail.example", "priority": 10,
        }),
    )
    .await;
    mock_cmd(&server)
        .args(["dns", "update", RECORD, "--ttl", "60"])
        .assert()
        .failure()
        .stderr(contains("MX_RECORD").and(contains("ttl_seconds")));
    assert_eq!(writes(&server, "PUT").await, Vec::<Value>::new());
}

#[test]
fn a_dns_update_names_a_change_once() {
    unifly_cmd()
        .args(["dns", "update", RECORD])
        .assert()
        .code(2)
        .stderr(contains("--from-file"));
    unifly_cmd()
        .args(["dns", "update", RECORD, "--enabled", "true", "-F", "x.json"])
        .assert()
        .code(2)
        .stderr(contains("cannot be used with"));
}

#[tokio::test]
async fn a_nat_rule_takes_its_network_by_name() {
    let server = mock_api_key_controller().await;
    Mock::given(method("GET"))
        .and(path("/proxy/network/api/s/default/rest/networkconf"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "meta": {"rc": "ok"},
            "data": [
                {"_id": WAN, "name": "Internet 1", "purpose": "wan"},
                {"_id": "5f1a0000000000000000000b", "name": "LAN", "purpose": "corporate"},
            ],
        })))
        .with_priority(1)
        .mount(&server)
        .await;
    let nat = "/proxy/network/v2/api/site/default/nat";
    Mock::given(method("GET"))
        .and(path(nat))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(nat))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "_id": "nat-1", "description": "Out", "enabled": true, "type": "MASQUERADE",
        })))
        .mount(&server)
        .await;
    let create = |interface: &str| {
        let mut command = mock_cmd(&server);
        command
            .args(["nat", "policies", "create", "--name", "Out"])
            .args(["--type", "masquerade", "--interface-id", interface]);
        command.assert()
    };
    create("internet 1").success();
    create(WAN).success();
    create("Internet 9").code(4).stderr(contains("Internet 9"));

    let sent = writes(&server, "POST").await;
    let interfaces: Vec<&Value> = sent.iter().map(|body| &body["out_interface"]).collect();
    assert_eq!(interfaces, [WAN, WAN]);
}
