use serde_json::{Value, json};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{
    MOCK_API_KEY, MOCK_SITE_ID, combined_output, mock_api_key_controller, mock_cmd, unifly_cmd,
};

fn report(cmd: &mut assert_cmd::Command, expected_success: bool) -> Value {
    let output = cmd.args(["-o", "json"]).output().expect("run unifly");
    let text = combined_output(&output);
    assert_eq!(output.status.success(), expected_success, "{text}");
    assert!(!text.contains(MOCK_API_KEY), "{text}");
    assert!(!text.contains("sensitive"), "{text}");
    serde_json::from_slice(&output.stdout).expect("diagnostic JSON")
}

#[test]
fn no_config_suggests_both_setup_paths_and_returns_json() {
    let data = report(unifly_cmd().arg("doctor"), false);
    assert_eq!(data["status"], "failed");
    let hint = data["checks"][0]["message"].as_str().expect("setup hint");
    assert!(hint.contains("config init"));
    assert!(hint.contains("config cloud-setup"));
}

#[tokio::test]
async fn local_probes_only_site_and_health_with_no_writes() {
    let server = mock_api_key_controller().await;
    let data = report(
        mock_cmd(&server).args(["doctor", "--site", MOCK_SITE_ID]),
        true,
    );
    assert_eq!(data["status"], "ok");
    assert_eq!(data["site"], MOCK_SITE_ID);
    assert_eq!(data["timeout_secs"], 5);
    assert_eq!(data["tls"], "plain HTTP");
    assert_eq!(data["capabilities"]["integration"], true);
    assert_eq!(data["capabilities"]["session_http"], true);
    assert_eq!(data["capabilities"]["live_event_cookie"], false);
    assert!(data["capabilities"]["cloud_identity"].is_null());
    let requests = server.received_requests().await.expect("requests");
    assert!(requests.iter().all(|r| r.method == "GET"));
    let mut paths = requests.iter().map(|r| r.url.path()).collect::<Vec<_>>();
    paths.sort_unstable();
    assert_eq!(
        paths,
        [
            "/api/auth/login",
            "/api/login",
            "/proxy/network/api/s/default/stat/health",
            "/proxy/network/integration/v1/sites",
        ]
    );
}

#[tokio::test]
async fn denied_health_keeps_integration_usable_and_redacts_server_errors() {
    let server = mock_api_key_controller().await;
    Mock::given(method("GET"))
        .and(path("/proxy/network/api/s/default/stat/health"))
        .respond_with(ResponseTemplate::new(403).set_body_string("sensitive"))
        .mount(&server)
        .await;
    let data = report(mock_cmd(&server).arg("doctor"), true);
    assert_eq!(data["status"], "partial");
    assert_eq!(data["capabilities"]["integration"], true);
    assert_eq!(data["capabilities"]["session_http"], false);
}

#[tokio::test]
async fn wrong_site_returns_failure_without_printing_url_credentials() {
    let server = mock_api_key_controller().await;
    let url = server.uri().replace("http://", "http://user:sensitive@");
    let data = report(
        unifly_cmd().args([
            "-c",
            &url,
            "--api-key",
            MOCK_API_KEY,
            "--site",
            "missing",
            "doctor",
            "-vvv",
        ]),
        false,
    );
    assert_eq!(data["status"], "failed");
    assert_eq!(data["controller"], server.uri());
    assert!(
        data["checks"][0]["message"]
            .as_str()
            .expect("hint")
            .contains("--site"),
        "{data}"
    );
}

async fn cloud() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/whoami"))
        .and(header("X-API-KEY", MOCK_API_KEY))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {
                "key": {"id":"display-id","type":"ORG","secret":"sensitive","expiresAt":null},
                "grants": {"appScope":["network"],"hosts":{"wildcard":true,"count":0}},
                "reach": [
                    {"surface":"site-manager","allowed":true,"writes":false},
                    {"surface":"connector","allowed":true,"writes":true,"applications":["network"]},
                    {"surface":"mobility","allowed":false}
                ]
            }
        })))
        .mount(&server)
        .await;
    server
}

#[tokio::test]
async fn whoami_displays_access_without_discovery() {
    let server = cloud().await;
    let data = report(mock_cmd(&server).args(["cloud", "whoami"]), true);
    assert_eq!(data["key"]["id"], "display-id");
    assert_eq!(data["grants"]["appScope"], json!(["network"]));
    mock_cmd(&server)
        .args(["cloud", "whoami"])
        .assert()
        .success()
        .stdout(predicates::str::contains("read/write (network)"));
    assert_eq!(server.received_requests().await.expect("requests").len(), 2);
}

#[tokio::test]
async fn cloud_checks_both_identity_and_console() {
    let server = cloud().await;
    Mock::given(method("GET"))
        .and(path(
            "/v1/connector/consoles/lab/proxy/network/integration/v1/sites",
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "offset": 0, "limit": 50, "count": 1, "totalCount": 1,
            "data": [{"id": MOCK_SITE_ID, "internalReference":"default","name":"Default"}]
        })))
        .mount(&server)
        .await;
    let data = report(mock_cmd(&server).args(["--host-id", "lab", "doctor"]), true);
    assert_eq!(data["status"], "ok");
    assert_eq!(data["capabilities"]["cloud_identity"], true);
    assert_eq!(data["capabilities"]["integration"], true);
    assert!(data["capabilities"]["session_http"].is_null());
    let failed = report(
        mock_cmd(&server).args(["--host-id", "other", "doctor"]),
        false,
    );
    assert_eq!(failed["status"], "failed");
    assert_eq!(failed["capabilities"]["cloud_identity"], true);
}

#[tokio::test]
async fn saved_session_uses_fresh_credentials_and_keeps_profile_intact() {
    let server = mock_api_key_controller().await;
    Mock::given(method("POST"))
        .and(path("/api/auth/login"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("set-cookie", "TOKEN=sensitive; Path=/")
                .set_body_json(json!({})),
        )
        .expect(1)
        .mount(&server)
        .await;
    let home = tempfile::tempdir().expect("home");
    super::write_session_profile(home.path(), "lab", &server.uri());
    let original = super::written_config(&home);
    let data = report(
        super::unifly_cmd_in(home.path())
            .env("UNIFI_USERNAME", "sensitive-user")
            .env("UNIFI_PASSWORD", "sensitive-password")
            .args(["-p", "lab", "doctor", "-vvv"]),
        true,
    );
    assert_eq!(data["status"], "ok");
    assert_eq!(data["profile"], "lab");
    assert_eq!(data["auth_mode"], "session");
    assert_eq!(data["capabilities"]["live_event_cookie"], true);
    assert_eq!(data["capabilities"]["session_http"], true);
    assert_eq!(data["capabilities"]["integration"], false);
    assert_eq!(super::written_config(&home), original);
}

#[tokio::test]
async fn identity_failure_does_not_hide_a_working_cloud_connector() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/whoami"))
        .respond_with(ResponseTemplate::new(404).set_body_string("sensitive"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path(
            "/v1/connector/consoles/lab/proxy/network/integration/v1/sites",
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "offset": 0, "limit": 50, "count": 1, "totalCount": 1,
            "data": [{"id": MOCK_SITE_ID, "internalReference":"default","name":"Default"}]
        })))
        .mount(&server)
        .await;
    let data = report(mock_cmd(&server).args(["--host-id", "lab", "doctor"]), true);
    assert_eq!(data["status"], "partial");
    assert_eq!(data["capabilities"]["cloud_identity"], false);
    assert_eq!(data["capabilities"]["integration"], true);
    let failure = mock_cmd(&server)
        .args(["cloud", "whoami", "-vvv"])
        .output()
        .expect("whoami");
    assert!(!failure.status.success());
    assert!(!combined_output(&failure).contains("sensitive"));
}

#[test]
fn missing_session_credentials_suggest_session_setup_without_contacting_the_site() {
    let home = tempfile::tempdir().expect("home");
    super::write_session_profile(home.path(), "lab", "https://127.0.0.1:9");
    let data = report(
        super::unifly_cmd_in(home.path()).args(["-p", "lab", "doctor"]),
        false,
    );
    let hint = data["checks"][0]["message"].as_str().expect("hint");
    assert!(hint.contains("UNIFI_USERNAME"));
    assert!(!hint.contains("UNIFI_API_KEY"));
}
