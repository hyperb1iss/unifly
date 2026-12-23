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
