use super::*;

use unifly_api::{Command, CommandResult};

fn request<T: serde::de::DeserializeOwned>(body: serde_json::Value) -> T {
    serde_json::from_value(body).expect("a request")
}

/// One create of every kind.
fn creates() -> Vec<Command> {
    let zone = "2d5a3f0e-6a3b-4f4e-9f0c-0f6f5f1f7a01";
    vec![
        Command::CreateNetwork(request(json!({
            "name": "Studio", "vlan_id": 30, "management": "Unmanaged",
            "dhcp_enabled": false, "enabled": true,
            "isolation_enabled": false, "internet_access_enabled": true,
        }))),
        Command::CreateWifiBroadcast(request(json!({
            "name": "Studio", "ssid": "Studio", "security_mode": "Open",
            "enabled": true, "hide_ssid": false, "band_steering": false,
        }))),
        Command::CreateFirewallPolicy(request(json!({
            "name": "Block cameras", "action": "Block", "enabled": true,
            "source_zone_id": zone, "destination_zone_id": zone, "logging_enabled": false,
        }))),
        Command::CreateFirewallZone(request(json!({ "name": "Studio", "network_ids": [] }))),
        Command::CreateAclRule(request(json!({
            "name": "Cameras", "rule_type": "Ipv4", "action": "Block", "enabled": true,
        }))),
        Command::CreateDnsPolicy(request(json!({
            "name": "printer.example.net", "policy_type": "A", "enabled": true,
            "domain": "printer.example.net", "value": "10.0.1.42", "ttl_seconds": 300,
        }))),
        Command::CreateTrafficMatchingList(request(json!({
            "name": "Web", "list_type": "PORTS", "entries": ["443"],
        }))),
        Command::CreateVouchers(request(json!({ "count": 2, "name": "Crew day pass" }))),
        Command::CreateNatPolicy(request(json!({
            "name": "Web", "nat_type": "masquerade", "enabled": true,
        }))),
        Command::CreateFirewallGroup(request(json!({
            "name": "Web", "group_type": "port-group", "group_members": ["443"],
        }))),
        Command::CreateVpnClientProfile(request(json!({
            "name": "Office", "vpn_type": "wireguard-client", "purpose": "vpn-client",
        }))),
    ]
}

/// The controller took the request, so an error would have the caller send
/// it again. A refusal and a login page are errors: nothing was created.
#[tokio::test]
async fn a_create_with_an_unreadable_answer_is_not_a_failure() {
    let json_answer = |status, body| ResponseTemplate::new(status).set_body_json(body);
    let answers = [
        (
            "another shape",
            json_answer(201, json!({ "data": 7 })),
            true,
        ),
        ("nothing", ResponseTemplate::new(201), true),
        (
            "a login page",
            ResponseTemplate::new(200).set_body_string("<!doctype html><title>UniFi OS</title>"),
            false,
        ),
        (
            "a refusal",
            json_answer(400, json!({ "statusCode": 400, "message": "no" })),
            false,
        ),
        (
            "a wrapped refusal with a success status",
            json_answer(200, json!({ "error": { "code": 400, "message": "no" } })),
            false,
        ),
    ];
    for (what, answer, accepted) in answers {
        let server = MockServer::start().await;
        mock_api_key_with_legacy(&server).await;
        Mock::given(method("POST"))
            .respond_with(answer)
            .mount(&server)
            .await;
        let controller = Controller::new(base_config(
            Url::parse(&server.uri()).unwrap(),
            AuthCredentials::ApiKey(secret("the-key")),
            LEGACY_SITE_NAME,
            false,
        ));
        controller.connect_lightweight().await.unwrap();

        for create in creates() {
            let name = format!("{create:?}");
            let result = controller.execute(create).await;
            let as_expected = if accepted {
                matches!(result, Ok(CommandResult::Ok))
            } else {
                result.is_err()
            };
            assert!(as_expected, "{what} to {name}: {result:?}");
        }
        controller.disconnect().await;
    }
}

/// Each API has a refusal of its own that comes with HTTP 200 and lacks
/// what a success has.
#[tokio::test]
async fn a_refusal_with_a_success_status_is_not_a_create() {
    for (answer, integration) in [
        (
            json!({ "meta": { "rc": "error", "msg": "api.err.InvalidObject" } }),
            false,
        ),
        (
            json!({ "statusCode": 400, "code": "api.invalid", "message": "api.err.InvalidObject" }),
            true,
        ),
        // The same two with what must not hide them, and with no status.
        (
            json!({
                "meta": { "rc": "error", "msg": "api.err.InvalidObject" },
                "error": "denied", "data": [],
            }),
            false,
        ),
        (
            json!({
                "statusName": "BAD_REQUEST", "code": "api.invalid",
                "message": "api.err.InvalidObject",
            }),
            true,
        ),
    ] {
        let server = MockServer::start().await;
        mock_api_key_with_legacy(&server).await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(&answer))
            .mount(&server)
            .await;
        let controller = Controller::new(base_config(
            Url::parse(&server.uri()).unwrap(),
            AuthCredentials::ApiKey(secret("the-key")),
            LEGACY_SITE_NAME,
            false,
        ));
        controller.connect_lightweight().await.unwrap();

        for create in creates() {
            let session = matches!(
                create,
                Command::CreateNatPolicy(_)
                    | Command::CreateFirewallGroup(_)
                    | Command::CreateVpnClientProfile(_)
            );
            if session == integration {
                continue;
            }
            let name = format!("{create:?}");
            let refused = controller.execute(create).await.expect_err(&name);
            assert!(
                refused.to_string().contains("api.err.InvalidObject"),
                "{name}: {refused}"
            );
        }
        controller.disconnect().await;
    }
}
