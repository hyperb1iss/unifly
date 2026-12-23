// ── Demo VPNs: servers, tunnels, client connections, remote users ──
//
// Held as the raw records the Session API returns, secrets included, so
// what the demo shows went through the same parsing and masking a real
// controller's does.

use std::net::IpAddr;

use jiff::SignedDuration;
use serde_json::{Value, json};

use super::clients::{client_on, with_traffic};
use super::{DemoClient, Fleet, lan_ip, uuid_from};
use crate::demo::catalog::WAN_IP;
use crate::demo::rng::DemoRng;
use crate::model::{ClientType, EntityId, MacAddress};

/// Third octet of the Crew VPN's subnet.
const CREW_OCTET: u8 = 99;
const CONTRACTOR_OCTET: u8 = 98;
/// Where the Soundstage B tunnel ends, documentation addresses all.
pub(crate) const SOUNDSTAGE_IP: &str = "198.51.100.77";
const POST_HOUSE_IP: &str = "192.0.2.88";
const TRUCK_HOST: &str = "vpn.location-truck.example";

/// Stands in for every key and passphrase, so a test can look for it.
pub(crate) const SECRET: &str = "demo-secret-never-shown";

/// Crew VPN users: name, host octet, and typical traffic for one who is
/// connected. The crew laptops are at the studio today.
const PEERS: [(&str, u8, Option<f64>); 6] = [
    ("crew-laptop-01", 11, None),
    ("crew-laptop-02", 12, None),
    ("crew-laptop-03", 13, None),
    ("crew-laptop-04", 14, None),
    ("colorist-home", 21, Some(2_600_000.0)),
    ("producer-ipad", 22, Some(140_000.0)),
];

#[derive(Debug, Clone, Default)]
pub(crate) struct DemoVpn {
    /// `rest/networkconf` records.
    pub configured: Vec<Value>,
    pub peers: Vec<Value>,
    /// `vpn/connections` records.
    pub connections: Vec<Value>,
}

pub(super) fn build(fleet: &mut Fleet, rng: &mut DemoRng) {
    let crew = rng.object_id();
    let post_house = rng.object_id();
    let truck = rng.object_id();
    fleet.vpn = DemoVpn {
        configured: vec![
            json!({
                "_id": crew, "purpose": "remote-user-vpn", "name": "Crew VPN",
                "enabled": true, "vpn_type": "wireguard-server", "local_port": 51_820,
                "wireguard_interface": "wan", "wireguard_local_wan_ip": WAN_IP,
                "ip_subnet": format!("{}/24", lan_ip(CREW_OCTET, 1)),
                "x_wireguard_private_key": SECRET,
            }),
            json!({
                "_id": rng.object_id(), "purpose": "remote-user-vpn",
                "name": "Contractor access", "enabled": false,
                "vpn_type": "openvpn-server", "local_port": 1194,
                "openvpn_interface": "wan", "openvpn_local_wan_ip": WAN_IP,
                "ip_subnet": format!("{}/24", lan_ip(CONTRACTOR_OCTET, 1)),
                "x_ca_key": SECRET, "x_server_key": SECRET,
            }),
            json!({
                "_id": rng.object_id(), "purpose": "site-vpn", "name": "Soundstage B",
                "enabled": true, "vpn_type": "ipsec-vpn", "ipsec_interface": "wan",
                "ipsec_local_ip": WAN_IP, "ipsec_peer_ip": SOUNDSTAGE_IP,
                "ipsec_key_exchange": "ikev2",
                "remote_vpn_subnets": ["10.60.0.0/24", "10.60.10.0/24"],
                "x_ipsec_pre_shared_key": SECRET,
            }),
            json!({
                "_id": post_house, "purpose": "vpn-client", "name": "Post house",
                "enabled": true, "vpn_type": "wireguard-client",
                "wireguard_client_peer_ip": POST_HOUSE_IP,
                "wireguard_client_peer_port": 51_820, "ip_subnet": "10.80.0.2/32",
                "wireguard_interface": "wan", "route_distance": 30,
                "x_wireguard_private_key": SECRET,
                "wireguard_client_preshared_key": SECRET,
            }),
            json!({
                "_id": truck, "purpose": "vpn-client", "name": "Location truck",
                "enabled": true, "vpn_type": "openvpn-client",
                "openvpn_remote_host": TRUCK_HOST, "openvpn_remote_port": 1194,
                "openvpn_username": "neonharbor", "openvpn_interface": "wan",
                "openvpn_configuration": SECRET, "x_openvpn_password": SECRET,
            }),
        ],
        peers: PEERS
            .iter()
            .map(|(name, host, _)| {
                json!({
                    "_id": rng.object_id(), "networkId": crew, "name": name,
                    "interface_ip": lan_ip(CREW_OCTET, *host).to_string(),
                    "public_key": format!("{:016x}", rng.next_u64()),
                    "preshared_key": SECRET, "allowed_ips": [],
                })
            })
            .collect(),
        connections: vec![
            json!({
                "network_id": post_house, "name": "Post house", "type": "wireguard-client",
                "status": "CONNECTED", "local_ip": "10.80.0.2", "remote_ip": POST_HOUSE_IP,
            }),
            json!({
                "network_id": truck, "name": "Location truck", "type": "openvpn-client",
                "status": "DISCONNECTED",
            }),
        ],
    };

    // A connected remote user is also a client of the site.
    for (name, host, rate) in PEERS {
        if let Some(rate) = rate {
            let client = remote_client(fleet, rng, name, host, rate);
            fleet.clients.push(client);
        }
    }
}

/// A remote user as the Integration API lists one: an address on the VPN
/// and no switch, access point, or network behind it.
fn remote_client(fleet: &Fleet, rng: &mut DemoRng, name: &str, host: u8, rate: f64) -> DemoClient {
    let id = EntityId::Uuid(uuid_from(rng));
    let mac = MacAddress::new(rng.mac());
    let mut client = client_on(fleet.network("mgmt"), id, mac, fleet.anchor, name);
    client.client_type = ClientType::Vpn;
    client.name = Some(name.into());
    client.ip = Some(IpAddr::V4(lan_ip(CREW_OCTET, host)));
    client.ipv6_addresses = Vec::new();
    client.network_id = None;
    client.network_name = None;
    client.vlan = None;
    let minutes = i64::try_from(rng.range(35, 260)).unwrap_or(60);
    client.connected_at = Some(fleet.anchor - SignedDuration::from_mins(minutes));
    with_traffic(rng, client, rate, false, fleet.anchor)
}
