use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use super::*;

#[tokio::test]
async fn missing_optional_collection_warns_on_stderr_without_corrupting_json() {
    let server = mock_api_key_controller().await;
    Mock::given(method("GET"))
        .and(path(format!(
            "/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/dns/policies"
        )))
        .respond_with(
            ResponseTemplate::new(404)
                .set_body_json(serde_json::json!({"message": "not supported"})),
        )
        .with_priority(1)
        .mount(&server)
        .await;
    let output = mock_cmd(&server)
        .env_remove("RUST_LOG")
        .args(["devices", "list", "-o", "json"])
        .output()
        .expect("CLI");
    assert!(output.status.success());
    let rows: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("clean JSON stdout");
    assert_eq!(rows, serde_json::json!([]));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("optional fetch failed"), "{stderr}");
    assert!(stderr.contains("dns/policies"), "{stderr}");
    assert!(stderr.contains("404"), "{stderr}");
}

#[tokio::test]
async fn dns_requires_complete_results_and_skips_unrelated_inventory() {
    for (status, body) in [
        (403, serde_json::json!({"message":"forbidden"})),
        (404, serde_json::json!({"message":"not supported"})),
        (
            200,
            serde_json::json!({"offset":0,"count":1,"limit":200,"totalCount":1,"data":[{"broken":true}]}),
        ),
        (
            200,
            serde_json::json!({"offset":0,"count":0,"limit":200,"totalCount":1,"data":[]}),
        ),
    ] {
        let server = mock_api_key_controller().await;
        Mock::given(method("GET"))
            .and(path(format!(
                "/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/dns/policies"
            )))
            .respond_with(ResponseTemplate::new(status).set_body_json(body))
            .with_priority(1)
            .mount(&server)
            .await;
        for args in [vec!["dns", "list"], vec!["dns", "get", "unknown"]] {
            let before = request_count(&server).await;
            let output = mock_cmd(&server)
                .args(args)
                .args(["-o", "json"])
                .output()
                .expect("cli");
            assert!(!output.status.success());
            assert_eq!(output.stdout, b"");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(!stderr.contains("not found"), "{stderr}");
            assert!(request_count(&server).await - before <= 4);
        }
    }

    let server = mock_api_key_controller().await;
    mock_cmd(&server)
        .args(["dns", "list", "-o", "json"])
        .assert()
        .success()
        .stdout("[]\n");
    assert!(request_count(&server).await <= 4);
    assert!(
        server
            .received_requests()
            .await
            .expect("requests")
            .iter()
            .all(|r| !r.url.path().contains("/clients"))
    );
}

#[tokio::test]
async fn verbose_raw_reads_never_log_command_payloads() {
    for level in ["-vv", "-vvv"] {
        let server = mock_api_key_controller().await;
        let output = mock_cmd(&server)
            .env_remove("RUST_LOG")
            .args([
                level,
                "api",
                "integration/v1/sites",
                "-d",
                r#"{"password":"dispatch-marker"}"#,
            ])
            .output()
            .expect("cli");
        assert!(output.status.success());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("dispatching command"), "{stderr}");
        assert!(!stderr.contains("dispatch-marker"));
        assert!(request_count(&server).await <= 4);
    }
}

#[tokio::test]
async fn invalid_nat_tokens_never_send_writes() {
    let server = mock_api_key_controller().await;
    for args in [
        vec!["create", "--name", "test", "--type", "srouce"],
        vec![
            "create",
            "--name",
            "test",
            "--type",
            "destination",
            "--protocol",
            "tpc",
        ],
        vec!["update", "abcd", "--type", "masqurade"],
        vec!["update", "abcd", "--protocol", "tpc"],
    ] {
        mock_cmd(&server)
            .args(["nat", "policies", "--yes"])
            .args(args)
            .assert()
            .failure()
            .stderr(predicate::str::contains("NAT"));
    }
    assert!(
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(|r| r.method.as_str() == "GET")
    );
}

#[tokio::test]
async fn audit_orders_each_pair_and_keeps_domain_evidence() {
    use serde_json::json;
    let server = mock_api_key_controller().await;
    let base = format!("/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/firewall");
    let from = MOCK_SITE_ID;
    let to = MOCK_WIFI_ID;
    let policy = json!({"name":"Review","enabled":true,"index":200,"action":{"type":"ALLOW"},"source":{"zoneId":from},"destination":{"zoneId":to}});
    let mut domain = policy.clone();
    domain["index"] = json!(100);
    domain["name"] = json!("Specific");
    domain["source"]["trafficFilter"] =
        json!({"type":"DOMAIN","domainFilter":{"type":"DOMAINS","domains":["example.org"]}});
    let zones = json!([{"id":from,"name":"Guest","networkIds":[],"metadata":{}},{"id":to,"name":"Home","networkIds":[],"metadata":{}}]);
    for (route, data) in [("zones", zones), ("policies", json!([policy, domain]))] {
        Mock::given(method("GET"))
            .and(path(format!("{base}/{route}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(
                json!({"offset":0,"count":2,"limit":200,"totalCount":2,"data":data}),
            ))
            .with_priority(1)
            .mount(&server)
            .await;
    }
    let output = mock_cmd(&server)
        .args([
            "firewall",
            "audit",
            "--source-zone",
            "Guest",
            "--destination-zone",
            "Home",
            "-o",
            "json",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", combined_output(&output));
    let entries: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        entries[0]["policy"]["source"]["filter"]["domains"][0],
        "example.org"
    );
    assert_eq!(entries[0]["findings"], json!([]));
    assert_eq!(
        entries[1]["findings"],
        json!(["cross-zone allow without endpoint filters"])
    );
    mock_cmd(&server)
        .args(["firewall", "audit", "--source-zone", "Home", "-o", "json"])
        .assert()
        .success()
        .stdout("[]\n");
    mock_cmd(&server)
        .args(["firewall", "audit", "--source-zone", "missing"])
        .assert()
        .failure();
    assert!(
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(|r| r.method.as_str() == "GET")
    );
}

#[test]
fn audit_runs_offline() {
    let data = demo_json(&["firewall", "audit"]);
    assert_ne!(data.as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn vpn_health_reads_current_session_health_directly() {
    let server = mock_api_key_controller().await;
    Mock::given(method("GET"))
        .and(path("/proxy/network/api/s/default/stat/health"))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            serde_json::json!({"meta":{"rc":"ok"},"data":[{"subsystem":"vpn","status":"ok"}]}),
        ))
        .with_priority(1)
        .expect(1)
        .mount(&server)
        .await;
    let output = mock_cmd(&server)
        .args(["vpn", "health", "-o", "json"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", combined_output(&output));
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["subsystem"], "vpn");
    assert!(request_count(&server).await <= 4);
}

#[tokio::test]
async fn audit_refuses_to_label_unknown_actions_as_blocked() {
    let server = mock_api_key_controller().await;
    Mock::given(method("GET"))
        .and(path(format!(
            "/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/firewall/policies"
        )))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "offset":0,"limit":200,"count":1,"totalCount":1,
            "data":[{"name":"New","enabled":true,"action":{"type":"NEW_ACTION"}}]
        })))
        .with_priority(1)
        .mount(&server)
        .await;
    mock_cmd(&server)
        .args(["firewall", "audit", "-o", "json"])
        .assert()
        .failure()
        .stdout("")
        .code(2)
        .stderr(predicate::str::contains("incomplete firewall policy"))
        .stderr(predicate::str::contains("unrecognized"));
}
