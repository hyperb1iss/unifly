use std::sync::Arc;

use serde_json::{Value, json};
use unifly_api::{Client, HealthSummary, VpnInventory};

use super::{Health, Kind, State, VpnRow, build};

fn inventory(fields: &Value) -> VpnInventory {
    let mut vpn = json!({
        "servers": [], "site_to_site": [], "clients": [],
        "peers": null, "connections": null, "ipsec_sas": null, "magic_site_to_site": null,
    });
    if let (Some(vpn), Some(fields)) = (vpn.as_object_mut(), fields.as_object()) {
        vpn.extend(fields.clone());
    }
    serde_json::from_value(vpn).expect("VPN fixture")
}

fn server(id: &str, enabled: bool, vpn_type: &str, subnet: &str) -> Value {
    json!({
        "id": id, "name": id, "enabled": enabled, "vpn_type": vpn_type,
        "local_port": 51820, "local_wan_ip": "any", "interface": "wan2",
        "gateway_subnet": subnet, "radius_profile_id": null, "exposed_to_site_vpn": null,
    })
}

fn peer(id: &str, server: &str, ip: &str) -> Value {
    json!({
        "id": id, "server_id": server, "name": id, "interface_ip": ip,
        "interface_ipv6": null, "public_key": null, "allowed_ips": [],
        "has_private_key": false, "has_preshared_key": true,
    })
}

fn tunnel(vpn_type: &str, enabled: bool) -> Value {
    json!({
        "id": "branch", "name": "Branch", "enabled": enabled, "vpn_type": vpn_type,
        "remote_site_id": null, "local_ip": null, "interface": "wan",
        "remote_host": "198.51.100.77", "remote_vpn_subnets": ["10.60.0.0/24"],
    })
}

fn user(name: &str, ip: &str) -> Arc<Client> {
    Arc::new(
        serde_json::from_value(json!({
            "id": name, "mac": name, "ip": ip, "name": name, "hostname": null,
            "client_type": "Vpn", "connected_at": null, "uplink_device_id": null,
            "uplink_device_mac": null, "switch_port": null, "network_id": null, "vlan": null,
            "wireless": null, "guest_auth": null, "is_guest": false, "tx_bytes": 10,
            "rx_bytes": 20, "bandwidth": null, "os_name": null, "device_class": null,
            "use_fixedip": false, "fixed_ip": null, "blocked": false,
        }))
        .expect("client fixture"),
    )
}

fn health(extra: &Value) -> Health {
    let vpn: HealthSummary = serde_json::from_value(json!({
        "subsystem": "vpn", "status": "ok", "num_adopted": null, "num_sta": null,
        "tx_bytes_r": null, "rx_bytes_r": null, "latency": null, "wan_ip": null,
        "gateways": null, "extra": extra,
    }))
    .expect("health fixture");
    Health::of(&[vpn])
}

fn states(rows: &[Arc<VpnRow>]) -> Vec<(&str, State)> {
    rows.iter()
        .map(|row| (row.name.as_str(), row.state.clone()))
        .collect()
}

#[test]
fn users_sit_under_their_server_and_only_a_full_count_makes_one_offline() {
    let vpn = inventory(&json!({
        "servers": [server("crew", true, "wireguard-server", "10.9.0.1/24")],
        "peers": [peer("bo", "crew", "10.9.0.3"), peer("ana", "crew", "10.9.0.2")],
    }));
    let online = [user("ana-laptop", "10.9.0.2")];

    let rows = build(
        &vpn,
        &online,
        health(&json!({ "remote_user_num_active": 1 })),
    );
    assert_eq!(
        states(&rows),
        [
            ("crew", State::Serving(Some(1))),
            ("ana", State::Up),
            ("bo", State::Down)
        ]
    );
    assert_eq!(rows[1].traffic, Some((10, 20)));

    // The site counts a user the client list does not have, or does not
    // count at all: bo may be the one.
    for health in [
        health(&json!({ "remote_user_num_active": 2 })),
        Health::default(),
    ] {
        let rows = build(&vpn, &online, health);
        assert_eq!(rows[2].state, State::Unknown, "{health:?}");
    }
    // With nobody seen and nobody counted there is no number to show.
    let rows = build(&vpn, &[], Health::default());
    assert_eq!(rows[0].state, State::Serving(None));
}

#[test]
fn a_user_no_peer_list_names_is_placed_by_address() {
    let vpn = inventory(&json!({
        "servers": [
            server("crew", true, "wireguard-server", "10.9.0.1/24"),
            server("contractors", true, "openvpn-server", "10.8.0.1/24"),
        ],
    }));
    let rows = build(
        &vpn,
        &[user("visitor", "10.8.0.6"), user("stray", "10.7.0.1")],
        Health::default(),
    );
    let order: Vec<(&str, &str)> = rows
        .iter()
        .map(|row| (row.name.as_str(), row.protocol))
        .collect();
    assert_eq!(
        order,
        [
            ("contractors", "OpenVPN"),
            ("visitor", "OpenVPN"),
            ("crew", "WireGuard"),
            ("stray", "Other"),
        ]
    );
}

#[test]
fn a_server_that_is_off_comes_last_and_names_only_its_port() {
    let vpn = inventory(&json!({
        "servers": [
            server("alpha", false, "l2tp-server", "10.8.0.1/24"),
            server("zeta", true, "wireguard-server", "10.9.0.1/24"),
        ],
    }));
    let rows = build(&vpn, &[], Health::default());
    assert_eq!(rows[0].name, "zeta");
    assert_eq!(rows[1].state, State::Off);
    // `any` is the controller's word for "whatever the WAN has".
    assert_eq!(rows[0].address.as_deref(), Some("port 51820"));
    assert!(rows[0].facts.contains(&("Interface", "WAN2".into())));
}

#[test]
fn a_tunnel_is_up_down_or_unknown_by_who_answers_for_it() {
    let association = json!([{
        "name": null, "remote_ip": "198.51.100.77", "local_ip": null, "state": "ESTABLISHED",
        "tx_bytes": 5, "rx_bytes": 7, "uptime": 90, "ike_version": "2",
    }]);
    let up = json!({ "site_to_site_num_active": 1, "site_to_site_num_inactive": 0 });
    let mixed = json!({ "site_to_site_num_active": 1, "site_to_site_num_inactive": 1 });
    for (kind, enabled, sas, counts, expected) in [
        ("ipsec-vpn", true, association.clone(), &mixed, State::Up),
        ("ipsec-vpn", true, json!([]), &up, State::Down),
        // A controller without the list still counts its tunnels.
        ("ipsec-vpn", true, Value::Null, &up, State::Up),
        ("ipsec-vpn", true, Value::Null, &mixed, State::Unknown),
        // The list is of IPsec tunnels, so it says nothing of another kind.
        ("openvpn-vpn", true, json!([]), &mixed, State::Unknown),
        ("ipsec-vpn", false, association, &up, State::Off),
    ] {
        let vpn = inventory(&json!({
            "site_to_site": [tunnel(kind, enabled)], "ipsec_sas": sas.clone(),
        }));
        let rows = build(&vpn, &[], health(counts));
        assert_eq!(rows[0].state, expected, "{kind} {enabled} {sas} {counts}");
    }
}

#[test]
fn a_client_connection_reports_in_plain_words() {
    let client = |enabled: bool| {
        json!([{
            "id": "post", "name": "Post house", "enabled": enabled,
            "vpn_type": "wireguard-client", "server_address": "2001:db8::88",
            "server_port": 51820, "local_address": null, "username": null,
            "interface": null, "route_distance": null,
        }])
    };
    let state = |enabled: bool, status: &Value| {
        let vpn = inventory(&json!({
            "clients": client(enabled),
            "connections": [{
                "id": "post", "name": null, "connection_type": null, "status": status,
                "local_address": null, "remote_address": null, "username": null,
            }],
        }));
        let rows = build(&vpn, &[], Health::default());
        assert_eq!(rows[0].kind, Kind::Client);
        assert_eq!(rows[0].address.as_deref(), Some("[2001:db8::88]:51820"));
        rows[0].state.clone()
    };
    assert_eq!(state(true, &json!("CONNECTED")), State::Up);
    assert_eq!(state(true, &json!("DISCONNECTED")), State::Down);
    assert_eq!(
        state(true, &json!("AUTH_FAILED")),
        State::Other("auth failed".into())
    );
    assert_eq!(state(true, &Value::Null), State::Unknown);
    assert_eq!(state(false, &json!("DISCONNECTED")), State::Off);

    let unanswered = inventory(&json!({ "clients": client(true) }));
    let rows = build(&unanswered, &[], Health::default());
    assert_eq!(rows[0].state, State::Unknown);
}
