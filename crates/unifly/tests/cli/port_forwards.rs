use predicates::str::contains;
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{mock_api_key_controller, mock_cmd};

const ROUTE: &str = "/proxy/network/api/s/default/rest/portforward";

fn forward() -> Value {
    json!({
        "_id": "abc123", "name": "Web", "enabled": true,
        "pfwd_interface": "wan", "proto": "tcp", "dst_port": "443",
        "fwd": "192.0.2.22", "fwd_port": "8443", "log": false,
        "src": "198.51.100.0/24"
    })
}

async fn serve(rows: Value) -> MockServer {
    let server = mock_api_key_controller().await;
    Mock::given(method("GET"))
        .and(path(ROUTE))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "meta": {"rc":"ok"}, "data": rows
        })))
        .with_priority(1)
        .mount(&server)
        .await;
    server
}

#[tokio::test]
async fn classic_rules_are_independent_of_v2_nat() {
    let mut second = forward();
    second["_id"] = json!("def456");
    second["name"] = json!("Mail");
    second["enabled"] = json!(false);
    let server = serve(json!([forward(), second])).await;
    mock_cmd(&server)
        .args(["nat", "port-forwards", "list", "--all", "-o", "json"])
        .assert()
        .success()
        .stdout(contains("192.0.2.22"))
        .stdout(contains("198.51.100.0/24"))
        .stdout(contains("Mail"));
    mock_cmd(&server)
        .args([
            "nat",
            "port-forwards",
            "list",
            "--filter",
            "enabled.eq('true')",
            "-o",
            "plain",
        ])
        .assert()
        .success()
        .stdout("abc123\n");
    mock_cmd(&server)
        .args(["nat", "port-forwards", "get", "web", "-o", "plain"])
        .assert()
        .success()
        .stdout("abc123\n");
    mock_cmd(&server)
        .args(["nat", "port-forwards", "get", "def456"])
        .assert()
        .success()
        .stdout(contains("Mail"))
        .stdout(contains("8443"));
    assert!(
        server
            .received_requests()
            .await
            .expect("requests")
            .iter()
            .all(|r| !r.url.path().ends_with("/nat"))
    );
    mock_cmd(&server)
        .args(["nat", "policies", "list", "--all", "-o", "json"])
        .assert()
        .success()
        .stdout("[]\n");
}

#[tokio::test]
async fn broken_port_forward_never_disappears_from_a_successful_audit() {
    let server = serve(json!([forward(), {"name": "Broken"}])).await;
    mock_cmd(&server)
        .args(["nat", "port-forwards", "list", "--all", "-o", "json"])
        .assert()
        .failure()
        .stdout("")
        .stderr(contains("port forward"));
}

#[tokio::test]
async fn changing_forward_state_requires_the_controller_to_keep_it() {
    let mut saved = forward();
    let fields = saved.as_object_mut().expect("test forward");
    let id = fields.remove("_id").expect("forward ID");
    fields.insert("id".into(), id);
    let server = serve(json!([saved])).await;
    Mock::given(method("PUT"))
        .and(path(format!("{ROUTE}/abc123")))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"meta":{"rc":"ok"},"data":[]})),
        )
        .expect(2)
        .mount(&server)
        .await;
    mock_cmd(&server)
        .args(["nat", "port-forwards", "update", "abc123", "--enable"])
        .assert()
        .success();
    mock_cmd(&server)
        .args(["nat", "port-forwards", "update", "abc123", "--disable"])
        .assert()
        .failure()
        .stderr(contains("enabled"));
    let requests = server.received_requests().await.expect("requests");
    let writes: Vec<_> = requests
        .iter()
        .filter(|r| r.method == "PUT")
        .map(|r| r.body_json::<Value>().expect("update payload"))
        .collect();
    assert_eq!(writes, [json!({"enabled":true}), json!({"enabled":false})]);
}

#[tokio::test]
async fn ambiguous_or_invalid_forward_changes_never_write() {
    let server = serve(json!([forward()])).await;
    for args in [
        vec!["update", "abc123", "--enable", "--disable"],
        vec!["update", "abc123", "--disable", "-F", "missing"],
        vec!["update", "abc123"],
        vec!["delete", "abc123"],
        vec!["delete", "../networkconf", "--yes"],
    ] {
        mock_cmd(&server)
            .args(["nat", "port-forwards"])
            .args(args)
            .assert()
            .failure();
    }

    let file = tempfile::NamedTempFile::new().expect("file");
    for patch in [
        json!({"enable":true}),
        json!({"_id":"other"}),
        json!({"dst_port":"65536"}),
        json!({"proto":"udp_tcp"}),
        json!({"src":"198.51.100.1/33"}),
        json!({}),
    ] {
        std::fs::write(file.path(), patch.to_string()).expect("write request");
        mock_cmd(&server)
            .args(["nat", "port-forwards", "update", "abc123", "-F"])
            .arg(file.path())
            .assert()
            .failure()
            .stderr(contains("invalid port forward"));
    }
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
async fn source_limits_require_confirmation_and_never_replace_a_group() {
    let mut rule = forward();
    rule["src_limiting_enabled"] = json!(false);
    rule["src_limiting_type"] = json!("ip");
    let server = serve(json!([rule])).await;
    let file = tempfile::NamedTempFile::new().expect("file");
    let mut body: Value = serde_json::from_str(include_str!(
        "../../skill/examples/classic-port-forward.json"
    ))
    .expect("example");
    for (method_name, route, args, diagnostic) in [
        (
            "POST",
            ROUTE.to_owned(),
            vec!["create", "-F"],
            "source restriction",
        ),
        (
            "PUT",
            format!("{ROUTE}/abc123"),
            vec!["update", "abc123", "-F"],
            "src_limiting_enabled",
        ),
    ] {
        Mock::given(method(method_name))
            .and(path(route))
            .and(wiremock::matchers::body_partial_json(json!({
                "src": "198.51.100.0/24", "src_limiting_enabled":true,"src_limiting_type":"ip"
            })))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({"meta":{"rc":"ok"},"data":[rule]})),
            )
            .expect(1)
            .mount(&server)
            .await;
        std::fs::write(file.path(), body.to_string()).expect("write request");
        mock_cmd(&server)
            .args(["nat", "port-forwards"])
            .args(args)
            .arg(file.path())
            .assert()
            .failure()
            .stderr(contains(diagnostic));
        body = json!({"src":"198.51.100.0/24"});
    }
    rule["src_firewall_group_id"] = json!("group");
    let grouped = serve(json!([rule])).await;
    mock_cmd(&grouped)
        .args(["nat", "port-forwards", "update", "abc123", "-F"])
        .arg(file.path())
        .assert()
        .failure()
        .stderr(contains("source groups"));
    assert!(
        grouped
            .received_requests()
            .await
            .expect("requests")
            .iter()
            .all(|r| r.method == "GET")
    );
}
