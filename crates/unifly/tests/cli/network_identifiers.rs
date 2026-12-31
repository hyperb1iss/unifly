use super::*;
use serde_json::{Value, json};
use wiremock::matchers::{body_partial_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const NETWORK_ID: &str = "00000000-0000-0000-0000-000000000010";

fn network(id: &str) -> Value {
    json!({"id": id, "name": "Guest", "enabled": true,
        "management": "UNMANAGED", "vlanId": 20, "metadata": {}})
}

async fn inventory(server: &MockServer, records: Vec<Value>) -> impl wiremock::Respond + use<> {
    let detail = records
        .first()
        .cloned()
        .unwrap_or_else(|| network(NETWORK_ID));
    Mock::given(method("GET"))
        .and(path(format!(
            "/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/networks"
        )))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "offset": 0, "limit": 200, "count": records.len(),
            "totalCount": records.len(), "data": records
        })))
        .with_priority(1)
        .mount(server)
        .await;
    let route = format!("/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/networks/{NETWORK_ID}");
    network_writes::editable_detail(server, &route, detail).await
}

#[tokio::test]
async fn network_updates_deletes_and_references_resolve_names_and_ids() {
    for identifier in ["gUeSt", NETWORK_ID] {
        for operation in ["update", "delete", "refs"] {
            let server = mock_api_key_controller().await;
            let put = inventory(&server, vec![network(NETWORK_ID)]).await;
            let route =
                format!("/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/networks/{NETWORK_ID}");
            match operation {
                "update" => Mock::given(method("PUT"))
                    .and(path(route))
                    .and(body_partial_json(json!({"name": "Visitors"})))
                    .respond_with(put),
                "delete" => Mock::given(method("DELETE"))
                    .and(path(route))
                    .respond_with(ResponseTemplate::new(204)),
                _ => Mock::given(method("GET"))
                    .and(path(format!("{route}/references")))
                    .respond_with(ResponseTemplate::new(200).set_body_json(json!({}))),
            }
            .expect(1)
            .with_priority(1)
            .mount(&server)
            .await;
            let mut command = mock_cmd(&server);
            command.args(["--yes", "networks", operation, identifier]);
            if operation == "update" {
                command.args(["--name", "Visitors"]);
            }
            command.assert().success();
            server.verify().await;
        }
    }
}

#[tokio::test]
async fn network_update_fails_when_only_the_put_response_has_the_new_name() {
    let server = mock_api_key_controller().await;
    inventory(&server, vec![network(NETWORK_ID)]).await;
    let mut accepted = network(NETWORK_ID);
    accepted["name"] = json!("Visitors");
    Mock::given(method("PUT"))
        .and(path(format!(
            "/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/networks/{NETWORK_ID}"
        )))
        .and(body_partial_json(json!({"name": "Visitors"})))
        .respond_with(ResponseTemplate::new(200).set_body_json(accepted))
        .expect(1)
        .mount(&server)
        .await;
    mock_cmd(&server)
        .env("NO_GRAPHICS", "1")
        .args(["networks", "update", "Guest", "--name", "Visitors"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("did not confirm name"));
    server.verify().await;
}

#[tokio::test]
async fn missing_or_ambiguous_networks_fail_before_confirmation_or_mutation() {
    for ambiguous in [false, true] {
        let server = mock_api_key_controller().await;
        let records = if ambiguous {
            vec![
                network(NETWORK_ID),
                network("00000000-0000-0000-0000-000000000011"),
            ]
        } else {
            vec![]
        };
        inventory(&server, records).await;
        for operation in ["update", "delete", "refs"] {
            let mut command = mock_cmd(&server);
            command.args(["networks", operation, "Guest"]);
            if operation == "update" {
                command.args(["--name", "Visitors"]);
            }
            let output = command.output().expect("CLI");
            assert!(!output.status.success());
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.contains("networks list"), "{stderr}");
            assert!(
                !stderr.contains("--yes"),
                "confirmation ran before resolution: {stderr}"
            );
        }
        let requests = server.received_requests().await.expect("requests");
        assert!(requests.iter().all(|request| request.method == "GET"));
    }
}

#[tokio::test]
async fn gateway_network_creation_without_dhcp_sends_null_configuration() {
    let server = mock_api_key_controller().await;
    Mock::given(method("POST"))
        .and(path(format!(
            "/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/networks"
        )))
        .and(body_partial_json(json!({"ipv4Configuration": {
            "hostIpAddress": "10.0.50.1", "prefixLength": 24, "dhcpConfiguration": null
        }})))
        .respond_with(ResponseTemplate::new(200).set_body_json(network(NETWORK_ID)))
        .expect(1)
        .mount(&server)
        .await;
    mock_cmd(&server)
        .args([
            "networks",
            "create",
            "--name",
            "Guest",
            "--management",
            "gateway",
            "--vlan",
            "20",
            "--ipv4-host",
            "10.0.50.1/24",
        ])
        .assert()
        .success();
    server.verify().await;
}

#[tokio::test]
async fn dhcp_options_without_an_enabled_server_fail_without_a_write() {
    let server = mock_api_key_controller().await;
    for (flag, value) in [
        ("--dhcp-start", "10.0.50.100"),
        ("--dhcp-stop", "10.0.50.200"),
        ("--dhcp-lease", "3600"),
        ("--dns", "1.1.1.1"),
    ] {
        mock_cmd(&server)
            .args([
                "networks",
                "create",
                "--name",
                "Guest",
                "--management",
                "gateway",
                "--ipv4-host",
                "10.0.50.1/24",
                flag,
                value,
            ])
            .assert()
            .failure()
            .stderr(predicate::str::contains("DHCP server settings require"));
    }
    let gateway = json!({
        "id": NETWORK_ID, "name": "Guest", "enabled": true,
        "management": "GATEWAY", "vlanId": 20, "metadata": {},
        "ipv4Configuration": {"hostIpAddress": "10.0.50.1", "prefixLength": 24}
    });
    inventory(&server, vec![gateway]).await;
    let input = tempfile::NamedTempFile::new().expect("input");
    std::fs::write(input.path(), r#"{"dhcp":{"dns_servers":["1.1.1.1"]}}"#).expect("write input");
    mock_cmd(&server)
        .args(["networks", "update", "Guest", "--from-file"])
        .arg(input.path())
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "editing DHCP server settings requires",
        ));
    let requests = server.received_requests().await.expect("requests");
    assert!(requests.iter().all(|request| request.method == "GET"));
}

#[tokio::test]
async fn switch_network_creation_sends_its_owner_and_valid_dhcp_configuration() {
    let server = mock_api_key_controller().await;
    let owner = "00000000-0000-0000-0000-000000000099";
    Mock::given(method("POST"))
        .and(path(format!(
            "/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/networks"
        )))
        .and(body_partial_json(json!({
            "management": "SWITCH", "deviceId": owner,
            "cellularBackupEnabled": false, "isolationEnabled": false,
            "ipv4Configuration": {"hostIpAddress": "10.0.50.1", "prefixLength": 24,
                "dhcpConfiguration": {"mode": "SERVER", "ipAddressRange": {
                    "start": "10.0.50.100", "stop": "10.0.50.200"
                }}}
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(network(NETWORK_ID)))
        .expect(1)
        .mount(&server)
        .await;
    mock_cmd(&server)
        .args([
            "networks",
            "create",
            "--name",
            "Guest",
            "--management",
            "switch",
            "--device-id",
            owner,
            "--vlan",
            "20",
            "--ipv4-host",
            "10.0.50.1/24",
            "--dhcp",
            "--dhcp-start",
            "10.0.50.100",
            "--dhcp-stop",
            "10.0.50.200",
        ])
        .assert()
        .success();
    let requests = server.received_requests().await.expect("requests");
    let request = requests
        .iter()
        .find(|request| request.method == "POST")
        .expect("create");
    let body: Value = request.body_json().expect("JSON");
    assert!(
        body["ipv4Configuration"]["dhcpConfiguration"]
            .get("pingConflictDetectionEnabled")
            .is_none()
    );
    server.verify().await;
}

#[tokio::test]
async fn network_update_flags_edit_only_requested_server_and_policy_fields() {
    let server = mock_api_key_controller().await;
    let mut gateway = network(NETWORK_ID);
    gateway["management"] = json!("GATEWAY");
    gateway["ipv4Configuration"] = json!({
        "hostIpAddress": "10.0.50.1", "prefixLength": 24, "autoScaleEnabled": false,
        "dhcpConfiguration": {
            "mode": "SERVER", "leaseTimeSeconds": 3600, "pingConflictDetectionEnabled": true,
            "ipAddressRange": {"start": "10.0.50.10", "stop": "10.0.50.80"},
            "dnsServerIpAddressesOverride": ["192.0.2.1"]
        }
    });
    let put = inventory(&server, vec![gateway.clone()]).await;
    Mock::given(method("PUT"))
        .and(path(format!(
            "/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/networks/{NETWORK_ID}"
        )))
        .respond_with(put)
        .expect(3)
        .mount(&server)
        .await;

    let zone = "00000000-0000-0000-0000-000000000044";
    for flags in [
        &[
            "--dhcp",
            "true",
            "--dhcp-start",
            "10.0.50.20",
            "--dhcp-stop",
            "10.0.50.90",
            "--dhcp-lease",
            "7200",
            "--dns",
            "192.0.2.2",
            "--dns",
            "192.0.2.3",
            "--isolated",
            "true",
            "--internet",
            "false",
            "--zone",
            zone,
        ][..],
        &["--clear-dns"],
        &["--dhcp", "false"],
    ] {
        mock_cmd(&server)
            .args(["networks", "update", "Guest"])
            .args(flags)
            .assert()
            .success();
    }
    let writes: Vec<Value> = server
        .received_requests()
        .await
        .expect("requests")
        .iter()
        .filter(|r| r.method == "PUT")
        .map(|r| r.body_json().expect("JSON"))
        .collect();
    let [edit, clear, off] = writes.as_slice() else {
        panic!("expected three PUTs")
    };
    assert_eq!(edit["isolationEnabled"], true);
    assert_eq!(edit["internetAccessEnabled"], false);
    assert_eq!(edit["zoneId"], zone);
    assert_eq!(
        edit["ipv4Configuration"]["dhcpConfiguration"],
        json!({
            "mode": "SERVER", "leaseTimeSeconds": 7200, "pingConflictDetectionEnabled": true,
            "ipAddressRange": {"start": "10.0.50.20", "stop": "10.0.50.90"},
            "dnsServerIpAddressesOverride": ["192.0.2.2", "192.0.2.3"]
        })
    );
    let mut auto = gateway["ipv4Configuration"].clone();
    auto["dhcpConfiguration"] = edit["ipv4Configuration"]["dhcpConfiguration"].clone();
    auto["dhcpConfiguration"]
        .as_object_mut()
        .expect("server")
        .remove("dnsServerIpAddressesOverride");
    assert_eq!(clear["ipv4Configuration"], auto);
    assert_eq!(
        off["ipv4Configuration"].get("dhcpConfiguration"),
        Some(&Value::Null)
    );
}

#[tokio::test]
async fn network_update_rejects_conflicts_and_inapplicable_settings_without_writing() {
    let server = mock_api_key_controller().await;
    let mut guest = network(NETWORK_ID);
    guest["management"] = json!("SWITCH");
    guest["ipv4Configuration"] = json!({"hostIpAddress": "10.0.50.1", "prefixLength": 24});
    inventory(&server, vec![guest]).await;
    for flags in [
        &["--dns", "192.0.2.1", "--clear-dns"][..],
        &["--clear-dns", "-F", "network.json"],
        &["--dhcp-lease", "600", "-F", "network.json"],
    ] {
        mock_cmd(&server)
            .args(["networks", "update", "Guest"])
            .args(flags)
            .assert()
            .code(2)
            .stderr(predicate::str::contains("cannot be used with"));
    }
    for (flag, value, hint) in [
        ("--dhcp-lease", "3600", "editing DHCP server settings"),
        ("--zone", NETWORK_ID, "zone"),
        ("--internet", "true", "internet access"),
    ] {
        mock_cmd(&server)
            .args(["networks", "update", "Guest", flag, value])
            .assert()
            .failure()
            .stderr(predicate::str::contains(hint));
    }
    let requests = server.received_requests().await.expect("requests");
    assert!(requests.iter().all(|r| r.method == "GET"));
}

#[tokio::test]
async fn network_update_preview_shows_omissions_and_matches_the_resolved_put() {
    let server = mock_api_key_controller().await;
    let mut gateway = network(NETWORK_ID);
    gateway["management"] = json!("GATEWAY");
    gateway["ipv4Configuration"] = json!({
        "hostIpAddress": "10.0.50.1", "prefixLength": 24,
        "dhcpConfiguration": {"mode":"SERVER","leaseTimeSeconds":3600,
            "ipAddressRange":{"start":"10.0.50.10","stop":"10.0.50.90"},
            "dnsServerIpAddressesOverride":["192.0.2.1"]}
    });
    gateway["ipv6Configuration"] = json!({"interfaceType":"STATIC"});
    gateway["options"] = json!([{"api_key":"do-not-show"}]);
    let put = inventory(&server, vec![gateway]).await;
    let args = [
        "networks",
        "update",
        "Guest",
        "--clear-dns",
        "--ipv6",
        "false",
        "--dhcp-lease",
        "7200",
    ];
    let output = mock_cmd(&server)
        .args(args)
        .args(["--dry-run", "-o", "json"])
        .assert()
        .success();
    let stdout = &output.get_output().stdout;
    assert!(!String::from_utf8_lossy(stdout).contains("do-not-show"));
    let preview: Value = serde_json::from_slice(stdout).expect("JSON preview");
    let before = &preview["before"];
    assert_eq!(before["ipv6Configuration"]["interfaceType"], "STATIC");
    assert!(
        before.get("id").is_none()
            && before.get("metadata").is_none()
            && before.get("default").is_none()
    );
    let mut expected = preview["after"].clone();
    assert!(expected.get("ipv6Configuration").is_none());
    let dhcp = &expected["ipv4Configuration"]["dhcpConfiguration"];
    assert_eq!(dhcp["leaseTimeSeconds"], 7200);
    assert!(dhcp.get("dnsServerIpAddressesOverride").is_none());
    mock_cmd(&server).args(args).args(["--dry-run","-o","plain"]).assert().success()
        .stdout("ipv4Configuration.dhcpConfiguration.dnsServerIpAddressesOverride\nipv4Configuration.dhcpConfiguration.leaseTimeSeconds\nipv6Configuration.interfaceType\n");
    assert!(
        server
            .received_requests()
            .await
            .expect("requests")
            .iter()
            .all(|r| r.method == "GET")
    );

    expected["options"][0]["api_key"] = json!("do-not-show");
    Mock::given(method("PUT"))
        .and(path(format!(
            "/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/networks/{NETWORK_ID}"
        )))
        .and(wiremock::matchers::body_json(expected))
        .respond_with(put)
        .expect(1)
        .mount(&server)
        .await;
    mock_cmd(&server).args(args).assert().success();
    server.verify().await;
}
