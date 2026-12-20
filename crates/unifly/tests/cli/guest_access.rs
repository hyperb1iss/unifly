use super::*;
use serde_json::json;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, ResponseTemplate};

const GUEST: &str = "fcea2002-9b13-4eaa-88e5-146fd9db47fa";
const FILTER: &str = "guestDetails.roomNumber.eq('101')";

#[tokio::test]
async fn guest_reads_hide_private_fields_and_writes_require_scope() {
    let server = mock_api_key_controller().await;
    let guests = format!("/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/hotspot/guests");
    let one = format!("{guests}/{GUEST}");
    let payload = json!({"id":GUEST,"macAddress":"22:33:44:55:66:77","guestDetails":{"email":"private-marker"},
        "personalWifiPassword":{"chosenByGuest":false,"password":"private-marker","ssid":"Office"},
        "authorization":{"authorizationMethod":"VOUCHER","voucherId":MOCK_SITE_ID,"authorizedAt":"2026-01-01T12:00:00Z","expiresAt":"2026-01-01T13:00:00Z"}});
    Mock::given(method("GET"))
        .and(path(&guests))
        .and(query_param("filter", FILTER))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({"count":1,"offset":0,"limit":200,"totalCount":1,"data":[payload]}),
        ))
        .with_priority(1)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path(&one))
        .respond_with(ResponseTemplate::new(200).set_body_json(payload))
        .with_priority(1)
        .expect(1)
        .mount(&server)
        .await;
    for args in [vec!["list", "--filter", FILTER], vec!["get", GUEST]] {
        let output = mock_cmd(&server)
            .args(["hotspot", "guests", "-vvv", "-o", "json"])
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", combined_output(&output));
        assert!(!combined_output(&output).contains("private-marker"));
        assert!(String::from_utf8_lossy(&output.stdout).contains("voucherId"));
    }

    for args in [
        vec!["end", GUEST],
        vec!["end", "invalid", "--yes"],
        vec!["end-matching", "--filter", " ", "--yes"],
        vec!["issue-password", GUEST],
        vec!["revoke-password", GUEST],
    ] {
        mock_cmd(&server)
            .args(["hotspot", "guests"])
            .args(args)
            .assert()
            .failure();
    }
    assert!(
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(|r| r.method.as_str() == "GET")
    );
    let result = json!({"unauthorizedGuestDeviceCount":1});
    for (priority, count) in [(1, 500), (2, 7), (3, 0)] {
        Mock::given(method("DELETE"))
            .and(path(&guests))
            .and(query_param("filter", FILTER))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"unauthorizedGuestDeviceCount":count})),
            )
            .with_priority(priority)
            .up_to_n_times(1)
            .expect(1)
            .mount(&server)
            .await;
    }
    Mock::given(method("DELETE"))
        .and(path(&one))
        .respond_with(ResponseTemplate::new(200).set_body_json(result.clone()))
        .expect(1)
        .mount(&server)
        .await;
    for (args, count) in [
        (vec!["end", GUEST], 1),
        (vec!["end-matching", "--filter", FILTER], 507),
    ] {
        let output = mock_cmd(&server)
            .args(["hotspot", "guests", "--yes", "-o", "json"])
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", combined_output(&output));
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
            json!({"unauthorizedGuestDeviceCount":count})
        );
    }
    Mock::given(method("DELETE"))
        .and(path(format!("{one}/personal-wifi-password")))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    mock_cmd(&server)
        .args(["hotspot", "guests", "revoke-password", GUEST, "--yes"])
        .assert()
        .success();
}

#[tokio::test]
async fn guest_batch_failure_reports_the_confirmed_count_without_response_text() {
    let server = mock_api_key_controller().await;
    let guests = format!("/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/hotspot/guests");
    for (priority, status, body) in [
        (1, 200, json!({"unauthorizedGuestDeviceCount":500})),
        (2, 403, json!({"message":"private-marker"})),
    ] {
        Mock::given(method("DELETE"))
            .and(path(&guests))
            .and(query_param("filter", FILTER))
            .respond_with(ResponseTemplate::new(status).set_body_json(body))
            .with_priority(priority)
            .up_to_n_times(1)
            .expect(1)
            .mount(&server)
            .await;
    }
    let output = mock_cmd(&server)
        .args([
            "hotspot",
            "guests",
            "end-matching",
            "--filter",
            FILTER,
            "--yes",
            "-o",
            "json",
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert_eq!(output.stdout, b"");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("500"), "{stderr}");
    assert!(!stderr.contains("private-marker"));
}
