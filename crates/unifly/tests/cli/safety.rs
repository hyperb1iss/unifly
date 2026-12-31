//! Writes that must stop and ask, or stop and explain, before they reach a
//! controller.

use super::{MOCK_SITE_ID, mock_api_key_controller, mock_cmd};

use serde_json::{Value, json};
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, MockServer, ResponseTemplate};

const RECORD: &str = "00000000-0000-0000-0000-000000000042";
const MAC: &str = "aa:bb:cc:dd:ee:ff";

async fn assert_read_only(server: &MockServer) {
    for request in server.received_requests().await.expect("requests") {
        assert_eq!(request.method, "GET", "unexpected write to {}", request.url);
    }
}

/// Run `args` with nobody at the keyboard, and expect a refusal.
fn refused(server: &MockServer, args: &[&str]) -> (Option<i32>, String) {
    let output = mock_cmd(server).args(args).output().expect("unifly runs");
    let stderr = String::from_utf8_lossy(&output.stderr)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(!output.status.success(), "{args:?} went through: {stderr}");
    (output.status.code(), stderr)
}

fn payload(body: &Value) -> tempfile::NamedTempFile {
    let file = tempfile::NamedTempFile::new().expect("temp file");
    std::fs::write(file.path(), body.to_string()).expect("payload written");
    file
}

#[tokio::test]
async fn disruptive_commands_ask_before_they_run() {
    let server = mock_api_key_controller().await;
    Mock::given(method("GET"))
        .and(path(format!(
            "/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/devices"
        )))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "offset": 0, "limit": 200, "count": 1, "totalCount": 1,
            "data": [{
                "id": RECORD, "macAddress": MAC, "ipAddress": "192.0.2.10",
                "name": "sw-lab", "model": "USW-24", "state": "ONLINE", "supported": true,
                "firmwareVersion": "7.0.0", "firmwareUpdatable": true,
                "features": ["switching"], "interfaces": {},
            }],
        })))
        .with_priority(1)
        .mount(&server)
        .await;
    for args in [
        vec!["devices", "restart", MAC],
        vec!["wans", "update", RECORD, "--auto-dns"],
        vec!["wans", "routes", "delete", RECORD],
        vec!["traffic-rules", "delete", RECORD],
        vec!["traffic-rules", "groups", "delete", RECORD],
        vec!["traffic-rules", "objects", "delete", RECORD],
        vec!["dns", "content-filtering", "delete", RECORD],
        vec!["wans", "ddns", "delete", RECORD],
        vec![
            "devices",
            "radio",
            "set",
            MAC,
            "--band",
            "5",
            "--channel",
            "36",
        ],
        vec!["wifi", "ap-groups", "delete", RECORD],
        vec!["devices", "port-profiles", "delete", RECORD],
        vec!["devices", "port-cycle", MAC, "3"],
        vec!["devices", "upgrade", MAC],
        vec!["devices", "provision", MAC],
        vec!["vpn", "site-to-site", "delete", RECORD],
        vec!["vpn", "remote-access", "delete", RECORD],
        vec!["vpn", "clients", "delete", RECORD],
        vec!["vpn", "peers", "delete", RECORD, RECORD],
        vec!["vpn", "connections", "restart", RECORD],
    ] {
        let (code, stderr) = refused(&server, &args);
        assert_eq!(code, Some(2), "{args:?}: {stderr}");
        assert!(stderr.contains("--yes"), "{args:?}: {stderr}");
    }
    assert_read_only(&server).await;
}

#[tokio::test]
async fn a_masked_setting_is_never_written_back() {
    let server = mock_api_key_controller().await;
    Mock::given(method("GET"))
        .and(path_regex(
            "^/proxy/network/api/s/default/(get|rest)/setting",
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "meta": { "rc": "ok" },
            "data": [{ "_id": "s1", "key": "snmp", "enabled": true, "x_password": "live" }],
        })))
        .with_priority(1)
        .mount(&server)
        .await;
    let data = json!({ "x_password": "***", "enabled": true }).to_string();
    let args = ["settings", "set", "snmp", "--data", &data, "--yes"];
    let (_, stderr) = refused(&server, &args);
    assert!(stderr.contains("x_password"), "{stderr}");
    assert_read_only(&server).await;
}

#[tokio::test]
async fn a_masked_passphrase_never_reaches_an_ssid() {
    let server = mock_api_key_controller().await;
    let update = payload(&json!({ "passphrase": "***REDACTED***" }));
    let update = update.path().to_str().expect("utf-8 path");
    for args in [
        vec!["wifi", "update", RECORD, "-F", update],
        vec![
            "wifi",
            "create",
            "--name",
            "lab",
            "--security",
            "wpa2-personal",
            "--passphrase",
            "***REDACTED***",
            "--network",
            RECORD,
        ],
    ] {
        let (_, stderr) = refused(&server, &args);
        assert!(stderr.contains("passphrase"), "{args:?}: {stderr}");
        assert!(stderr.contains("placeholder"), "{args:?}: {stderr}");
    }
    assert_read_only(&server).await;
}

#[tokio::test]
async fn a_request_file_with_a_misspelled_key_is_refused_by_name() {
    let server = mock_api_key_controller().await;
    let file = payload(&json!({ "name": "lab", "typo_key": 30 }));
    let file = file.path().to_str().expect("utf-8 path");
    for group in [
        vec!["networks", "create"],
        vec!["wifi", "create"],
        vec!["dns", "create"],
        vec!["nat", "policies", "create"],
        vec!["traffic-lists", "create"],
        vec!["firewall", "zones", "create"],
    ] {
        let mut args = group.clone();
        args.extend(["-F", file]);
        let (_, stderr) = refused(&server, &args);
        assert!(stderr.contains("typo_key"), "{group:?}: {stderr}");
    }
    assert_read_only(&server).await;
}

#[tokio::test]
async fn firewall_zones_resolve_by_name() {
    let server = mock_api_key_controller().await;
    let (inside, outside) = (RECORD, "00000000-0000-0000-0000-000000000043");
    Mock::given(method("GET"))
        .and(path(format!(
            "/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/firewall/zones"
        )))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "offset": 0, "limit": 200, "count": 2, "totalCount": 2,
            "data": [
                { "id": inside, "name": "Internal", "networkIds": [], "metadata": {} },
                { "id": outside, "name": "External", "networkIds": [], "metadata": {} },
            ],
        })))
        .with_priority(1)
        .mount(&server)
        .await;
    let create = |destination: &str| {
        let mut command = mock_cmd(&server);
        command.args(["-o", "json", "firewall", "policies", "create", "--dry-run"]);
        command.args(["--name", "lab", "--action", "block"]);
        command.args(["--source-zone", "internal", "--dest-zone", destination]);
        command.output().expect("unifly runs")
    };

    let output = create("External");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let preview: Value =
        serde_json::from_slice(&output.stdout).unwrap_or_else(|_| panic!("no preview: {stderr}"));
    assert_eq!(preview["after"]["source"]["zoneId"], inside);
    assert_eq!(preview["after"]["destination"]["zoneId"], outside);

    let missing = create("Extrenal");
    assert_eq!(missing.status.code(), Some(4));
    let stderr = String::from_utf8_lossy(&missing.stderr);
    assert!(stderr.contains("firewall zones list"), "{stderr}");
    assert_read_only(&server).await;
}

#[test]
fn a_default_output_that_does_not_exist_is_named() {
    let home = tempfile::tempdir().expect("temp dir");
    super::unifly_cmd_in(home.path())
        .args(["config", "set", "controller", "https://192.0.2.1"])
        .assert()
        .success();
    let config = super::written_config(&home).replace("output = \"table\"", "output = \"jsn\"");
    assert!(config.contains("jsn"), "{config}");
    std::fs::write(super::config_file(&home), config).expect("config written");
    let output = super::unifly_cmd_in(home.path())
        .args(["devices", "list"])
        .output()
        .expect("unifly runs");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("defaults.output"), "{stderr}");
}

#[tokio::test]
async fn a_list_option_ahead_of_list_is_refused_not_dropped() {
    let server = mock_api_key_controller().await;
    for (inventory, route) in [
        ("servers", "vpn/servers"),
        ("tunnels", "vpn/site-to-site-tunnels"),
    ] {
        Mock::given(method("GET"))
            .and(path(format!(
                "/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/{route}"
            )))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "offset": 0, "limit": 200, "count": 0, "totalCount": 0, "data": [],
            })))
            .with_priority(1)
            .mount(&server)
            .await;
        let (code, stderr) = refused(&server, &["vpn", inventory, "--limit", "1", "list"]);
        assert_eq!(code, Some(2), "{inventory}: {stderr}");
        for accepted in [
            &["--limit", "1"][..],
            &["list", "--limit", "1"],
            &["-o", "json", "list"],
        ] {
            let mut command = mock_cmd(&server);
            command.args(["vpn", inventory]).args(accepted);
            command.assert().success();
        }
    }
}

/// Every write to `/dev/full` fails the way a full disk does.
#[cfg(target_os = "linux")]
#[test]
fn output_that_cannot_be_written_fails_the_command() {
    for args in [
        &["devices", "ports-export", "sw-core"][..],
        &["devices", "list"],
        &["devices", "list", "-o", "json"],
    ] {
        let full = std::fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .expect("/dev/full opens");
        let output = std::process::Command::new(assert_cmd::cargo::cargo_bin!("unifly"))
            .env("HOME", "/tmp/unifly-test-nonexistent")
            .env("XDG_CONFIG_HOME", "/tmp/unifly-test-nonexistent")
            .args(["--demo-fleet", "--demo-seed", "42"])
            .args(args)
            .stdout(full)
            .output()
            .expect("unifly runs");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{args:?}: {stderr}");
        assert!(stderr.contains("No space left"), "{args:?}: {stderr}");
    }
}

/// The change is made by the time its answer is printed, so a full disk
/// must not read as a failed write that is safe to send again. A query sent
/// by POST changed nothing, and losing its answer is a failure.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_write_whose_answer_cannot_be_printed_still_succeeds() {
    const GUEST: &str = "fcea2002-9b13-4eaa-88e5-146fd9db47fa";
    let server = mock_api_key_controller().await;
    for route in ["cmd/devmgr", "stat/stadpi"] {
        Mock::given(method("POST"))
            .and(path(format!("/proxy/network/api/s/default/{route}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "ok": true })))
            .expect(1)
            .mount(&server)
            .await;
    }
    Mock::given(method("DELETE"))
        .and(path(format!(
            "/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/hotspot/guests/{GUEST}"
        )))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "unauthorizedGuestDeviceCount": 1 })),
        )
        .expect(1)
        .mount(&server)
        .await;
    let full = || {
        std::fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .expect("/dev/full opens")
    };
    let raw = |route: &'static str| vec!["api", route, "-m", "post", "-d", "{}"];
    for (args, code) in [
        (raw("api/s/default/cmd/devmgr"), 0),
        (raw("api/s/default/stat/stadpi"), 1),
        (vec!["hotspot", "guests", "end", GUEST, "--yes"], 0),
    ] {
        let status = std::process::Command::new(assert_cmd::cargo::cargo_bin!("unifly"))
            .env("HOME", "/tmp/unifly-test-nonexistent")
            .env("XDG_CONFIG_HOME", "/tmp/unifly-test-nonexistent")
            .args(["--controller", &server.uri(), "--api-key", "key", "-vv"])
            .args(&args)
            .stdout(full())
            .stderr(full())
            .status()
            .expect("unifly runs");
        assert_eq!(status.code(), Some(code), "{args:?}");
    }
    server.verify().await;
}

#[cfg(target_os = "linux")]
#[test]
fn completions_stop_quietly_when_the_reader_does() {
    let (reader, writer) = std::io::pipe().expect("a pipe");
    drop(reader);
    let output = std::process::Command::new(assert_cmd::cargo::cargo_bin!("unifly"))
        .args(["completions", "bash"])
        .stdout(writer)
        .output()
        .expect("unifly runs");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
}

#[tokio::test]
async fn a_request_file_that_is_not_there_is_named() {
    let server = mock_api_key_controller().await;
    let (code, stderr) = refused(&server, &["networks", "create", "-F", "no-such-lab.json"]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("no-such-lab.json"), "{stderr}");
}

#[tokio::test]
async fn a_second_label_on_a_nat_rule_is_refused_not_dropped() {
    let server = mock_api_key_controller().await;
    let rule = payload(&json!({
        "name": "Web", "description": "Reverse proxy", "type": "destination",
        "translated_address": "10.0.10.50",
    }));
    let rule = rule.path().to_str().expect("utf-8 path");
    let (_, stderr) = refused(&server, &["nat", "policies", "create", "-F", rule]);
    assert!(stderr.contains("one label"), "{stderr}");
    let flags = [
        "nat",
        "policies",
        "create",
        "--type",
        "masquerade",
        "--name",
        "Web",
        "--description",
        "Reverse proxy",
    ];
    assert_eq!(refused(&server, &flags).0, Some(2));
    assert_read_only(&server).await;
}

#[test]
fn a_demo_fleet_nobody_asked_for_says_so() {
    let run = |args: &[&str], variable: bool| {
        let mut command = super::unifly_cmd();
        command.args(args).args(["devices", "list", "-o", "json"]);
        if variable {
            command.env("UNIFI_DEMO_FLEET", "1");
        }
        let output = command.output().expect("unifly runs");
        assert!(output.status.success());
        if !args.contains(&"--quiet") {
            serde_json::from_slice::<Value>(&output.stdout).expect("stdout stays JSON");
        }
        String::from_utf8_lossy(&output.stderr).into_owned()
    };
    assert!(run(&[], true).contains("synthetic data, not your network"));
    assert_eq!(run(&["--quiet"], true), "");
    assert_eq!(run(&["--demo-fleet"], false), "");
}
