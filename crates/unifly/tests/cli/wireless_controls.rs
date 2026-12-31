use predicates::str::contains;
use serde_json::{Value, json};
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{mock_api_key_controller, mock_cmd};

const GROUPS: &str = "/proxy/network/v2/api/site/default/apgroups";
const PROFILES: &str = "/proxy/network/api/s/default/rest/portconf";
const STAT: &str = "/proxy/network/api/s/default/stat/device";
const MAC: &str = "02:00:00:00:00:01";

fn envelope(data: Value) -> Value {
    let mut response = json!({"meta":{"rc":"ok"}});
    response["data"] = data;
    response
}

async fn once(server: &MockServer, verb: &str, route: &str, body: Option<Value>, result: Value) {
    let mut mock = Mock::given(method(verb)).and(path(route));
    if let Some(body) = body {
        mock = mock.and(body_json(body));
    }
    mock.respond_with(ResponseTemplate::new(200).set_body_json(result))
        .with_priority(1)
        .up_to_n_times(1)
        .expect(1)
        .mount(server)
        .await;
}

#[tokio::test]
async fn ap_groups_replace_members_and_preserve_the_name() {
    let server = mock_api_key_controller().await;
    let empty = json!({"_id":"g1","name":"North","device_macs":[]});
    let saved = json!({"_id":"g1","name":"North","device_macs":[MAC]});
    once(
        &server,
        "POST",
        GROUPS,
        Some(json!({"name":"North","device_macs":[]})),
        empty.clone(),
    )
    .await;
    once(&server, "GET", GROUPS, None, json!([empty])).await;
    mock_cmd(&server)
        .args([
            "wifi",
            "ap-groups",
            "create",
            "--name",
            "North",
            "-o",
            "plain",
        ])
        .assert()
        .success()
        .stdout("g1\n");

    once(&server, "GET", GROUPS, None, json!([empty])).await;
    once(
        &server,
        "PUT",
        &format!("{GROUPS}/g1"),
        Some(json!({"name":"North","device_macs":[MAC]})),
        saved.clone(),
    )
    .await;
    once(&server, "GET", GROUPS, None, json!([saved])).await;
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), r#"{"device_macs": ["0200.0000.0001"]}"#).unwrap();
    mock_cmd(&server)
        .args([
            "wifi",
            "ap-groups",
            "update",
            "north",
            "--yes",
            "-o",
            "json",
            "-F",
        ])
        .arg(file.path())
        .assert()
        .success()
        .stdout(contains(MAC));

    once(&server, "GET", GROUPS, None, json!([saved])).await;
    once(
        &server,
        "DELETE",
        &format!("{GROUPS}/g1"),
        None,
        Value::Null,
    )
    .await;
    once(&server, "GET", GROUPS, None, json!([])).await;
    mock_cmd(&server)
        .args(["wifi", "ap-groups", "delete", "North", "--yes"])
        .assert()
        .success();
}

#[tokio::test]
async fn invalid_or_ignored_membership_changes_fail() {
    let server = mock_api_key_controller().await;
    for members in ["bad-mac", "020000000001,02:00:00:00:00:01"] {
        mock_cmd(&server)
            .args([
                "wifi",
                "ap-groups",
                "create",
                "--name",
                "North",
                "--device-macs",
                members,
            ])
            .assert()
            .failure();
    }
    let empty = json!({"_id":"g1","name":"North","device_macs":[]});
    once(&server, "GET", GROUPS, None, json!([empty])).await;
    once(
        &server,
        "PUT",
        &format!("{GROUPS}/g1"),
        Some(json!({"name":"North","device_macs":[MAC]})),
        empty.clone(),
    )
    .await;
    once(&server, "GET", GROUPS, None, json!([empty])).await;
    mock_cmd(&server)
        .args([
            "wifi",
            "ap-groups",
            "update",
            "North",
            "--device-macs",
            MAC,
            "--yes",
        ])
        .assert()
        .failure()
        .stderr(contains("membership"));
}

fn radio_data(rows: &Value) -> Value {
    envelope(json!([
        {"_id":"other","mac":"02:00:00:00:00:02","radio_table":[{"radio":"na"}]},
        {"_id":"ap","mac":MAC,"radio_table":rows,"x_secret":"private data"}
    ]))
}

async fn stat(server: &MockServer, rows: &Value) {
    once(
        server,
        "POST",
        STAT,
        Some(json!({"macs":[MAC]})),
        radio_data(rows),
    )
    .await;
}

#[tokio::test]
async fn one_band_changes_without_leaking_or_replacing_other_device_fields() {
    let server = mock_api_key_controller().await;
    let rows = json!([{"radio":"ng","channel":"auto","ht":"20"},{"radio":"na","channel":"auto","ht":"40","min_rssi":-72},{"radio":"6e","ht":"160"}]);
    let mut saved = rows.clone();
    saved[1] = json!({"radio":"na","channel":"36","ht":"80","tx_power_mode":"custom","tx_power":16,"min_rssi":-72});
    stat(&server, &rows).await;
    once(
        &server,
        "PUT",
        "/proxy/network/api/s/default/rest/device/ap",
        Some(json!({"radio_table":saved})),
        envelope(json!([])),
    )
    .await;
    stat(&server, &saved).await;
    let out = mock_cmd(&server)
        .args([
            "devices",
            "radio",
            "set",
            MAC,
            "--band",
            "5",
            "--width",
            "80",
            "--channel",
            "36",
            "--power",
            "16",
            "--yes",
            "-o",
            "json",
        ])
        .assert()
        .success();
    assert_eq!(
        serde_json::from_slice::<Value>(&out.get_output().stdout).unwrap(),
        json!([saved[1]])
    );
    for (band, index) in [("2.4", 0), ("5", 1), ("6", 2)] {
        stat(&server, &saved).await;
        let out = mock_cmd(&server)
            .args(["devices", "radio", "get", MAC, "--band", band, "-o", "json"])
            .assert()
            .success();
        assert_eq!(
            serde_json::from_slice::<Value>(&out.get_output().stdout).unwrap(),
            json!([saved[index]])
        );
    }
}

#[tokio::test]
async fn ambiguous_and_unsupported_radios_fail_before_writing() {
    let server = mock_api_key_controller().await;
    for rows in [
        json!([{"radio":"na"},{"radio":"na"}]),
        json!([{"radio":"ng"}]),
        json!([{"radio":"na","max_txpower":15}]),
    ] {
        stat(&server, &rows).await;
        mock_cmd(&server)
            .args([
                "devices", "radio", "set", MAC, "--band", "5", "--power", "16", "--yes",
            ])
            .assert()
            .failure();
    }
    assert!(
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(|r| r.method != "PUT")
    );
}

#[tokio::test]
async fn radio_files_check_readback_even_when_put_succeeds() {
    let server = mock_api_key_controller().await;
    let rows = json!([{"radio":"6e","ht":"80"}]);
    stat(&server, &rows).await;
    once(
        &server,
        "PUT",
        "/proxy/network/api/s/default/rest/device/ap",
        Some(json!({"radio_table":[{"radio":"6e","ht":"160"}]})),
        envelope(json!([])),
    )
    .await;
    stat(&server, &rows).await;
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), r#"{"band":"6","width":160}"#).unwrap();
    mock_cmd(&server)
        .args(["devices", "radio", "set", MAC, "--yes", "-F"])
        .arg(file.path())
        .assert()
        .failure()
        .stderr(contains("confirm the 6 GHz settings"));
}

#[tokio::test]
async fn profile_flags_address_the_classic_endpoint_and_verify_the_tag_policy() {
    let server = mock_api_key_controller().await;
    let saved = envelope(
        json!([{"_id":"p1","name":"Desk","tagged_vlan_mgmt":"block_all","poe_mode":"off","x_secret":"private data"}]),
    );
    once(
        &server,
        "POST",
        PROFILES,
        Some(json!({"name":"Desk","tagged_vlan_mgmt":"block_all","poe_mode":"off"})),
        saved.clone(),
    )
    .await;
    once(&server, "GET", PROFILES, None, saved.clone()).await;
    mock_cmd(&server)
        .args([
            "devices",
            "port-profiles",
            "create",
            "--name",
            "Desk",
            "--mode",
            "access",
            "--poe",
            "off",
            "-o",
            "plain",
        ])
        .assert()
        .success()
        .stdout("p1\n");

    once(&server, "GET", PROFILES, None, saved.clone()).await;
    let out = mock_cmd(&server)
        .args(["devices", "port-profiles", "get", "desk", "-o", "json"])
        .assert()
        .success();
    let row: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(row["x_secret"], "***REDACTED***");

    once(&server, "GET", PROFILES, None, saved.clone()).await;
    once(
        &server,
        "PUT",
        &format!("{PROFILES}/p1"),
        Some(json!({"tagged_vlan_mgmt":"auto"})),
        envelope(json!([])),
    )
    .await;
    once(&server, "GET", PROFILES, None, saved.clone()).await;
    mock_cmd(&server)
        .args([
            "devices",
            "port-profiles",
            "update",
            "Desk",
            "--mode",
            "trunk",
            "--yes",
        ])
        .assert()
        .failure()
        .stderr(contains("tagged_vlan_mgmt"));

    once(&server, "GET", PROFILES, None, saved).await;
    once(
        &server,
        "DELETE",
        &format!("{PROFILES}/p1"),
        None,
        envelope(json!([])),
    )
    .await;
    once(&server, "GET", PROFILES, None, envelope(json!([]))).await;
    mock_cmd(&server)
        .args(["devices", "port-profiles", "delete", "Desk", "--yes"])
        .assert()
        .success();
}

#[tokio::test]
async fn profile_files_reject_mistakes_and_do_not_silently_broaden_vlan_access() {
    let server = mock_api_key_controller().await;
    let file = tempfile::NamedTempFile::new().unwrap();
    for patch in [
        json!({"name":"Desk","tagged_vlan_mgmt":"custom"}),
        json!({"name":"Desk","tagged_networkconf_ids":["v1"]}),
        json!({"name":"Desk","tagged_vlan_mgmt":"custom","tagged_networkconf_ids":["v1","v1"]}),
        json!({"name":"Desk","native_networkconf_id":"v1","tagged_vlan_mgmt":"custom","tagged_networkconf_ids":["v1"]}),
        json!({"name":"Desk","forward":"native"}),
        json!({"name":"Desk","_id":"other"}),
    ] {
        std::fs::write(file.path(), patch.to_string()).unwrap();
        mock_cmd(&server)
            .args(["devices", "port-profiles", "create", "-F"])
            .arg(file.path())
            .assert()
            .failure();
    }
    assert!(
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(|r| r.method == "GET")
    );
}

#[tokio::test]
async fn named_tagged_vlans_replace_the_allow_list_and_accept_reordered_results() {
    let server = mock_api_key_controller().await;
    Mock::given(method("GET"))
        .and(path("/proxy/network/api/s/default/rest/networkconf"))
        .respond_with(ResponseTemplate::new(200).set_body_json(envelope(json!([
            {"_id":"voice-id","name":"Voice"},{"_id":"guest-id","name":"Guest"}
        ]))))
        .with_priority(1)
        .mount(&server)
        .await;
    let saved = envelope(
        json!([{"_id":"p1","name":"Desk","tagged_vlan_mgmt":"custom","tagged_networkconf_ids":["guest-id","voice-id"]}]),
    );
    once(&server,"POST",PROFILES,Some(json!({"name":"Desk","tagged_vlan_mgmt":"custom","tagged_networkconf_ids":["voice-id","guest-id"]})),saved.clone()).await;
    once(&server, "GET", PROFILES, None, saved).await;
    mock_cmd(&server)
        .args([
            "devices",
            "port-profiles",
            "create",
            "--name",
            "Desk",
            "--tagged-vlans",
            "Voice,Guest",
            "-o",
            "plain",
        ])
        .assert()
        .success()
        .stdout("p1\n");
}

#[tokio::test]
async fn a_profile_patch_cannot_overlap_an_unchanged_vlan() {
    let server = mock_api_key_controller().await;
    let saved = envelope(
        json!([{"_id":"p1","name":"Desk","native_networkconf_id":"v1",
        "tagged_vlan_mgmt":"custom","tagged_networkconf_ids":["v2"]}]),
    );
    let file = tempfile::NamedTempFile::new().unwrap();
    for patch in [
        json!({"native_networkconf_id":"v2"}),
        json!({"tagged_vlan_mgmt":"custom","tagged_networkconf_ids":["v1"]}),
    ] {
        once(&server, "GET", PROFILES, None, saved.clone()).await;
        std::fs::write(file.path(), patch.to_string()).unwrap();
        mock_cmd(&server)
            .args(["devices", "port-profiles", "update", "Desk", "-y", "-F"])
            .arg(file.path())
            .assert()
            .failure()
            .stderr(contains("native VLAN"));
    }
    assert!(
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(|r| r.method == "GET")
    );
}

#[tokio::test]
async fn profile_create_with_unavailable_readback_warns_before_retrying() {
    let server = mock_api_key_controller().await;
    once(
        &server,
        "POST",
        PROFILES,
        Some(json!({"name":"Desk"})),
        envelope(json!([{"_id":"p1","name":"Desk"}])),
    )
    .await;
    Mock::given(method("GET"))
        .and(path(PROFILES))
        .respond_with(ResponseTemplate::new(503).set_body_string("private-readback"))
        .with_priority(1)
        .expect(1)
        .mount(&server)
        .await;
    let result = mock_cmd(&server)
        .args(["devices", "port-profiles", "create", "--name", "Desk"])
        .assert()
        .failure()
        .stdout("");
    let diagnostic = String::from_utf8_lossy(&result.get_output().stderr)
        .replace('│', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        diagnostic.contains("controller accepted the write"),
        "{diagnostic}"
    );
    assert!(
        diagnostic.contains("unifly devices port-profiles list"),
        "{diagnostic}"
    );
    assert!(
        diagnostic.contains("same profile, controller and site"),
        "{diagnostic}"
    );
    assert!(diagnostic.contains("before retrying"), "{diagnostic}");
    assert!(!diagnostic.contains("private-readback"));
    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.iter().filter(|r| r.method == "POST").count(), 1);
}

#[tokio::test]
async fn missing_radio_after_an_accepted_update_is_unverified() {
    let server = mock_api_key_controller().await;
    stat(&server, &json!([{"radio":"na","channel":"auto"}])).await;
    once(
        &server,
        "PUT",
        "/proxy/network/api/s/default/rest/device/ap",
        Some(json!({"radio_table":[{"radio":"na","channel":"36"}]})),
        envelope(json!([])),
    )
    .await;
    stat(&server, &json!([{"radio":"ng","channel":"auto"}])).await;
    mock_cmd(&server)
        .args([
            "devices",
            "radio",
            "set",
            MAC,
            "--band",
            "5",
            "--channel",
            "36",
            "--yes",
        ])
        .assert()
        .failure()
        .stdout("")
        .stderr(contains("accepted the write"))
        .stderr(contains(MAC));
}
