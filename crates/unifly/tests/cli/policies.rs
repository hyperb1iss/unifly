use predicates::prelude::*;
use serde_json::{Value, json};
use wiremock::matchers::{body_partial_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{mock_api_key_controller, mock_cmd};
const BASE: &str = "/proxy/network/v2/api/site/default";

async fn records(server: &MockServer, collection: &str, row: &Value) {
    Mock::given(method("GET"))
        .and(path(format!("{BASE}/{collection}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([row])))
        .with_priority(1)
        .mount(server)
        .await;
}

#[tokio::test]
async fn disabled_examples_go_to_their_distinct_create_endpoints() {
    for (group, file, collection, endpoint) in [
        (
            vec!["dns", "content-filtering"],
            "content-filter.json",
            "content-filtering",
            "content-filtering/create",
        ),
        (
            vec!["traffic-rules"],
            "traffic-rule.json",
            "trafficrules",
            "trafficrules",
        ),
        (
            vec!["traffic-rules", "objects"],
            "network-object.json",
            "object-oriented-network-configs",
            "object-oriented-network-config",
        ),
    ] {
        let server = mock_api_key_controller().await;
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("skill/examples")
            .join(file);
        let mut row: Value =
            serde_json::from_slice(&std::fs::read(&file).expect("example")).expect("JSON");
        assert_eq!(row["enabled"], false);
        let sent = row.clone();
        row[if collection == "object-oriented-network-configs" {
            "id"
        } else {
            "_id"
        }] = json!("saved-id");
        records(&server, collection, &row).await;
        Mock::given(method("POST"))
            .and(path(format!("{BASE}/{endpoint}")))
            .and(body_partial_json(sent))
            .respond_with(ResponseTemplate::new(200).set_body_json(&row))
            .expect(1)
            .mount(&server)
            .await;
        mock_cmd(&server)
            .args(group)
            .args(["create", "-F"])
            .arg(file)
            .args(["-o", "plain"])
            .assert()
            .success()
            .stdout("saved-id\n");
    }
}

#[tokio::test]
async fn replacing_categories_keeps_the_schedule_and_detects_ignored_changes() {
    let server = mock_api_key_controller().await;
    let mut row = json!({"_id":"lab","name":"Lab","enabled":true,"client_macs":["02:00:00:00:00:21"],
        "categories":["ADVERTISEMENT"], "schedule":{"mode":"EVERY_DAY","hour":12},"future_option":true});
    records(&server, "content-filtering", &row).await;
    row["categories"] = json!(["MALWARE"]);
    Mock::given(method("PUT"))
        .and(path(format!("{BASE}/content-filtering/lab")))
        .and(body_partial_json(&row))
        .respond_with(ResponseTemplate::new(200).set_body_json(&row))
        .expect(1)
        .mount(&server)
        .await;
    mock_cmd(&server)
        .args([
            "dns",
            "content-filtering",
            "update",
            "lab",
            "--category",
            "MALWARE",
        ])
        .assert()
        .failure()
        .stdout("")
        .stderr(predicate::str::contains("categories"));
}

#[tokio::test]
async fn a_classic_failure_never_replays_as_an_object_policy() {
    let server = mock_api_key_controller().await;
    Mock::given(method("POST"))
        .and(path(format!("{BASE}/trafficrules")))
        .respond_with(ResponseTemplate::new(501))
        .expect(1)
        .mount(&server)
        .await;
    mock_cmd(&server)
        .args([
            "traffic-rules",
            "create",
            "--name",
            "Lab",
            "--client",
            "02:00:00:00:00:21",
            "--app",
            "3",
            "--action",
            "block",
        ])
        .assert()
        .failure();
    let calls = server.received_requests().await.expect("calls");
    assert_eq!(calls.iter().filter(|r| r.method == "POST").count(), 1);
}

#[tokio::test]
async fn invalid_or_ambiguous_changes_make_no_writes() {
    let server = mock_api_key_controller().await;
    let row = json!({"id":"lab","name":"Lab","enabled":true,"targets":[{"type":"MAC","value":"02:00:00:00:00:21"}],"target_type":"CLIENTS",
        "secure":{"enabled":true,"internet":{"mode":"ALLOWLIST","domains":{"values":["example.org"]}}}});
    records(&server, "object-oriented-network-configs", &row).await;
    for args in [
        vec![
            "traffic-rules",
            "objects",
            "update",
            "lab",
            "--block-app",
            "3",
        ],
        vec![
            "traffic-rules",
            "create",
            "--name",
            "No scope",
            "--action",
            "block",
            "--client",
            "02:00:00:00:00:21",
        ],
        vec!["traffic-rules", "delete", "../networkconf", "-y"],
        vec![
            "traffic-rules",
            "objects",
            "update",
            "lab",
            "--download-kbps",
            "0",
        ],
        vec!["traffic-rules", "groups", "create", "--name", "No members"],
        vec![
            "dns",
            "content-filtering",
            "create",
            "--name",
            "No clients",
            "--category",
            "ADVERTISEMENT",
        ],
        vec![
            "dns",
            "content-filtering",
            "update",
            "lab",
            "-F",
            "missing",
            "--category",
            "FAMILY",
        ],
    ] {
        mock_cmd(&server).args(args).assert().failure();
    }
    assert!(
        server
            .received_requests()
            .await
            .expect("calls")
            .iter()
            .all(|r| r.method == "GET")
    );
}

#[tokio::test]
async fn object_shortcuts_cannot_relax_a_block_or_set_ineffective_limits() {
    let server = mock_api_key_controller().await;
    let row = json!({"id":"lab","name":"Lab","enabled":true,"targets":[{"type":"MAC","value":"02:00:00:00:00:21"}],"target_type":"CLIENTS",
        "secure":{"enabled":true,"internet":{"mode":"BLOCKLIST","everything":true}},
        "qos":{"enabled":true,"mode":"PRIORITIZE"}});
    records(&server, "object-oriented-network-configs", &row).await;
    for (flag, cause) in [
        ("--block-app", "all internet traffic"),
        ("--download-kbps", "QoS mode"),
    ] {
        mock_cmd(&server)
            .args(["traffic-rules", "objects", "update", "lab", flag, "1234"])
            .assert()
            .failure()
            .stderr(predicate::str::contains(cause));
    }
    assert!(
        server
            .received_requests()
            .await
            .expect("calls")
            .iter()
            .all(|r| r.method == "GET")
    );
}

#[tokio::test]
async fn adjusting_a_rate_preserves_burst_and_requires_a_limiting_mode_on_readback() {
    let server = mock_api_key_controller().await;
    let mut row = json!({"id":"lab","name":"Lab","enabled":true,"targets":[{"type":"MAC","value":"02:00:00:00:00:21"}],"target_type":"CLIENTS",
        "qos":{"enabled":true,"mode":"LIMIT_AND_PRIORITIZE","download_limit":{"enabled":true,"limit":5000,"burst":"ENABLED"}}});
    let collection = format!("{BASE}/object-oriented-network-configs");
    Mock::given(method("GET"))
        .and(path(&collection))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([row])))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    row["qos"]["download_limit"]["limit"] = json!(1234);
    Mock::given(method("PUT"))
        .and(path(format!("{BASE}/object-oriented-network-config/lab")))
        .and(body_partial_json(&row))
        .respond_with(ResponseTemplate::new(200).set_body_json(&row))
        .expect(1)
        .mount(&server)
        .await;
    row["qos"]["mode"] = json!("PRIORITIZE");
    records(&server, "object-oriented-network-configs", &row).await;
    mock_cmd(&server)
        .args([
            "traffic-rules",
            "objects",
            "update",
            "lab",
            "--download-kbps",
            "1234",
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("confirm qos"));
}
