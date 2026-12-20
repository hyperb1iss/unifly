use predicates::str::contains;
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use super::{MOCK_SITE_ID, MOCK_WIFI_ID, mock_api_key_controller, mock_cmd, unifly_cmd};

#[tokio::test]
async fn wifi_delete_forwards_force_only_when_requested() {
    let server = mock_api_key_controller().await;
    let route = format!(
        "/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/wifi/broadcasts/{MOCK_WIFI_ID}"
    );
    Mock::given(method("DELETE"))
        .and(path(route))
        .respond_with(ResponseTemplate::new(200))
        .expect(2)
        .mount(&server)
        .await;
    for flags in [&[][..], &["--force"]] {
        mock_cmd(&server)
            .args(["wifi", "delete", MOCK_WIFI_ID, "--yes"])
            .args(flags)
            .assert()
            .success();
    }
    let requests = server.received_requests().await.expect("requests");
    let queries = requests
        .iter()
        .filter(|r| r.method == "DELETE")
        .map(|r| r.url.query())
        .collect::<Vec<_>>();
    assert_eq!(queries, [None, Some("force=true")]);
}

#[test]
fn network_json_cannot_hide_inline_changes() {
    for flags in [
        ["--name", "Guest"],
        ["--enabled", "false"],
        ["--vlan", "40"],
        ["--ipv6", "true"],
    ] {
        unifly_cmd()
            .args(["networks", "update", "Lab", "--from-file", "network.json"])
            .args(flags)
            .assert()
            .code(2)
            .stderr(contains("cannot be used with"));
    }
}

#[tokio::test]
async fn invalid_network_files_never_write() {
    let server = mock_api_key_controller().await;
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("network.json");
    for (json, hint) in [
        ("{}", "at least one change"),
        ("[]", "JSON object"),
        (r#"{"enabled":null}"#, "at least one change"),
        (r#"{"dhcp":{}}"#, "empty DHCP"),
        (r#"{"dhcp":{"dns_server":[]}}"#, "unknown field"),
        (r#"{"enabled":false,"vlan":20}"#, "unknown field"),
        (r#"{"vlan_id":4095}"#, "VLAN ID"),
    ] {
        std::fs::write(&file, json).expect("write JSON");
        mock_cmd(&server)
            .args(["networks", "update", "Lab", "-F"])
            .arg(&file)
            .assert()
            .code(2)
            .stderr(contains(hint));
    }
    let requests = server.received_requests().await.expect("requests");
    assert!(requests.iter().all(|r| r.method == "GET"));
}
