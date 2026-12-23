use super::*;

use unifly_api::{Command, EntityId};

async fn connected(server: &MockServer) -> Controller {
    mock_api_key_with_legacy(server).await;
    let controller = Controller::new(base_config(
        Url::parse(&server.uri()).unwrap(),
        AuthCredentials::ApiKey(secret("the-key")),
        LEGACY_SITE_NAME,
        false,
    ));
    controller.connect_lightweight().await.unwrap();
    controller
}

async fn answer(server: &MockServer, route: &str, body: serde_json::Value) {
    Mock::given(method("GET"))
        .and(path(format!("/proxy/network/{route}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .with_priority(1)
        .mount(server)
        .await;
}

fn configured() -> serde_json::Value {
    json!({ "meta": { "rc": "ok" }, "data": [
        { "_id": "lan", "purpose": "corporate", "name": "Studio" },
        {
            "_id": "crew", "purpose": "remote-user-vpn", "name": "Crew VPN", "enabled": true,
            "vpn_type": "wireguard-server", "local_port": "51820",
            "x_wireguard_private_key": "server-key",
        },
        {
            "_id": "branch", "purpose": "site-vpn", "name": "Branch", "enabled": true,
            "vpn_type": "ipsec-vpn", "ipsec_peer_ip": "198.51.100.77",
            "remote_vpn_subnets": ["10.60.0.0/24"], "x_ipsec_pre_shared_key": "tunnel-key",
        },
        {
            "_id": "post", "purpose": "vpn-client", "name": "Post house", "enabled": true,
            "vpn_type": "wireguard-client", "wireguard_client_peer_ip": "192.0.2.88",
            "wireguard_client_peer_port": 51820, "ip_subnet": "10.80.0.2/32",
            "wireguard_client_configuration_file": "PrivateKey = client-key",
        },
    ]})
}

#[tokio::test]
async fn the_vpn_inventory_reads_the_configuration_once_and_carries_no_key() {
    let server = MockServer::start().await;
    let controller = connected(&server).await;
    Mock::given(method("GET"))
        .and(path("/proxy/network/api/s/default/rest/networkconf"))
        .respond_with(ResponseTemplate::new(200).set_body_json(configured()))
        .with_priority(1)
        .expect(1)
        .mount(&server)
        .await;
    let v2 = "v2/api/site/default";
    answer(
        &server,
        &format!("{v2}/wireguard/users"),
        json!([{
            "_id": "peer", "networkId": "crew", "name": "crew-laptop",
            "interface_ip": "10.40.99.11", "preshared_key": "peer-key",
        }]),
    )
    .await;
    answer(
        &server,
        &format!("{v2}/vpn/connections"),
        json!({ "connections": [{ "network_id": "post", "status": "CONNECTED" }] }),
    )
    .await;
    answer(
        &server,
        "api/s/default/stat/ipsec-sa",
        json!({ "meta": { "rc": "ok" }, "data": [] }),
    )
    .await;

    let vpn = controller.vpn_inventory().await.expect("the VPNs");
    assert_eq!(vpn.servers[0].local_port, Some(51820), "a port in quotes");
    assert_eq!(
        vpn.site_to_site[0].remote_host.as_deref(),
        Some("198.51.100.77")
    );
    let client = &vpn.clients[0];
    assert_eq!(client.server_address.as_deref(), Some("192.0.2.88"));
    assert_eq!(client.server_port, Some(51820));
    assert_eq!(
        vpn.connections.as_ref().expect("connections")[0].id,
        client.id
    );
    assert_eq!(vpn.peers.as_ref().map(Vec::len), Some(1));
    // An empty list says no tunnel is up. A list the controller does not
    // have says nothing.
    assert_eq!(vpn.ipsec_sas.as_ref().map(Vec::len), Some(0));
    assert!(vpn.magic_site_to_site.is_none());

    let shown = serde_json::to_string(&vpn).expect("serializes");
    for key in ["server-key", "tunnel-key", "client-key", "peer-key"] {
        assert!(!shown.contains(key), "{key} in {shown}");
    }
    controller.disconnect().await;
}

#[tokio::test]
async fn a_configuration_that_cannot_be_read_is_an_error_not_an_empty_site() {
    let server = MockServer::start().await;
    let controller = connected(&server).await;
    Mock::given(method("GET"))
        .and(path("/proxy/network/api/s/default/rest/networkconf"))
        .respond_with(ResponseTemplate::new(500))
        .with_priority(1)
        .mount(&server)
        .await;
    assert!(controller.vpn_inventory().await.is_err());
    controller.disconnect().await;
}

#[tokio::test]
async fn a_client_connection_restarts_by_its_network_id() {
    let server = MockServer::start().await;
    let controller = connected(&server).await;
    Mock::given(method("POST"))
        .and(path("/proxy/network/v2/api/site/default/vpn/post/restart"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .expect(1)
        .mount(&server)
        .await;
    controller
        .execute(Command::RestartVpnClientConnection {
            id: EntityId::from("post"),
        })
        .await
        .expect("restarted");
    controller.disconnect().await;
}

#[tokio::test]
async fn a_peer_update_keeps_the_keys_it_leaves_out() {
    let live = json!({
        "_id": "peer1", "name": "Laptop", "interface_ip": "192.168.42.2",
        "public_key": "pubkey", "allowed_ips": ["192.168.42.2/32"], "preshared_key": "live-psk",
    });
    for (left_in, sent) in [
        (None, "live-psk"),
        (Some("rotated-psk"), "rotated-psk"),
        (Some(""), ""),
    ] {
        let server = MockServer::start().await;
        let controller = connected(&server).await;
        answer(
            &server,
            "v2/api/site/default/wireguard/server1/users",
            json!([live]),
        )
        .await;
        let mut expected = live.clone();
        expected["name"] = "Travel laptop".into();
        expected["preshared_key"] = sent.into();
        Mock::given(method("PUT"))
            .and(path(
                "/proxy/network/v2/api/site/default/wireguard/server1/users/batch",
            ))
            .and(body_json(json!([expected])))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
            .expect(1)
            .mount(&server)
            .await;

        let mut update = json!({
            "name": "Travel laptop", "interface_ip": "192.168.42.2",
            "public_key": "pubkey", "allowed_ips": ["192.168.42.2/32"],
        });
        if let Some(key) = left_in {
            update["preshared_key"] = key.into();
        }
        controller
            .execute(Command::UpdateWireGuardPeer {
                server_id: EntityId::from("server1"),
                peer_id: EntityId::from("peer1"),
                update: serde_json::from_value(update).unwrap(),
            })
            .await
            .expect("updated");
        controller.disconnect().await;
    }
}

#[tokio::test]
async fn a_vpn_update_keeps_the_secrets_it_leaves_out() {
    let server = MockServer::start().await;
    let controller = connected(&server).await;
    answer(&server, "api/s/default/rest/networkconf", configured()).await;
    Mock::given(method("PUT"))
        .and(path("/proxy/network/api/s/default/rest/networkconf/branch"))
        .and(body_json(json!({
            "purpose": "site-vpn", "name": "Branch office", "enabled": true,
            "vpn_type": "ipsec-vpn", "ipsec_peer_ip": "198.51.100.77",
            "x_ipsec_pre_shared_key": "tunnel-key",
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(empty_legacy_envelope()))
        .expect(1)
        .mount(&server)
        .await;
    let update = || {
        serde_json::from_value(json!({
            "name": "Branch office", "vpn_type": "ipsec-vpn", "ipsec_peer_ip": "198.51.100.77",
        }))
        .unwrap()
    };
    controller
        .execute(Command::UpdateSiteToSiteVpn {
            id: EntityId::from("branch"),
            update: update(),
        })
        .await
        .expect("updated");
    let missing = controller
        .execute(Command::UpdateSiteToSiteVpn {
            id: EntityId::from("gone"),
            update: update(),
        })
        .await;
    assert!(missing.is_err(), "nothing to update");
    controller.disconnect().await;
}

/// A site whose `branch` tunnel is off, with `extra` merged into it, and
/// that refuses every write.
async fn tunnel_that_must_not_be_written(extra: serde_json::Value) -> (MockServer, Controller) {
    let server = MockServer::start().await;
    let controller = connected(&server).await;
    let mut tunnel = json!({
        "_id": "branch", "purpose": "site-vpn", "name": "Branch", "enabled": false,
        "vpn_type": "ipsec-vpn", "x_ipsec_pre_shared_key": "tunnel-key",
    });
    for (key, value) in extra.as_object().unwrap() {
        tunnel[key.as_str()] = value.clone();
    }
    answer(
        &server,
        "api/s/default/rest/networkconf",
        json!({ "meta": { "rc": "ok" }, "data": [tunnel] }),
    )
    .await;
    Mock::given(method("PUT"))
        .respond_with(ResponseTemplate::new(200).set_body_json(empty_legacy_envelope()))
        .expect(0)
        .mount(&server)
        .await;
    (server, controller)
}

#[tokio::test]
async fn a_masked_live_secret_is_refused_not_written_back() {
    let (server, controller) =
        tunnel_that_must_not_be_written(json!({ "x_ipsec_pre_shared_key": "***" })).await;
    let error = controller
        .execute(Command::UpdateSiteToSiteVpn {
            id: EntityId::from("branch"),
            update: serde_json::from_value(json!({ "name": "Branch", "vpn_type": "ipsec-vpn" }))
                .unwrap(),
        })
        .await
        .expect_err("a mask is not a key");
    assert!(
        error.to_string().contains("x_ipsec_pre_shared_key"),
        "{error}"
    );
    server.verify().await;
    controller.disconnect().await;
}

#[tokio::test]
async fn an_id_of_another_kind_of_network_is_neither_updated_nor_deleted() {
    let (server, controller) = tunnel_that_must_not_be_written(json!({})).await;
    Mock::given(method("DELETE"))
        .respond_with(ResponseTemplate::new(200).set_body_json(empty_legacy_envelope()))
        .expect(0)
        .mount(&server)
        .await;
    let update = |extra: serde_json::Value| {
        let mut file = json!({ "name": "Post", "vpn_type": "ipsec-vpn" });
        if let Some(purpose) = extra.get("purpose") {
            file["purpose"] = purpose.clone();
        }
        Command::UpdateVpnClientProfile {
            id: EntityId::from("branch"),
            update: serde_json::from_value(file).unwrap(),
        }
    };
    for command in [
        update(json!({})),
        // Naming the tunnel's own purpose does not make it a client.
        update(json!({ "purpose": "site-vpn" })),
        Command::DeleteVpnClientProfile {
            id: EntityId::from("branch"),
        },
        Command::DeleteRemoteAccessVpnServer {
            id: EntityId::from("branch"),
        },
    ] {
        let error = controller.execute(command).await.expect_err("refused");
        assert!(error.to_string().contains("another kind"), "{error}");
    }
    server.verify().await;
    controller.disconnect().await;
}

#[tokio::test]
async fn an_update_leaves_a_vpn_off_and_a_new_type_without_the_old_key() {
    let ipsec = json!("ipsec-vpn");
    // Whose the key is cannot be told when the record has no type.
    for (held, vpn_type, key) in [
        (&ipsec, "ipsec-vpn", Some("tunnel-key")),
        (&ipsec, "openvpn-vpn", None),
        (&serde_json::Value::Null, "openvpn-vpn", None),
    ] {
        let server = MockServer::start().await;
        let controller = connected(&server).await;
        answer(
            &server,
            "api/s/default/rest/networkconf",
            json!({ "meta": { "rc": "ok" }, "data": [{
                "_id": "branch", "purpose": "site-vpn", "name": "Branch", "enabled": false,
                "vpn_type": held, "x_ipsec_pre_shared_key": "tunnel-key",
            }]}),
        )
        .await;
        let mut expected = json!({
            "purpose": "site-vpn", "name": "Branch office", "enabled": false,
            "vpn_type": vpn_type,
        });
        if let Some(key) = key {
            expected["x_ipsec_pre_shared_key"] = key.into();
        }
        Mock::given(method("PUT"))
            .and(path("/proxy/network/api/s/default/rest/networkconf/branch"))
            .and(body_json(expected))
            .respond_with(ResponseTemplate::new(200).set_body_json(empty_legacy_envelope()))
            .expect(1)
            .mount(&server)
            .await;
        controller
            .execute(Command::UpdateSiteToSiteVpn {
                id: EntityId::from("branch"),
                update: serde_json::from_value(
                    json!({ "name": "Branch office", "vpn_type": vpn_type }),
                )
                .unwrap(),
            })
            .await
            .expect("updated");
        controller.disconnect().await;
    }
}

#[tokio::test]
async fn a_new_vpn_is_on_unless_the_request_turns_it_off() {
    for (asked, sent) in [(None, true), (Some(false), false)] {
        let server = MockServer::start().await;
        let controller = connected(&server).await;
        Mock::given(method("POST"))
            .and(path("/proxy/network/api/s/default/rest/networkconf"))
            .and(body_json(json!({
                "purpose": "vpn-client", "name": "Post", "vpn_type": "wireguard-client",
                "enabled": sent,
            })))
            .respond_with(ResponseTemplate::new(200).set_body_json(empty_legacy_envelope()))
            .expect(1)
            .mount(&server)
            .await;
        let mut request = json!({ "name": "Post", "vpn_type": "wireguard-client" });
        if let Some(asked) = asked {
            request["enabled"] = asked.into();
        }
        controller
            .execute(Command::CreateVpnClientProfile(
                serde_json::from_value(request).unwrap(),
            ))
            .await
            .expect("created");
        controller.disconnect().await;
    }
}

/// Every kind is made in the same collection, so a file that names another
/// purpose would make another kind of VPN.
#[tokio::test]
async fn a_new_vpn_is_of_the_kind_asked_for() {
    let server = MockServer::start().await;
    let controller = connected(&server).await;
    let file = |purpose: &str| json!({ "name": "Post", "vpn_type": "x", "purpose": purpose });
    for create in [
        Command::CreateSiteToSiteVpn(serde_json::from_value(file("vpn-client")).unwrap()),
        Command::CreateRemoteAccessVpnServer(serde_json::from_value(file("site-vpn")).unwrap()),
        Command::CreateVpnClientProfile(serde_json::from_value(file("corporate")).unwrap()),
    ] {
        let refused = controller.execute(create).await.expect_err("refused");
        assert!(refused.to_string().contains("has the purpose"), "{refused}");
    }
    let requests = server.received_requests().await.unwrap();
    assert!(
        requests
            .iter()
            .all(|request| request.method != wiremock::http::Method::POST)
    );
    controller.disconnect().await;
}

#[tokio::test]
async fn a_rekeyed_peer_does_not_get_its_old_private_key_back() {
    // The second record does not say whose private key it holds.
    for old_public in [json!("old-public"), serde_json::Value::Null] {
        let server = MockServer::start().await;
        let controller = connected(&server).await;
        let mut peer = json!({
            "_id": "peer1", "name": "Laptop", "interface_ip": "192.168.42.2",
            "private_key": "old-private", "preshared_key": "psk",
        });
        if !old_public.is_null() {
            peer["public_key"] = old_public;
        }
        answer(
            &server,
            "v2/api/site/default/wireguard/server1/users",
            json!([peer]),
        )
        .await;
        Mock::given(method("PUT"))
            .and(path(
                "/proxy/network/v2/api/site/default/wireguard/server1/users/batch",
            ))
            .and(body_json(json!([{
                "_id": "peer1", "name": "Laptop", "interface_ip": "192.168.42.2",
                "public_key": "new-public", "preshared_key": "psk",
            }])))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
            .expect(1)
            .mount(&server)
            .await;
        controller
            .execute(Command::UpdateWireGuardPeer {
                server_id: EntityId::from("server1"),
                peer_id: EntityId::from("peer1"),
                update: serde_json::from_value(json!({
                    "name": "Laptop", "interface_ip": "192.168.42.2", "public_key": "new-public",
                }))
                .unwrap(),
            })
            .await
            .expect("updated");
        controller.disconnect().await;
    }
}

#[tokio::test]
async fn a_live_read_in_an_unknown_shape_is_not_an_empty_list() {
    let server = MockServer::start().await;
    let controller = connected(&server).await;
    answer(&server, "api/s/default/rest/networkconf", configured()).await;
    let v2 = "v2/api/site/default";
    answer(
        &server,
        &format!("{v2}/wireguard/users"),
        json!({ "users": [] }),
    )
    .await;
    answer(
        &server,
        &format!("{v2}/vpn/connections"),
        json!({ "connections": ["post"] }),
    )
    .await;
    answer(
        &server,
        &format!("{v2}/magicsitetositevpn/configs"),
        json!([]),
    )
    .await;
    let inventory = controller.vpn_inventory().await.expect("configured VPNs");
    assert!(inventory.peers.is_none(), "not a list");
    assert!(inventory.connections.is_none(), "no row was readable");
    let error = controller
        .list_vpn_client_connections()
        .await
        .expect_err("one connection is not none");
    assert!(
        error.to_string().contains("1 VPN client connections"),
        "{error}"
    );
    assert_eq!(inventory.magic_site_to_site.map(|rows| rows.len()), Some(0));
    controller.disconnect().await;
}

/// Some client records name their protocol in `type`, their ID in `id`, and
/// have no purpose. They are held to the same rules.
#[tokio::test]
async fn a_client_without_the_usual_fields_keeps_its_kind_and_its_secret() {
    let server = MockServer::start().await;
    let controller = connected(&server).await;
    answer(
        &server,
        "api/s/default/rest/networkconf",
        json!({ "meta": { "rc": "ok" }, "data": [{
            "id": "post", "type": "openvpn-client", "name": "Post", "x_password": "old",
        }] }),
    )
    .await;
    let route = "/proxy/network/api/s/default/rest/networkconf/post";
    Mock::given(method("PUT"))
        .and(path(route))
        .and(body_json(json!({
            "purpose": "vpn-client", "name": "Post", "vpn_type": "wireguard-client",
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(empty_legacy_envelope()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path(route))
        .respond_with(ResponseTemplate::new(200).set_body_json(empty_legacy_envelope()))
        .expect(1)
        .mount(&server)
        .await;
    let update = |file: serde_json::Value| Command::UpdateVpnClientProfile {
        id: EntityId::from("post"),
        update: serde_json::from_value(file).unwrap(),
    };

    let another_kind = json!({
        "name": "Post", "vpn_type": "wireguard-client", "purpose": "site-vpn",
    });
    assert!(controller.execute(update(another_kind)).await.is_err());
    controller
        .execute(update(
            json!({ "name": "Post", "vpn_type": "wireguard-client" }),
        ))
        .await
        .expect("another protocol, without the old password");
    controller
        .execute(Command::DeleteVpnClientProfile {
            id: EntityId::from("post"),
        })
        .await
        .expect("deleted");
    server.verify().await;
    controller.disconnect().await;
}
