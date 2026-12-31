use predicates::prelude::*;
use serde_json::{Value, json};
use unifly::cli::args::DnsShieldPatch;
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{mock_api_key_controller, mock_cmd, unifly_cmd};

const SETTINGS: &str = "/proxy/network/api/s/default/rest/setting";

async fn section(server: &MockServer, key: &str, mut body: Value, first: bool) {
    body["key"] = json!(key);
    body["_id"] = json!("section-id");
    body["site_id"] = json!("site-id");
    let response = ResponseTemplate::new(200).set_body_json(json!({
        "meta": {"rc":"ok"}, "data":[body]
    }));
    Mock::given(method("GET"))
        .and(path(SETTINGS))
        .respond_with(response)
        .with_priority(if first { 1 } else { 2 })
        .up_to_n_times(1)
        .expect(1)
        .mount(server)
        .await;
}

async fn write(key: &str, before: Value, expected: Value, after: Value) -> MockServer {
    let server = mock_api_key_controller().await;
    section(&server, key, before, true).await;
    Mock::given(method("PUT"))
        .and(path(format!(
            "/proxy/network/api/s/default/set/setting/{key}"
        )))
        .and(body_json(expected))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "meta":{"rc":"ok"}, "data":[]
        })))
        .expect(1)
        .mount(&server)
        .await;
    section(&server, key, after, false).await;
    server
}

#[tokio::test]
async fn typed_settings_preserve_unrelated_fields_and_verify_each_write() {
    for (section, key, flags, before, expected) in [
        (
            "dns-shield",
            "doh",
            "--state manual --server cloudflare,google",
            json!({"state":"off"}),
            json!({"state":"manual","server_names":["cloudflare","google"]}),
        ),
        (
            "ips",
            "ips",
            "--mode ids --category emerging-dns --network lan --honeypot lan=192.168.1.3",
            json!({"utm_token":"hidden","ips_mode":"disabled"}),
            json!({"utm_token":"hidden","ips_mode":"ids","advanced_filtering_preference":"manual","enabled_categories":["emerging-dns"],"enabled_networks":["lan"],"honeypot_enabled":true,"honeypot":[{"network_id":"lan","ip_address":"192.168.1.3"}]}),
        ),
        (
            "ips-suppression",
            "ips_suppression",
            "--allow src:subnet:192.0.2.0/24 --allow both:ip:2001:db8::1",
            json!({"alerts":[]}),
            json!({"alerts":[],"whitelist":[{"direction":"src","mode":"subnet","value":"192.0.2.0/24"},{"direction":"both","mode":"ip","value":"2001:db8::1"}]}),
        ),
        (
            "geo",
            "usg_geo",
            "--countries ca,gb --direction ingress",
            json!({"ip_filtering":{"enabled":true,"action":"block","countries":"GB","other":1}}),
            json!({"ip_filtering":{"enabled":true,"action":"block","countries":"CA,GB","traffic_direction":"ingress","other":1}}),
        ),
        (
            "mdns",
            "mdns",
            "--mode custom --service apple_airPlay",
            json!({"custom_services":[]}),
            json!({"mode":"custom","predefined_services":[{"code":"apple_airPlay"}],"custom_services":[]}),
        ),
        (
            "syslog",
            "rsyslogd",
            "--this-controller false --ip 192.0.2.5 --port 514",
            json!({"enabled":true}),
            json!({"enabled":true,"this_controller":false,"ip":"192.0.2.5","port":"514"}),
        ),
        (
            "netflow",
            "netflow",
            "--enabled true --server 192.0.2.4 --network lan --flow-version 10 --sampling-rate 512",
            json!({"enabled":false,"port":2055}),
            json!({"enabled":true,"server":"192.0.2.4","port":2055,"network_ids":["lan"],"version":10,"sampling_rate":512}),
        ),
    ] {
        let server = write(key, before, expected.clone(), expected).await;
        mock_cmd(&server)
            .args(["settings", section, "set"])
            .args(flags.split_whitespace())
            .assert()
            .success()
            .stderr(predicate::str::contains("updated"));
    }
}

async fn expect_scope(server: &MockServer, code: u16) {
    let body = json!({"mdns_enabled_for":"some","mdns_enabled_for_network_ids":["lan"]});
    Mock::given(method("PUT"))
        .and(path(
            "/proxy/network/v2/api/site/default/global/config/network",
        ))
        .and(body_json(body.clone()))
        .respond_with(ResponseTemplate::new(code).set_body_json(body))
        .expect(1)
        .mount(server)
        .await;
}

#[tokio::test]
async fn failed_scope_after_service_update_reports_partial_success() {
    let before = json!({"enabled_for":"all","enabled_for_network_ids":[],"mode":"all"});
    let services = json!({"enabled_for":"all","enabled_for_network_ids":[],"mode":"custom","predefined_services":[{"code":"apple_airPlay"}]});
    let server = write("mdns", before, services.clone(), services).await;
    expect_scope(&server, 403).await;
    mock_cmd(&server)
        .args([
            "settings",
            "mdns",
            "set",
            "--enabled-for",
            "some",
            "--network",
            "lan",
            "--mode",
            "custom",
            "--service",
            "apple_airPlay",
        ])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("services were saved"));
}

#[tokio::test]
async fn partial_mdns_acceptance_fails_readback() {
    let before = json!({"enabled_for":"all","enabled_for_network_ids":[]});
    let server = mock_api_key_controller().await;
    section(&server, "mdns", before.clone(), true).await;
    expect_scope(&server, 200).await;
    section(&server, "mdns", before, false).await;
    mock_cmd(&server)
        .args([
            "settings",
            "mdns",
            "set",
            "--enabled-for",
            "some",
            "--network",
            "lan",
        ])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("enabled_for_network_ids"));
}

#[tokio::test]
async fn ips_tokens_and_private_resolver_stamps_are_hidden() {
    for (command, key, field, value) in [
        ("ips", "ips", "utm_token", json!("hidden-token")),
        (
            "dns-shield",
            "doh",
            "custom_servers",
            json!([{"server_name":"private","sdns_stamp":"sdns://hidden"}]),
        ),
    ] {
        let server = mock_api_key_controller().await;
        section(&server, key, json!({(field):value}), true).await;
        mock_cmd(&server)
            .args(["settings", command, "get", "-o", "json"])
            .assert()
            .success()
            .stdout(predicate::str::contains("hidden").not())
            .stdout(predicate::str::contains(key));
    }
}

#[tokio::test]
async fn file_inputs_validate_nested_lists_and_support_clearing() {
    for (command, key, patch) in [
        (
            "dns-shield",
            "doh",
            json!({"state":"custom","custom_servers":[{"server_name":"lab","sdns_stamp":"sdns://AgAAAAAAAAAAAAtleGFtcGxlLmNvbQovZG5zLXF1ZXJ5","enabled":true}]}),
        ),
        (
            "ips-suppression",
            "ips_suppression",
            json!({"whitelist":[],"alerts":[{"id":123,"gid":1,"type":"track","signature":"lab","tracking":[{"mode":"network","direction":"both","value":"lan"}]}]}),
        ),
    ] {
        let server = write(key, json!({}), patch.clone(), patch.clone()).await;
        let file = tempfile::NamedTempFile::new().expect("file");
        std::fs::write(file.path(), format!("// patch\n{patch}")).expect("write file");
        mock_cmd(&server)
            .args(["settings", command, "set", "-F"])
            .arg(file.path())
            .assert()
            .success()
            .stderr(predicate::str::contains("sdns://").not());
    }
}

#[tokio::test]
async fn clearing_custom_resolvers_requires_explicit_permission_on_the_command_line() {
    let before = json!({"state":"custom","custom_servers":[
        {"server_name":"lab","sdns_stamp":"sdns://private-stamp","enabled":true}
    ]});
    let clear = json!({"state":"off","custom_servers":[]});
    let file = tempfile::NamedTempFile::new().expect("file");
    std::fs::write(file.path(), clear.to_string()).expect("write file");
    let args = ["settings", "dns-shield", "set", "-F"];

    let refused = mock_api_key_controller().await;
    section(&refused, "doh", before.clone(), true).await;
    mock_cmd(&refused)
        .env("NO_GRAPHICS", "1")
        .args(args)
        .arg(file.path())
        .assert()
        .code(2)
        .stderr(predicate::str::contains("--allow-secret-removal"))
        .stderr(predicate::str::contains("private-stamp").not());
    assert!(
        refused
            .received_requests()
            .await
            .expect("requests")
            .iter()
            .all(|request| request.method == "GET")
    );

    let allowed = write("doh", before, clear.clone(), clear).await;
    mock_cmd(&allowed)
        .args(args)
        .arg(file.path())
        .arg("--allow-secret-removal")
        .assert()
        .success()
        .stderr(predicate::str::contains("updated"))
        .stderr(predicate::str::contains("private-stamp").not());
    allowed.verify().await;
}

#[test]
fn resolver_stamps_stay_out_of_debug_and_general_serialization() {
    let patch: DnsShieldPatch = serde_json::from_value(json!({"custom_servers":[
        {"server_name":"lab","sdns_stamp":"sdns://private-stamp","enabled":true}
    ]}))
    .expect("DNS Shield patch");
    assert!(!format!("{patch:?}").contains("private-stamp"));
    let serialized = serde_json::to_value(patch).expect("public fields");
    assert!(serialized["custom_servers"][0].get("sdns_stamp").is_none());
    assert!(serialized.get("allow_secret_removal").is_none());
}

#[test]
fn typed_secret_removal_is_only_available_for_dns_shield_files() {
    for args in [
        ["dns-shield", "set", "--state", "off"],
        ["dns-shield", "set", "--server", "cloudflare"],
        ["ips", "set", "-F", "patch.json"],
    ] {
        unifly_cmd()
            .arg("settings")
            .args(args)
            .arg("--allow-secret-removal")
            .assert()
            .code(2)
            .stderr(predicate::str::contains("--allow-secret-removal"));
    }
}

#[tokio::test]
async fn invalid_files_never_write_or_expose_values() {
    for (command, key, patch) in [
        (
            "dns-shield",
            "doh",
            json!({"state":"manual","server_names":[]}),
        ),
        (
            "dns-shield",
            "doh",
            json!({"state":"off","custom_servers":[],"allow_secret_removal":true}),
        ),
        (
            "dns-shield",
            "doh",
            json!({"state":"custom","custom_servers":[{"server_name":"lab","sdns_stamp":"hidden","enabled":true}]}),
        ),
        ("ips", "ips", json!({"ips_mode":"hidden"})),
        (
            "ips-suppression",
            "ips_suppression",
            json!({"alerts":[{"id":1,"type":"track","signature":"hidden","tracking":[]}]}),
        ),
        (
            "geo",
            "usg_geo",
            json!({"ip_filtering":{"countries":"U,1"}}),
        ),
        (
            "mdns",
            "mdns",
            json!({"enabled_for":"some","enabled_for_network_ids":[]}),
        ),
        ("syslog", "rsyslogd", json!({"port":"65536"})),
        ("netflow", "netflow", json!({"sampling_rate":1})),
        (
            "netflow",
            "netflow",
            json!({"enabled":false,"network_ids":null}),
        ),
        ("netflow", "netflow", json!({"unknown":"hidden"})),
    ] {
        let server = mock_api_key_controller().await;
        section(&server, key, json!({}), true).await;
        let file = tempfile::NamedTempFile::new().expect("file");
        std::fs::write(file.path(), patch.to_string()).expect("write file");
        mock_cmd(&server)
            .args(["settings", command, "set", "-F"])
            .arg(file.path())
            .assert()
            .code(2)
            .stderr(predicate::str::contains("hidden").not());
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
async fn ips_plaintext_rejection_cannot_echo_the_saved_token() {
    let server = mock_api_key_controller().await;
    section(
        &server,
        "ips",
        json!({"utm_token":"private-token","ips_mode":"disabled"}),
        true,
    )
    .await;
    Mock::given(method("PUT"))
        .and(path("/proxy/network/api/s/default/set/setting/ips"))
        .and(wiremock::matchers::body_partial_json(
            json!({"utm_token":"private-token"}),
        ))
        .respond_with(ResponseTemplate::new(400).set_body_string("invalid utm_token private-token"))
        .expect(1)
        .mount(&server)
        .await;
    mock_cmd(&server)
        .args(["settings", "ips", "set", "--mode", "ids"])
        .assert()
        .failure()
        .stdout("")
        .stderr(predicate::str::contains("private-token").not())
        .stderr(predicate::str::contains("controller rejected"));
}

#[tokio::test]
async fn dns_shield_session_rejection_cannot_echo_a_private_resolver_stamp() {
    let server = mock_api_key_controller().await;
    let custom = json!([{"server_name":"lab","sdns_stamp":"sdns://private-stamp","enabled":true}]);
    section(
        &server,
        "doh",
        json!({"custom_servers":custom,"state":"custom"}),
        true,
    )
    .await;
    Mock::given(method("PUT"))
        .and(path("/proxy/network/api/s/default/set/setting/doh"))
        .and(wiremock::matchers::body_partial_json(
            json!({"custom_servers":custom}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "meta":{"rc":"error","msg":"invalid sdns://private-stamp"}, "data":[]
        })))
        .expect(1)
        .mount(&server)
        .await;
    mock_cmd(&server)
        .args(["settings", "dns-shield", "set", "--state", "off"])
        .assert()
        .failure()
        .stdout("")
        .stderr(predicate::str::contains("private-stamp").not())
        .stderr(predicate::str::contains("controller rejected"));
}
