use super::{MOCK_SITE_ID, mock_api_key_controller, mock_cmd};
use serde_json::{Value, json};
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const ID: &str = "00000000-0000-0000-0000-000000000123";
const NETWORK: &str = "00000000-0000-0000-0000-000000000124";
const DEVICE: &str = "00000000-0000-0000-0000-000000000125";

fn endpoint() -> String {
    format!("/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/acl-rules")
}

fn record(mut body: Value) -> Value {
    body["id"] = json!(ID);
    body["metadata"] = json!({"origin":"USER_DEFINED"});
    body["index"] = json!(7);
    body
}

fn ipv4() -> Value {
    json!({
        "type":"IPV4","name":"Block DNS","action":"BLOCK","enabled":true,
        "sourceFilter":{"type":"NETWORKS","networkIds":[NETWORK]},
        "destinationFilter":{"type":"IP_ADDRESSES_OR_SUBNETS","ipAddressesOrSubnets":["10.0.0.0/24"],"portFilter":[53]},
        "protocolFilter":["TCP","UDP"],
        "enforcingDeviceFilter":{"type":"DEVICES","deviceIds":[DEVICE]}
    })
}

fn mac() -> Value {
    json!({
        "type":"MAC","name":"Printer","action":"ALLOW","enabled":true,
        "networkIdFilter": NETWORK,
        "sourceFilter":{"type":"MAC_ADDRESSES","macAddresses":["aa:bb:cc:00:11:22"]},
    })
}

fn command(server: &MockServer, args: &[&str]) -> assert_cmd::Command {
    let mut cmd = mock_cmd(server);
    cmd.args(["-o", "json", "acl"]).args(args);
    cmd
}

async fn assert_reads_only(server: &MockServer) {
    for request in server.received_requests().await.expect("requests") {
        assert_eq!(request.method, "GET", "unexpected write to {}", request.url);
    }
}

async fn exercise(args: &[&str], before: Option<Value>, expected: &Value) {
    let server = mock_api_key_controller().await;
    let (verb, route) = if let Some(body) = &before {
        let route = format!("{}/{ID}", endpoint());
        Mock::given(method("GET"))
            .and(path(&route))
            .respond_with(ResponseTemplate::new(200).set_body_json(record(body.clone())))
            .with_priority(1)
            .mount(&server)
            .await;
        ("PUT", route)
    } else {
        ("POST", endpoint())
    };
    let output = command(&server, args).arg("--dry-run").assert().success();
    let preview: Value = serde_json::from_slice(&output.get_output().stdout).expect("preview");
    assert_eq!(preview["before"], json!(before));
    assert_eq!(preview["after"], *expected);
    assert_reads_only(&server).await;
    Mock::given(method(verb))
        .and(path(route))
        .and(body_json(expected))
        .respond_with(ResponseTemplate::new(200).set_body_json(record(expected.clone())))
        .expect(1)
        .mount(&server)
        .await;
    command(&server, args).assert().success();
    server.verify().await;
}

#[tokio::test]
async fn create_flags_and_files_emit_typed_rules() {
    exercise(
        &[
            "create",
            "--name",
            "Block DNS",
            "--rule-type",
            "ipv4",
            "--action",
            "block",
            "--source-network",
            NETWORK,
            "--destination-ip",
            "10.0.0.0/24",
            "--destination-port",
            "53",
            "--protocol",
            "tcp,UDP",
            "--device",
            DEVICE,
        ],
        None,
        &ipv4(),
    )
    .await;
    exercise(
        &[
            "create",
            "--name",
            "Printer",
            "--rule-type",
            "mac",
            "--action",
            "allow",
            "--network",
            NETWORK,
            "--source-mac",
            "aa:bb:cc:00:11:22",
        ],
        None,
        &mac(),
    )
    .await;
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("acl.json");
    for expected in [ipv4(), mac()] {
        std::fs::write(&file, expected.to_string()).expect("file");
        exercise(
            &["create", "-F", file.to_str().expect("path")],
            None,
            &expected,
        )
        .await;
    }
}

#[tokio::test]
async fn editing_ports_keeps_the_current_address_filter_and_unknown_fields() {
    let mut before = ipv4();
    before["extension"] = json!("keep");
    before["destinationFilter"]["extension"] = json!(true);
    let mut after = before.clone();
    after["destinationFilter"]["portFilter"] = json!([80, 443]);
    after["protocolFilter"] = json!(["TCP"]);
    exercise(
        &[
            "update",
            ID,
            "--destination-port",
            "80,443",
            "--protocol",
            "TCP",
        ],
        Some(before),
        &after,
    )
    .await;
}

#[tokio::test]
async fn changing_a_selector_keeps_related_ports_and_removes_stale_addresses() {
    let mut before = ipv4();
    before["destinationFilter"]["extension"] = json!(42);
    let mut after = before.clone();
    after["destinationFilter"] = json!({
        "type":"NETWORKS", "networkIds":[NETWORK], "portFilter":[53], "extension":42
    });
    exercise(
        &["update", ID, "--destination-network", NETWORK],
        Some(before),
        &after,
    )
    .await;
}

#[tokio::test]
async fn replacing_mac_addresses_drops_the_old_prefix_but_retains_other_fields() {
    let mut after = mac();
    after["sourceFilter"]["extension"] = json!(true);
    let mut before = after.clone();
    before["sourceFilter"]["prefixLength"] = json!(24);
    after["sourceFilter"]["macAddresses"] = json!(["aa:bb:dd:00:11:33"]);
    exercise(
        &["update", ID, "--source-mac", "aa:bb:dd:00:11:33"],
        Some(before),
        &after,
    )
    .await;
}

#[tokio::test]
async fn file_edit_changes_mac_scope_and_enforcement() {
    let mut before = mac();
    before["sourceFilter"]["prefixLength"] = json!(24);
    let mut after = before.clone();
    after["sourceFilter"]["macAddresses"] = json!(["aa:bb:dd:00:11:33"]);
    after["sourceFilter"]["prefixLength"] = json!(36);
    after["enforcingDeviceFilter"] = json!({"type":"DEVICES","deviceIds":[DEVICE]});
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("edit.json");
    std::fs::write(
        &file,
        json!({
            "sourceFilter":after["sourceFilter"],
            "enforcingDeviceFilter":after["enforcingDeviceFilter"]
        })
        .to_string(),
    )
    .expect("file");
    exercise(
        &["update", ID, "-F", file.to_str().expect("path")],
        Some(before),
        &after,
    )
    .await;
}

#[tokio::test]
async fn invalid_scope_and_file_typos_never_write() {
    let server = mock_api_key_controller().await;
    for args in [
        &["--rule-type", "mac"][..],
        &["--rule-type", "ipv4", "--source-mac", "aa:bb:cc:00:11:22"],
        &["--rule-type", "ipv4", "--source-ip", "10.1.0.1/33"],
        &["--rule-type", "ipv4", "--protocol", "icmp"],
        &["--rule-type", "ipv4", "--source-port", "0"],
        &["--rule-type", "ipv4", "--destination-port", "443,443"],
        &[
            "--rule-type",
            "mac",
            "--network",
            NETWORK,
            "--protocol",
            "TCP",
        ],
    ] {
        command(&server, &["create", "--action", "allow", "--name", "bad"])
            .args(args)
            .assert()
            .failure();
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("bad.json");
    for change in [
        json!({"source_zone":"iot"}),
        json!({"protocolFitler":["TCP"]}),
        json!({"sourceFilter":null}),
        json!({"sourceFilter":{"type":"PORTS","portFilter":[443],"networkIds":[NETWORK]}}),
        json!({"sourceFilter":{"type":"NETWORKS","networkIds":[]}}),
        json!({"enforcingDeviceFilter":{"deviceIds":[DEVICE]}}),
    ] {
        let mut input = ipv4();
        input
            .as_object_mut()
            .expect("object")
            .extend(change.as_object().expect("change").clone());
        std::fs::write(&file, input.to_string()).expect("file");
        command(&server, &["create", "-F", file.to_str().expect("path")])
            .assert()
            .failure();
    }
    assert_reads_only(&server).await;
}

#[tokio::test]
async fn get_and_list_display_scope() {
    let server = mock_api_key_controller().await;
    Mock::given(method("GET"))
        .and(path(endpoint()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "offset":0,"limit":200,"count":2,"totalCount":2,"data":[record(ipv4()), record(mac())]
        })))
        .with_priority(1)
        .mount(&server)
        .await;
    let result = command(&server, &["get", "Block DNS"]).assert().success();
    let value: Value = serde_json::from_slice(&result.get_output().stdout).expect("get output");
    assert_eq!(value["destination_filter"], ipv4()["destinationFilter"]);
    assert_eq!(value["destination_summary"], "10.0.0.0/24 ports 53");
    assert_eq!(value["protocol_filter"], json!(["TCP", "UDP"]));
    let result = mock_cmd(&server).args(["acl", "list"]).assert().success();
    let table = String::from_utf8_lossy(&result.get_output().stdout);
    assert!(table.contains("10.0.0.0/24 ports 53"), "{table}");
    assert!(table.contains("aa:bb:cc:00:11:22"), "{table}");
    assert!(table.contains("TCP"), "{table}");
}

#[tokio::test]
async fn an_acl_order_the_controller_did_not_keep_is_a_failure() {
    const RULES: [&str; 2] = [
        "11111111-1111-4111-8111-111111111111",
        "22222222-2222-4222-8222-222222222222",
    ];
    for (kept, code) in [([RULES[0], RULES[1]], 0), ([RULES[1], RULES[0]], 1)] {
        let server = mock_api_key_controller().await;
        Mock::given(method("PUT"))
            .and(path(format!(
                "/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/acl-rules/ordering"
            )))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({ "orderedAclRuleIds": kept })),
            )
            .expect(1)
            .mount(&server)
            .await;
        mock_cmd(&server)
            .args(["acl", "reorder", "--set", &RULES.join(",")])
            .assert()
            .code(code);
        server.verify().await;
    }
}
