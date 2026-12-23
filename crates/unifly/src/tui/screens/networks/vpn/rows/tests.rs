use std::sync::Arc;

use serde_json::{Value, json};
use unifly_api::{Client, HealthSummary, VpnInventory};

use super::{Health, Kind, State, VpnRow, build};

const IDLE: State = State::Serving {
    online: 0,
    all: true,
};
/// On, with no telling who is connected.
const ON: State = State::Serving {
    online: 0,
    all: false,
};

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
            (
                "crew",
                State::Serving {
                    online: 1,
                    all: true
                }
            ),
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
    assert_eq!(rows[0].state, ON);
    let rows = build(&vpn, &[], health(&json!({ "remote_user_num_active": 0 })));
    assert_eq!(
        states(&rows),
        [("crew", IDLE), ("ana", State::Down), ("bo", State::Down)]
    );
}

/// A peer can come without its server, or with one that is not listed. Its
/// user is still connected, and has to be on the list somewhere.
#[test]
fn a_user_whose_peer_has_no_row_is_still_shown() {
    let online = State::Serving {
        online: 1,
        all: true,
    };
    for server_id in [Value::Null, json!("removed")] {
        let mut ana = peer("ana", "crew", "10.9.0.2/32");
        ana["server_id"] = server_id.clone();
        let vpn = inventory(&json!({
            "servers": [server("crew", true, "wireguard-server", "10.9.0.1/24")],
            "peers": [ana, peer("bo", "crew", "10.9.0.3/32")],
        }));
        let counted = health(&json!({ "remote_user_num_active": 1 }));
        let rows = build(&vpn, &[user("ana-laptop", "10.9.0.2")], counted);
        assert_eq!(
            states(&rows),
            [
                ("crew", online.clone()),
                ("bo", State::Down),
                ("ana-laptop", State::Up)
            ],
            "{server_id}"
        );
        // On an address no server hands out, the user gets a row of their
        // own and the server cannot claim to have nobody.
        let mut away = vpn.clone();
        away.servers[0].gateway_subnet = Some("10.8.0.1/24".into());
        let rows = build(&away, &[user("ana-laptop", "10.9.0.2")], counted);
        assert_eq!(
            states(&rows),
            [("crew", ON), ("bo", State::Down), ("ana-laptop", State::Up)],
            "{server_id}"
        );
    }
}

/// The count says one user is connected and the list has one, but not who
/// it is. It may be any peer, on any server.
#[test]
fn a_user_whose_address_says_nothing_may_be_any_peer() {
    let mut ana = peer("ana", "crew", "10.9.0.2/32");
    ana["interface_ipv6"] = json!("fd00:9::2/128");
    let vpn = inventory(&json!({
        "servers": [
            server("crew", true, "wireguard-server", "10.9.0.1/24"),
            server("den", true, "l2tp-server", "10.8.0.1/24"),
        ],
        "peers": [ana, peer("bo", "crew", "10.9.0.3/32")],
    }));
    let counted = health(&json!({ "remote_user_num_active": 1 }));
    let seen = |addresses: &Value| {
        let mut client = Client::clone(&user("someone", "10.9.0.2"));
        client.ip = None;
        client.ipv6_addresses = serde_json::from_value(addresses.clone()).expect("IPv6 addresses");
        let rows = build(&vpn, &[Arc::new(client)], counted);
        rows.iter()
            .map(|row| (row.name.clone(), row.state.clone()))
            .collect::<Vec<_>>()
    };
    let named = |rows: &[(&str, State)]| -> Vec<(String, State)> {
        rows.iter()
            .map(|(name, state)| ((*name).to_owned(), state.clone()))
            .collect()
    };

    assert_eq!(
        seen(&json!([])),
        named(&[
            ("crew", ON),
            ("ana", State::Unknown),
            ("bo", State::Unknown),
            ("den", ON),
            ("someone", State::Up),
        ])
    );
    // An IPv6 address nobody was given is not ana's. bo has none to tell
    // it by.
    assert_eq!(
        seen(&json!(["fd00:9::7"])),
        named(&[
            ("crew", ON),
            ("ana", State::Down),
            ("bo", State::Unknown),
            ("den", ON),
            ("someone", State::Up),
        ])
    );
    // ana's own, so nobody is left to be bo.
    assert_eq!(
        seen(&json!(["fd00:9::2"])),
        named(&[
            (
                "crew",
                State::Serving {
                    online: 1,
                    all: true
                }
            ),
            ("ana", State::Up),
            ("bo", State::Down),
            ("den", IDLE),
        ])
    );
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
        (
            "openvpn-vpn",
            true,
            association.clone(),
            &mixed,
            State::Unknown,
        ),
        ("ipsec-vpn", false, association, &up, State::Off),
    ] {
        let vpn = inventory(&json!({
            "site_to_site": [tunnel(kind, enabled)], "ipsec_sas": sas.clone(),
        }));
        let rows = build(&vpn, &[], health(counts));
        assert_eq!(rows[0].state, expected, "{kind} {enabled} {sas} {counts}");
        // The association's numbers go with its state.
        let told = kind == "ipsec-vpn" && expected == State::Up && !sas.is_null();
        assert_eq!(rows[0].traffic.is_some(), told, "{kind} {enabled} {sas}");
        assert_eq!(rows[0].up_secs.is_some(), told, "{kind} {enabled} {sas}");
    }
}

/// Two tunnels can end at one address, and one can end at a host name. An
/// association that fits both, or neither, belongs to no one for sure.
#[test]
fn an_association_goes_to_the_one_tunnel_it_fits() {
    let tunnel = |name: &str, host: &str| {
        let mut tunnel = tunnel("ipsec-vpn", true);
        tunnel["id"] = json!(name);
        tunnel["name"] = json!(name);
        tunnel["remote_host"] = json!(host);
        tunnel
    };
    let association = |name: Option<&str>, remote: &str| {
        json!({
            "name": name, "remote_ip": remote, "local_ip": null, "state": "ESTABLISHED",
            "tx_bytes": 5, "rx_bytes": 7, "uptime": 90, "ike_version": "2",
        })
    };
    let (up, down, unknown) = (State::Up, State::Down, State::Unknown);
    let near = "198.51.100.77";
    for (hosts, association, expected) in [
        ([near, "192.0.2.9"], association(None, near), [&up, &down]),
        ([near, near], association(None, near), [&unknown, &unknown]),
        ([near, near], association(Some("b"), near), [&down, &up]),
        // Whoever `vpn.example` is may be at that address. The tunnel with
        // an address of its own is not.
        (
            [near, "vpn.example"],
            association(None, "192.0.2.50"),
            [&down, &unknown],
        ),
        ([near, "vpn.example"], association(None, near), [&up, &down]),
    ] {
        let vpn = inventory(&json!({
            "site_to_site": [tunnel("a", hosts[0]), tunnel("b", hosts[1])],
            "ipsec_sas": [association],
        }));
        let rows = build(&vpn, &[], Health::default());
        let found: Vec<&State> = rows.iter().map(|row| &row.state).collect();
        assert_eq!(found, expected, "{hosts:?} {association}");
    }
}

/// One tunnel up and none down is about one tunnel. With two listed, the
/// controller has left one out, and nobody knows which.
#[test]
fn counts_that_leave_a_tunnel_out_say_nothing_of_any() {
    let vpn = inventory(&json!({
        "site_to_site": [tunnel("openvpn-vpn", true)],
        "magic_site_to_site": [{
            "id": "hub", "name": "Hub", "enabled": true, "status": null,
            "local_site_name": null, "remote_site_name": null,
        }],
    }));
    for (up, expected) in [(1, State::Unknown), (2, State::Up)] {
        let counts = json!({ "site_to_site_num_active": up, "site_to_site_num_inactive": 0 });
        let rows = build(&vpn, &[], health(&counts));
        assert_eq!(rows[0].state, expected, "{up}");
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
