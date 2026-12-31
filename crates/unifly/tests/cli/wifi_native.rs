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
        mock_wifi_detail(
            &server,
            ResponseTemplate::new(200).set_body_json(broadcast()),
        )
        .await;
        let route = format!(
            "/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/wifi/broadcasts/{MOCK_WIFI_ID}"
        );
        Mock::given(method("PUT"))
            .and(path(&route))
            .respond_with(ResponseTemplate::new(200).set_body_json(broadcast()))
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
        mock_wifi_detail(&server, ResponseTemplate::new(200).set_body_json(&row)).await;
        Mock::given(method("PUT"))
            .and(path(format!(
                "/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/wifi/broadcasts/{MOCK_WIFI_ID}"
            )))
            .respond_with(ResponseTemplate::new(200).set_body_json(&row))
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
