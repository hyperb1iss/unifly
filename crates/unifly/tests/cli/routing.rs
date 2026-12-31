use predicates::str::contains;
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{MOCK_SITE_ID, mock_api_key_controller, mock_cmd};

const UUID: &str = "42a876ce-7554-4648-b425-b8cad63406a6";
const NETWORK: &str = "rest/networkconf";
const DDNS: &str = "rest/dynamicdns";
const ROUTE: &str = "rest/routing";

async fn serve(server: &MockServer, verb: &str, endpoint: &str, rows: Value) {
    Mock::given(method(verb))
        .and(path(format!("/proxy/network/api/s/default/{endpoint}")))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"meta":{"rc":"ok"},"data":rows})),
        )
        .with_priority(1)
        .mount(server)
        .await;
}

fn wan() -> Value {
    json!({"_id":"net1","purpose":"wan","wan_networkgroup":"WAN","wan_type":"pppoe",
        "name":"Internet 1","external_id":UUID,"wan_dns_preference":"auto",
        "wan_type_v6":"disabled","x_wan_password":"private-value","wan_username":"private-login"})
}

async fn inventory(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path(format!(
            "/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/wans"
        )))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "offset":0,"limit":200,"count":1,"totalCount":1,
            "data":[{"id":UUID,"name":"Internet 1"}]
        })))
        .with_priority(1)
        .mount(server)
        .await;
}

async fn writes(server: &MockServer) -> Vec<Value> {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.method != "GET")
        .map(|r| r.body_json().unwrap_or_default())
        .collect()
}

#[tokio::test]
async fn pppoe_uses_the_right_port_and_never_serializes_credentials() {
    let server = mock_api_key_controller().await;
    inventory(&server).await;
    serve(
        &server,
        "GET",
        NETWORK,
        json!([
            {"purpose":"corporate","name":"Internet 1","_id":"lan"},
            wan(),
            {"purpose":"wan","name":"Backup","wan_networkgroup":"WAN2","_id":"net2"}
        ]),
    )
    .await;
    serve(
        &server,
        "GET",
        "stat/device",
        json!([{"type":"uxg","state":1,"adopted":true,
        "wan1":{"networkgroup":"WAN2","ip":"198.51.100.1","up":true},
        "wan2":{"networkgroup":"WAN","up":true,"ip":"192.0.2.1","gateways":["192.0.2.254"],
            "nameservers":["192.0.2.53"],"secret":"private-runtime"}}]),
    )
    .await;
    for selector in [UUID, "net1", "Internet 1"] {
        let result = mock_cmd(&server)
            .args(["wans", "get", selector, "-o", "json"])
            .assert()
            .success();
        let output = result.get_output();
        assert!(!String::from_utf8_lossy(&output.stdout).contains("private-"));
        let row: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(row["id"], UUID);
        assert_eq!(row["session_id"], "net1");
        assert_eq!(row["wan_type"], "pppoe");
        assert_eq!(row["ip"], "192.0.2.1");
        assert_eq!(row["gateway"], "192.0.2.254");
        assert_eq!(row["dns"], json!(["192.0.2.53"]));
    }
    mock_cmd(&server)
        .args(["wans", "list", "-o", "plain"])
        .assert()
        .success()
        .stdout(format!("{UUID}\nnet2\n"));
}

#[tokio::test]
async fn integration_inventory_still_works_without_session_data() {
    let server = mock_api_key_controller().await;
    inventory(&server).await;
    mock_cmd(&server)
        .args(["wans", "get", "Internet 1", "-o", "plain"])
        .assert()
        .success()
        .stdout(format!("{UUID}\n"));
    mock_cmd(&server)
        .args(["wans", "update", UUID, "--yes", "--auto-dns"])
        .assert()
        .failure();
    assert_eq!(writes(&server).await, Vec::<Value>::new());
}

#[tokio::test]
async fn wan_updates_use_a_partial_session_put_and_check_the_readback() {
    let server = mock_api_key_controller().await;
    let patch = json!({"wan_dns_preference":"manual","wan_dns1":"192.0.2.53","wan_dns2":"",
        "wan_type_v6":"dhcpv6","wan_dhcpv6_pd_size":56,"wan_dhcpv6_pd_size_auto":false,
        "ipv6_wan_delegation_type":"pd"});
    let mut saved = wan();
    saved
        .as_object_mut()
        .unwrap()
        .extend(patch.as_object().unwrap().clone());
    serve(&server, "GET", NETWORK, json!([saved])).await;
    serve(&server, "PUT", "rest/networkconf/net1", json!([])).await;
    mock_cmd(&server)
        .args([
            "wans",
            "update",
            UUID,
            "--dns",
            "192.0.2.53",
            "--ipv6",
            "dhcpv6",
            "--pd-size",
            "56",
            "-y",
        ])
        .assert()
        .success();
    assert_eq!(writes(&server).await, [patch]);
    mock_cmd(&server)
        .args(["wans", "update", "net1", "--auto-dns", "-y"])
        .assert()
        .failure()
        .stderr(contains("wan_dns"));
}

#[tokio::test]
async fn malformed_targets_and_disruptive_writes_stop_before_mutation() {
    let server = mock_api_key_controller().await;
    serve(&server, "GET", NETWORK, json!([wan()])).await;
    for args in [
        vec![
            "update",
            "net1",
            "--dns",
            "192.0.2.1,192.0.2.2,192.0.2.3",
            "-y",
        ],
        vec!["update", "net1", "--dns", "192.0.2.1", "--auto-dns", "-y"],
        vec!["update", "net1", "--ipv6", "static", "-y"],
        vec!["update", "net1", "--pd-size", "64", "-y"],
        vec!["update", "net1", "--auto-dns"],
        vec!["routes", "delete", "../networkconf", "-y"],
        vec!["ddns", "delete", "a/b", "-y"],
        vec![
            "routes",
            "create",
            "--name",
            "remote",
            "--destination",
            "192.0.2.1/24",
            "--blackhole",
        ],
        vec![
            "routes",
            "update",
            "abc",
            "--blackhole",
            "--next-hop",
            "192.0.2.1",
        ],
        vec!["ddns", "update", "abc", "--password-env", "TEST_DDNS"],
    ] {
        mock_cmd(&server)
            .env("TEST_DDNS", "***REDACTED***")
            .arg("wans")
            .args(args)
            .assert()
            .failure();
    }
    assert_eq!(writes(&server).await, Vec::<Value>::new());
}

#[tokio::test]
async fn static_routes_use_classic_fields_and_exclude_other_types() {
    let server = mock_api_key_controller().await;
    let route = json!({"_id":"r1","type":"static-route","name":"remote","enabled":false,"gateway_type":"default",
        "static-route_type":"nexthop-route","static-route_network":"192.0.2.0/24","static-route_distance":1,
        "static-route_nexthop":"198.51.100.1"});
    serve(
        &server,
        "GET",
        ROUTE,
        json!([route,{"_id":"r2","type":"other","name":"remote"}]),
    )
    .await;
    serve(&server, "POST", ROUTE, json!([route])).await;
    serve(&server, "PUT", "rest/routing/r1", json!([])).await;
    mock_cmd(&server)
        .args([
            "wans",
            "routes",
            "create",
            "--name",
            "remote",
            "--destination",
            "192.0.2.0/24",
            "--next-hop",
            "198.51.100.1",
            "--enabled",
            "false",
            "-o",
            "plain",
        ])
        .assert()
        .success()
        .stdout("r1\n");
    mock_cmd(&server)
        .args(["wans", "routes", "get", "remote", "-o", "plain"])
        .assert()
        .success()
        .stdout("r1\n");
    mock_cmd(&server)
        .args(["wans", "routes", "update", "r1", "--enabled", "false"])
        .assert()
        .success();
    mock_cmd(&server)
        .args(["wans", "routes", "delete", "r2", "-y"])
        .assert()
        .failure();
    let mut body = route;
    body.as_object_mut().unwrap().remove("_id");
    assert_eq!(writes(&server).await, [body, json!({"enabled":false})]);
}

#[tokio::test]
async fn ddns_credentials_are_write_only_even_on_provider_error() {
    let server = mock_api_key_controller().await;
    let row = json!({"_id":"d1","host_name":"lab.invalid","interface":"wan","service":"noip",
        "login":"private-login","x_password":"private-token","server":"private-url","options":{"nested":"private-data"}});
    serve(&server, "GET", DDNS, json!([row])).await;
    serve(&server, "POST", DDNS, json!([row])).await;
    Mock::given(method("PUT"))
        .and(path("/proxy/network/api/s/default/rest/dynamicdns/d1"))
        .respond_with(ResponseTemplate::new(400).set_body_string("private-token"))
        .mount(&server)
        .await;
    for args in [
        vec![
            "create",
            "--hostname",
            "lab.invalid",
            "--interface",
            "wan",
            "--service",
            "noip",
            "--login-env",
            "TEST_DDNS_LOGIN",
            "--password-env",
            "TEST_DDNS_PASSWORD",
        ],
        vec!["list"],
        vec!["get", "lab.invalid"],
        vec!["update", "d1", "--service", "dyndns"],
        vec!["update", "d1", "--password-env", "TEST_DDNS_PASSWORD"],
    ] {
        let result = mock_cmd(&server)
            .env("TEST_DDNS_LOGIN", "private-login")
            .env("TEST_DDNS_PASSWORD", "private-token")
            .args(["wans", "ddns", "-o", "json"])
            .args(&args)
            .output()
            .unwrap();
        assert_eq!(result.status.success(), args[0] != "update");
        for bytes in [result.stdout, result.stderr] {
            assert!(!String::from_utf8_lossy(&bytes).contains("private-"));
        }
    }
    assert_eq!(
        writes(&server).await,
        [
            json!({"service":"noip","interface":"wan","host_name":"lab.invalid",
        "login":"private-login","x_password":"private-token"}),
            json!({"x_password":"private-token"})
        ]
    );
}

#[tokio::test]
async fn ddns_plaintext_success_body_cannot_echo_a_password() {
    let server = mock_api_key_controller().await;
    serve(
        &server,
        "GET",
        DDNS,
        json!([{"_id":"d1","host_name":"lab.invalid","interface":"wan","service":"noip"}]),
    )
    .await;
    Mock::given(method("PUT"))
        .and(path("/proxy/network/api/s/default/rest/dynamicdns/d1"))
        .and(wiremock::matchers::body_json(
            json!({"x_password":"private-token"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_string("invalid password private-token"))
        .expect(1)
        .mount(&server)
        .await;

    let result = mock_cmd(&server)
        .env("TEST_DDNS_PASSWORD", "private-token")
        .args([
            "wans",
            "ddns",
            "update",
            "d1",
            "--password-env",
            "TEST_DDNS_PASSWORD",
        ])
        .assert()
        .failure()
        .stdout("");
    let diagnostic = String::from_utf8_lossy(&result.get_output().stderr);
    assert!(!diagnostic.contains("private-token"));
    assert!(diagnostic.contains("unreadable response"));
}

#[tokio::test]
async fn failed_delete_readback_points_at_the_matching_inventory() {
    for (command, endpoint, row) in [
        (
            "routes",
            ROUTE,
            json!({"_id":"r1","name":"lab","type":"static-route"}),
        ),
        (
            "ddns",
            DDNS,
            json!({"_id":"r1","host_name":"lab.invalid","service":"noip","interface":"wan"}),
        ),
    ] {
        let server = mock_api_key_controller().await;
        let collection = format!("/proxy/network/api/s/default/{endpoint}");
        Mock::given(method("GET"))
            .and(path(&collection))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "meta":{"rc":"ok"},"data":[row]
            })))
            .with_priority(1)
            .up_to_n_times(1)
            .expect(1)
            .mount(&server)
            .await;
        serve(&server, "DELETE", &format!("{endpoint}/r1"), json!([])).await;
        Mock::given(method("GET"))
            .and(path(collection))
            .respond_with(ResponseTemplate::new(503).set_body_string("private-readback"))
            .with_priority(2)
            .expect(1)
            .mount(&server)
            .await;
        let result = mock_cmd(&server)
            .args(["wans", command, "delete", "r1", "--yes"])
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
            diagnostic.contains(&format!("unifly wans {command} list")),
            "{diagnostic}"
        );
        assert!(diagnostic.contains("before retrying"), "{diagnostic}");
        assert!(!diagnostic.contains("private-readback"));
        assert_eq!(writes(&server).await.len(), 1);
    }
}
