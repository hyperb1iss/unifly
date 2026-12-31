use super::{MOCK_SITE_ID, mock_api_key_controller, mock_cmd};

use serde_json::{Value, json};
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const POLICY_ID: &str = "00000000-0000-0000-0000-000000000020";

fn create<'a>(extra: &[&'a str]) -> Vec<&'a str> {
    let mut args = vec![
        "create",
        "--name=Guest",
        "--action=allow",
        "--source-zone",
        MOCK_SITE_ID,
        "--dest-zone",
        MOCK_SITE_ID,
    ];
    args.extend_from_slice(extra);
    args
}

fn policies() -> String {
    format!("/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/firewall/policies")
}

fn existing() -> Value {
    json!({
        "id": POLICY_ID, "name": "Restrict guest traffic", "enabled": true,
        "action": {"type": "BLOCK"}, "source": {"zoneId": MOCK_SITE_ID},
        "destination": {"zoneId": MOCK_SITE_ID}, "loggingEnabled": false,
        "ipProtocolScope": {"ipVersion": "IPV4", "protocolFilter": {
            "type": "NAMED_PROTOCOL", "protocol": {"name": "TCP"}, "matchOpposite": false
        }},
        "reportFlowEnabled": false, "connectionStateFilter": ["NEW"],
        "metadata": {"origin":"USER_DEFINED"}, "index": 10001
    })
}

async fn mount_policy(server: &MockServer, policy: Value) {
    Mock::given(method("GET"))
        .and(path(format!("{}/{POLICY_ID}", policies())))
        .respond_with(ResponseTemplate::new(200).set_body_json(policy))
        .with_priority(1)
        .mount(server)
        .await;
}

async fn assert_read_only(server: &MockServer) {
    for request in server.received_requests().await.expect("requests") {
        assert_eq!(request.method, "GET", "unexpected write to {}", request.url);
    }
}

fn command(server: &MockServer, args: &[&str]) -> assert_cmd::Command {
    let mut cmd = mock_cmd(server);
    cmd.args(["-o", "json", "firewall", "policies"]).args(args);
    cmd
}

async fn compare_preview(server: &MockServer, args: &[&str], verb: &str, route: String) -> Value {
    let result = command(server, args).arg("--dry-run").assert().success();
    let preview: Value = serde_json::from_slice(&result.get_output().stdout).expect("JSON preview");
    assert_read_only(server).await;
    Mock::given(method(verb))
        .and(path(route))
        .and(body_json(&preview["after"]))
        .respond_with(ResponseTemplate::new(200).set_body_json(existing()))
        .expect(1)
        .mount(server)
        .await;
    command(server, args).assert().success();
    server.verify().await;
    preview
}

#[tokio::test]
async fn preview_matches_post_and_merged_put_for_flags_and_files() {
    for file in [false, true] {
        let dir = tempfile::tempdir().expect("temporary directory");
        let input = dir.path().join("policy.json");
        let input_name = input.to_str().expect("path");
        let create = if file {
            let body = json!({
                "name":"Guest", "action":"Allow", "source_zone_id":MOCK_SITE_ID,
                "destination_zone_id":MOCK_SITE_ID, "dst_port":["443"],
                "ip_version":"IPV4_ONLY", "allow_return_traffic": true
            });
            std::fs::write(&input, body.to_string()).expect("create file");
            vec!["create", "-F", input_name]
        } else {
            create(&[
                "--dst-port=443",
                "--ip-version=IPV4",
                "--allow-return-traffic=true",
            ])
        };
        let server = mock_api_key_controller().await;
        let preview = compare_preview(&server, &create, "POST", policies()).await;
        assert!(preview["before"].is_null());
        let after = &preview["after"];
        assert_eq!(
            after["action"],
            json!({"type":"ALLOW", "allowReturnTraffic":true})
        );
        assert_eq!(after["ipProtocolScope"]["ipVersion"], "IPV4");
        assert_eq!(
            after["destination"]["trafficFilter"]["portFilter"]["items"][0]["value"],
            443
        );

        let update = if file {
            let body = json!({"reportFlowEnabled":true,"dst_port":["53"]});
            std::fs::write(&input, body.to_string()).expect("update file");
            vec!["update", POLICY_ID, "-F", input_name]
        } else {
            vec!["update", POLICY_ID, "--report-flow=true", "--dst-port=53"]
        };
        let server = mock_api_key_controller().await;
        mount_policy(&server, existing()).await;
        let preview = compare_preview(
            &server,
            &update,
            "PUT",
            format!("{}/{POLICY_ID}", policies()),
        )
        .await;
        let (before, after) = (&preview["before"], &preview["after"]);
        assert_eq!(before["reportFlowEnabled"], false);
        assert_eq!(after["reportFlowEnabled"], true);
        assert_eq!(
            after["destination"]["trafficFilter"]["portFilter"]["items"][0]["value"],
            53
        );
        for field in [
            "action",
            "ipProtocolScope",
            "source",
            "connectionStateFilter",
        ] {
            assert_eq!(before[field], existing()[field]);
            assert_eq!(after[field], existing()[field]);
        }
        for field in ["metadata", "index", "id"] {
            assert!(before.get(field).is_none());
        }
    }
}

#[tokio::test]
async fn preview_validates_inputs_and_existing_filters_before_writing() {
    let server = mock_api_key_controller().await;
    let mut row = existing();
    row["source"]["trafficFilter"] = json!({"type":"UNKNOWN_NEW_FILTER"});
    mount_policy(&server, row).await;
    for dry_run in [true, false] {
        for args in [
            vec!["update", POLICY_ID, "--report-flow", "true"],
            create(&["--dst-port=65536"]),
            create(&["--ip-version=IPV8"]),
        ] {
            let mut cmd = command(&server, &args);
            if dry_run {
                cmd.arg("--dry-run");
            }
            cmd.assert().failure();
        }
    }
    assert_read_only(&server).await;
}

#[tokio::test]
async fn preview_of_post_creation_ordering_never_runs_the_move() {
    let server = mock_api_key_controller().await;
    let out = command(&server, &create(&["--after-system", "--dry-run"]))
        .assert()
        .success();
    let preview: Value = serde_json::from_slice(&out.get_output().stdout).expect("JSON preview");
    assert_eq!(preview["after"]["name"], "Guest");
    assert!(String::from_utf8_lossy(&out.get_output().stderr).contains("after system-defined"));
    assert_read_only(&server).await;
}

#[tokio::test]
async fn file_inputs_cannot_silently_override_inline_filters() {
    let server = mock_api_key_controller().await;
    for args in [vec!["create"], vec!["update", POLICY_ID]] {
        command(&server, &args)
            .args(["--from-file=unused.json", "--dst-port=443", "--dry-run"])
            .assert()
            .failure()
            .code(2)
            .stderr(predicates::str::contains("cannot be used with"));
    }
    assert!(
        server
            .received_requests()
            .await
            .expect("requests")
            .is_empty()
    );
}

#[tokio::test]
async fn existing_block_policy_cannot_enable_return_traffic() {
    let server = mock_api_key_controller().await;
    mount_policy(&server, existing()).await;
    for dry_run in [true, false] {
        let mut cmd = command(
            &server,
            &["update", POLICY_ID, "--allow-return-traffic", "true"],
        );
        if dry_run {
            cmd.arg("--dry-run");
        }
        cmd.assert()
            .failure()
            .code(2)
            .stderr(predicates::str::contains("Allow actions"));
    }
    assert_read_only(&server).await;
}

#[tokio::test]
async fn misspelled_fields_cannot_remove_a_restriction_or_skip_an_edit() {
    let server = mock_api_key_controller().await;
    mount_policy(&server, existing()).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let file = dir.path().join("invalid.json");
    for args in [vec!["create"], vec!["update", POLICY_ID]] {
        for mut input in [
            json!({"dst_prot": ["443"]}),
            json!({"destination_filter": {
                "type": "ip_address", "addresses": ["10.0.0.8"], "prts": ["443"]
            }}),
            json!({"destination_filter": {"type": "port", "ports": {
                "type": "values", "items": ["443"], "match_oppsite": true
            }}}),
        ] {
            if args[0] == "create" {
                input["name"] = json!("Guest");
                input["action"] = json!("Allow");
                input["source_zone_id"] = json!(MOCK_SITE_ID);
                input["destination_zone_id"] = json!(MOCK_SITE_ID);
            }
            std::fs::write(&file, input.to_string()).expect("write invalid policy");
            for dry_run in [false, true] {
                let mut cmd = command(&server, &args);
                cmd.arg("--from-file").arg(&file);
                if dry_run {
                    cmd.arg("--dry-run");
                }
                cmd.assert().failure();
            }
        }
    }
    assert_read_only(&server).await;
}

fn restricted() -> Value {
    let mut row = existing();
    row["source"]["trafficFilter"] = json!({
        "type":"NETWORK", "networkFilter":{"networkIds":[MOCK_SITE_ID],"matchOpposite":true},
        "macAddressFilter":"aa:bb:cc:00:11:22"
    });
    row["destination"]["trafficFilter"] = json!({
        "type":"IP_ADDRESS", "ipAddressFilter":{"type":"IP_ADDRESSES",
            "items":[{"type":"IP_ADDRESS","value":"10.0.40.10"}],"matchOpposite":false},
        "portFilter":{"type":"PORTS","items":[{"type":"PORT_NUMBER","value":443}],"matchOpposite":false}
    });
    row
}

#[tokio::test]
async fn shorthand_keeps_the_other_restrictions_on_both_endpoints() {
    let row = restricted();
    let dir = tempfile::tempdir().expect("temporary directory");
    let input = dir.path().join("edit.json");
    let path = input.to_str().expect("path");
    for (body, flags) in [
        (
            json!({"src_port":["80"],"dst_port":["8443"]}),
            vec!["--src-port=80", "--dst-port=8443"],
        ),
        (
            json!({"dst_ip":["10.0.40.11"]}),
            vec!["--dst-ip=10.0.40.11"],
        ),
    ] {
        std::fs::write(&input, body.to_string()).expect("file");
        for edit in [flags, vec!["-F", path]] {
            let server = mock_api_key_controller().await;
            mount_policy(&server, row.clone()).await;
            let mut args = vec!["update", POLICY_ID];
            args.extend(edit);
            let preview =
                compare_preview(&server, &args, "PUT", format!("{}/{POLICY_ID}", policies())).await;
            let mut source = row["source"].clone();
            let mut dest = row["destination"].clone();
            if body.get("dst_ip").is_some() {
                dest["trafficFilter"]["ipAddressFilter"]["items"][0]["value"] = json!("10.0.40.11");
            } else {
                source["trafficFilter"]["portFilter"] = json!({"type":"PORTS","items":[{"type":"PORT_NUMBER","value":80}],"matchOpposite":false});
                dest["trafficFilter"]["portFilter"]["items"][0]["value"] = json!(8443);
            }
            assert_eq!(preview["after"]["source"], source);
            assert_eq!(preview["after"]["destination"], dest);
        }
    }
}

#[tokio::test]
async fn replacing_a_negated_match_requires_an_explicit_filter() {
    let server = mock_api_key_controller().await;
    mount_policy(&server, restricted()).await;
    for dry in [false, true] {
        let mut cmd = command(&server, &["update", POLICY_ID, "--src-ip=10.0.40.11"]);
        if dry {
            cmd.arg("--dry-run");
        }
        cmd.assert()
            .failure()
            .stderr(predicates::str::contains("source_filter"));
    }
    let dir = tempfile::tempdir().expect("temporary directory");
    let file = dir.path().join("replace.json");
    std::fs::write(
        &file,
        json!({"source_filter":{"type":"port","ports":["53"]},"dst_port":["8443"]}).to_string(),
    )
    .expect("file");
    let args = ["update", POLICY_ID, "-F", file.to_str().expect("path")];
    let preview =
        compare_preview(&server, &args, "PUT", format!("{}/{POLICY_ID}", policies())).await;
    assert_eq!(preview["after"]["source"]["trafficFilter"]["type"], "PORT");
    assert_eq!(
        preview["after"]["destination"]["trafficFilter"]["type"],
        "IP_ADDRESS"
    );
}

#[tokio::test]
async fn update_flags_change_action_and_labels_without_carrying_return_traffic() {
    for action in ["allow", "block", "reject"] {
        let server = mock_api_key_controller().await;
        let mut row = existing();
        row["action"] = json!({"type": "ALLOW", "allowReturnTraffic": true});
        mount_policy(&server, row).await;
        let args = [
            "update",
            POLICY_ID,
            "--action",
            action,
            "--name",
            "Guest DNS",
            "--description",
            "Guest policy",
            "--dst-port",
            "53",
        ];
        let preview =
            compare_preview(&server, &args, "PUT", format!("{}/{POLICY_ID}", policies())).await;
        let after = &preview["after"];
        assert_eq!(after["name"], "Guest DNS");
        assert_eq!(after["description"], "Guest policy");
        assert_eq!(after["action"]["type"], action.to_ascii_uppercase());
        assert_eq!(
            after["action"].get("allowReturnTraffic"),
            (action == "allow").then_some(&Value::Bool(true))
        );
        assert_eq!(
            after["destination"]["trafficFilter"]["portFilter"]["items"][0]["value"],
            53
        );
        assert_eq!(after["source"], existing()["source"]);
    }
}

#[test]
fn policy_update_does_not_ignore_flags_with_a_file() {
    for flag in ["--action=reject", "--name=DNS", "--description=DNS"] {
        super::unifly_cmd()
            .args([
                "firewall",
                "policies",
                "update",
                POLICY_ID,
                flag,
                "-F",
                "policy.json",
            ])
            .assert()
            .failure()
            .stderr(predicates::str::contains("cannot be used with"));
    }
}
