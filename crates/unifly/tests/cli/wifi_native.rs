use super::*;

use serde_json::json;
use wiremock::matchers::{body_partial_json, method, path};
use wiremock::{Mock, ResponseTemplate};

#[tokio::test]
async fn wifi_native_binding_has_no_specific_network_id() {
    let server = mock_api_key_controller().await;
    let route = format!("/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/wifi/broadcasts");
    Mock::given(method("POST"))
        .and(path(&route))
        .and(body_partial_json(json!({"network": {"type": "NATIVE"}})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": MOCK_WIFI_ID, "name": "Native", "enabled": true, "type": "STANDARD",
            "securityConfiguration": {"type": "OPEN"}, "metadata": {}
        })))
        .expect(1)
        .mount(&server)
        .await;
    mock_cmd(&server)
        .args([
            "wifi",
            "create",
            "--name",
            "Native",
            "--network",
            "native",
            "--security",
            "open",
        ])
        .assert()
        .success();
    let requests = server.received_requests().await.expect("requests");
    let request = requests
        .iter()
        .find(|request| request.method == "POST" && request.url.path() == route)
        .expect("Wi-Fi create");
    assert_eq!(
        request.body_json::<serde_json::Value>().expect("body")["network"],
        json!({"type": "NATIVE"})
    );
}

#[tokio::test]
async fn wifi_invalid_network_identifier_fails_without_a_write() {
    let server = mock_api_key_controller().await;
    mock_cmd(&server)
        .args([
            "wifi",
            "create",
            "--name",
            "Invalid",
            "--network",
            "not-a-uuid",
            "--security",
            "open",
        ])
        .assert()
        .failure();
    let requests = server.received_requests().await.expect("requests");
    assert!(requests.iter().all(|request| request.method == "GET"));
}

fn broadcast() -> serde_json::Value {
    json!({
        "id": MOCK_WIFI_ID, "name": "Studio", "enabled": true, "type": "STANDARD",
        "network":{"type":"NATIVE"}, "broadcastingFrequenciesGHz":[2.4,5],
        "bandSteeringEnabled":false,"metadata":{},"hideName":true,
        "securityConfiguration":{"type":"WPA2_PERSONAL","passphrase":"old secret","fastRoamingEnabled":true,"groupRekeyIntervalSeconds":3600}
    })
}

#[tokio::test]
async fn wifi_updates_apply_band_network_and_security_changes_together() {
    for iot in [true, false] {
        let server = mock_api_key_controller().await;
        let route = format!(
            "/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/wifi/broadcasts/{MOCK_WIFI_ID}"
        );
        let put = network_writes::editable_detail(&server, &route, broadcast()).await;
        Mock::given(method("PUT"))
            .and(path(route))
            .respond_with(put)
            .expect(1)
            .mount(&server)
            .await;
        let mut cmd = mock_cmd(&server);
        cmd.args(["wifi", "update", MOCK_WIFI_ID, "--network", MOCK_SITE_ID]);
        if iot {
            cmd.args(["--broadcast-type", "iot-optimized", "--security", "open"]);
        } else {
            cmd.args([
                "--security",
                "wpa3-personal",
                "--passphrase",
                "new test phrase",
                "--frequencies",
                "5",
            ]);
        }
        cmd.assert().success();
        let requests = server.received_requests().await.expect("requests");
        let body = requests
            .iter()
            .find(|r| r.method == "PUT")
            .expect("update")
            .body_json::<serde_json::Value>()
            .expect("body");
        assert_eq!(
            body["network"],
            json!({"type":"SPECIFIC","networkId":MOCK_SITE_ID})
        );
        assert_eq!(body["hideName"], true);
        assert!(body.get("bandSteeringEnabled").is_none());
        if iot {
            assert_eq!(body["type"], "IOT_OPTIMIZED");
            assert!(body.get("broadcastingFrequenciesGHz").is_none());
            assert_eq!(body["securityConfiguration"], json!({"type":"OPEN"}));
        } else {
            assert_eq!(body["broadcastingFrequenciesGHz"], json!([5.0]));
            let security = &body["securityConfiguration"];
            assert_eq!(security["type"], "WPA3_PERSONAL");
            assert_eq!(security["fastRoamingEnabled"], true);
            assert_eq!(security["groupRekeyIntervalSeconds"], 3600);
            assert!(security["saeConfiguration"].is_object());
        }
    }
}

#[tokio::test]
async fn wifi_update_fails_when_only_the_put_response_has_the_new_security_mode() {
    let server = mock_api_key_controller().await;
    let mut accepted = broadcast();
    mock_wifi_detail(&server, ResponseTemplate::new(200).set_body_json(&accepted)).await;
    accepted["securityConfiguration"]["type"] = json!("WPA3_PERSONAL");
    accepted["securityConfiguration"]["passphrase"] = json!("new test phrase");
    Mock::given(method("PUT"))
        .and(path(format!(
            "/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/wifi/broadcasts/{MOCK_WIFI_ID}"
        )))
        .and(body_partial_json(
            json!({"securityConfiguration": {"type": "WPA3_PERSONAL"}}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(accepted))
        .expect(1)
        .mount(&server)
        .await;
    mock_cmd(&server)
        .env("NO_GRAPHICS", "1")
        .args([
            "wifi",
            "update",
            MOCK_WIFI_ID,
            "--security=wpa3-personal",
            "--passphrase=new test phrase",
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "did not confirm securityConfiguration.type",
        ))
        .stderr(predicate::str::contains("old secret").not())
        .stderr(predicate::str::contains("new test phrase").not());
    server.verify().await;
}

#[tokio::test]
async fn wifi_update_rejects_invalid_combinations_without_writing() {
    let server = mock_api_key_controller().await;
    mock_wifi_detail(
        &server,
        ResponseTemplate::new(200).set_body_json(broadcast()),
    )
    .await;
    for args in [
        vec!["--security=open", "--passphrase=not-applicable"],
        vec!["--security=wpa3-personal"],
        vec!["--frequencies=2.4,2.4"],
        vec!["--frequencies=4"],
        vec!["--network=invalid"],
        vec!["--frequencies=5", "--broadcast-type=iot-optimized"],
        vec!["--network=native", "-F", "wifi.json"],
    ] {
        mock_cmd(&server)
            .args(["wifi", "update", MOCK_WIFI_ID])
            .args(args)
            .assert()
            .failure();
    }
    assert!(
        server
            .received_requests()
            .await
            .expect("requests")
            .iter()
            .all(|request| request.method == "GET")
    );
}

#[tokio::test]
async fn iot_conversion_cannot_strip_a_captive_portal_or_accept_wpa3() {
    for hotspot in [true, false] {
        let server = mock_api_key_controller().await;
        let mut row = broadcast();
        if hotspot {
            row["securityConfiguration"] = json!({"type":"OPEN"});
            row["hotspotConfiguration"] = json!({"type":"CAPTIVE_PORTAL"});
        } else {
            row["securityConfiguration"]["type"] = json!("WPA2_WPA3_PERSONAL");
        }
        mock_wifi_detail(&server, ResponseTemplate::new(200).set_body_json(row)).await;
        mock_cmd(&server)
            .args([
                "wifi",
                "update",
                MOCK_WIFI_ID,
                "--broadcast-type",
                "iot-optimized",
            ])
            .assert()
            .failure()
            .stderr(predicate::str::contains(if hotspot {
                "hotspot"
            } else {
                "WPA2"
            }));
        assert!(
            server
                .received_requests()
                .await
                .expect("requests")
                .iter()
                .all(|r| r.method == "GET")
        );
    }
}

#[tokio::test]
async fn mixed_security_defaults_null_pmf_and_drops_incompatible_mlo() {
    for previous in ["WPA2_PERSONAL", "WPA3_PERSONAL"] {
        let server = mock_api_key_controller().await;
        let mut row = broadcast();
        row["securityConfiguration"]["type"] = json!(previous);
        if previous == "WPA2_PERSONAL" {
            row["securityConfiguration"]["pmfMode"] = serde_json::Value::Null;
        } else {
            row["mloEnabled"] = json!(false);
        }
        let route = format!(
            "/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/wifi/broadcasts/{MOCK_WIFI_ID}"
        );
        let put = network_writes::editable_detail(&server, &route, row).await;
        Mock::given(method("PUT"))
            .and(path(route))
            .respond_with(put)
            .expect(1)
            .mount(&server)
            .await;
        mock_cmd(&server)
            .args([
                "wifi",
                "update",
                MOCK_WIFI_ID,
                "--security=wpa2-wpa3-personal",
                "--passphrase=new test phrase",
            ])
            .assert()
            .success();
        let requests = server.received_requests().await.expect("requests");
        let body = requests
            .iter()
            .find(|r| r.method == "PUT")
            .expect("update")
            .body_json::<serde_json::Value>()
            .expect("body");
        assert!(body.get("mloEnabled").is_none());
        assert_eq!(body["securityConfiguration"]["pmfMode"], "OPTIONAL");
    }
}

#[tokio::test]
async fn wifi_update_preview_hides_old_and_new_keys_and_matches_the_resolved_put() {
    let server = mock_api_key_controller().await;
    let route = format!(
        "/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/wifi/broadcasts/{MOCK_WIFI_ID}"
    );
    let mut wifi = broadcast();
    wifi["extraOptions"] = json!([{"credentials":{"apiKey":"nested-secret"}}]);
    let put = network_writes::editable_detail(&server, &route, wifi).await;
    let file = tempfile::NamedTempFile::new().expect("WiFi changes");
    std::fs::write(
        file.path(),
        r#"{"passphrase":"new secret","frequencies_ghz":[5]}"#,
    )
    .expect("changes");
    let args = [
        "wifi",
        "update",
        MOCK_WIFI_ID,
        "-F",
        file.path().to_str().expect("path"),
    ];
    for format in ["table", "plain", "yaml", "json-compact", "json"] {
        let result = mock_cmd(&server)
            .args(args)
            .args(["--dry-run", "-o", format])
            .assert()
            .success();
        let output = result.get_output();
        for bytes in [&output.stdout, &output.stderr] {
            let text = String::from_utf8_lossy(bytes);
            assert!(
                !["old secret", "new secret", "nested-secret"]
                    .iter()
                    .any(|secret| text.contains(secret))
            );
        }
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(text.contains("passphrase") && text.contains("bandSteeringEnabled"));
    }
    let result = mock_cmd(&server)
        .args(args)
        .args(["--dry-run", "-o", "json"])
        .assert()
        .success();
    let preview: serde_json::Value =
        serde_json::from_slice(&result.get_output().stdout).expect("preview");
    assert_eq!(preview["before"]["bandSteeringEnabled"], false);
    let mut expected = preview["after"].clone();
    assert!(expected.get("bandSteeringEnabled").is_none());
    assert_eq!(
        expected["securityConfiguration"]["passphrase"],
        "***REDACTED***"
    );
    assert_eq!(expected["extraOptions"][0]["credentials"], "***REDACTED***");
    assert!(
        server
            .received_requests()
            .await
            .expect("requests")
            .iter()
            .all(|r| r.method == "GET")
    );

    expected["securityConfiguration"]["passphrase"] = json!("new secret");
    expected["extraOptions"][0]["credentials"] = json!({"apiKey":"nested-secret"});
    Mock::given(method("PUT"))
        .and(path(route))
        .and(wiremock::matchers::body_json(expected))
        .respond_with(put)
        .expect(1)
        .mount(&server)
        .await;
    mock_cmd(&server).args(args).assert().success();
    server.verify().await;
}

#[tokio::test]
async fn wifi_update_preview_rejects_a_single_passphrase_for_per_network_keys() {
    let server = mock_api_key_controller().await;
    let mut wifi = broadcast();
    wifi["securityConfiguration"]["presharedKeys"] = json!([{"passphrase":"private vlan key"}]);
    mock_wifi_detail(&server, ResponseTemplate::new(200).set_body_json(wifi)).await;
    mock_cmd(&server)
        .args([
            "wifi",
            "update",
            MOCK_WIFI_ID,
            "--dry-run",
            "--passphrase",
            "new secret",
        ])
        .assert()
        .failure()
        .stdout("")
        .stderr(predicate::str::contains("preshared key"));
    let output = mock_cmd(&server)
        .args([
            "wifi",
            "update",
            MOCK_WIFI_ID,
            "--dry-run",
            "--name",
            "Guest",
            "-o",
            "json",
        ])
        .assert()
        .success();
    let preview: serde_json::Value =
        serde_json::from_slice(&output.get_output().stdout).expect("preview");
    for side in ["before", "after"] {
        assert_eq!(
            preview[side]["securityConfiguration"]["presharedKeys"],
            "***REDACTED***"
        );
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
