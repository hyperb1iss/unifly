//! How much each network is used: the clients on it, and how much of its
//! DHCP pool they hold.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use unifly_api::{Client, EntityId, Network};

use super::subnet::Subnet;

/// The part of a DHCP pool that clients online now hold. Leases of clients
/// that are away are not known, so more of it may be taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Pool {
    pub(super) held: u32,
    pub(super) size: u32,
}

impl Pool {
    pub(super) fn percent(self) -> u32 {
        self.held.saturating_mul(100) / self.size.max(1)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Usage {
    pub(super) clients: usize,
    /// Absent when the gateway serves no addresses here.
    pub(super) pool: Option<Pool>,
}

fn pool_bounds(network: &Network) -> Option<(Ipv4Addr, Ipv4Addr)> {
    let dhcp = network.dhcp.as_ref().filter(|dhcp| dhcp.enabled)?;
    let bounds = dhcp.range_start.zip(dhcp.range_stop)?;
    (bounds.0 <= bounds.1).then_some(bounds)
}

/// The network a client is on. The Session API's network IDs are not the
/// Integration API's, so after the ID come the name it reports, the VLAN,
/// and the subnet that holds the address. A clue that fits two networks
/// tells nothing.
pub(crate) fn network_of<'a>(
    client: &Client,
    networks: &'a [Arc<Network>],
) -> Option<&'a Arc<Network>> {
    let find = |is_it: &dyn Fn(&Network) -> bool| {
        let mut fits = networks.iter().filter(|held| is_it(held));
        fits.next().filter(|_| fits.next().is_none())
    };
    let by_id = client.network_id.as_ref();
    by_id
        .and_then(|id| find(&|network| network.id == *id))
        .or_else(|| {
            let name = client.network_name.as_ref()?;
            find(&|network| network.name == *name)
        })
        .or_else(|| {
            let vlan = client.vlan?;
            find(&|network| network.vlan_id == Some(vlan))
        })
        .or_else(|| {
            let ip = client.ip?;
            find(&|network| {
                let subnet = network.subnet.as_deref().and_then(Subnet::parse);
                subnet.is_some_and(|subnet| subnet.holds(ip))
            })
        })
}

pub(super) fn measure(
    networks: &[Arc<Network>],
    clients: &[Arc<Client>],
) -> HashMap<EntityId, Usage> {
    let mut on: HashMap<&EntityId, Vec<&Client>> = HashMap::new();
    for client in clients {
        if let Some(network) = network_of(client, networks) {
            on.entry(&network.id).or_default().push(client);
        }
    }
    networks
        .iter()
        .map(|network| {
            let clients = on.get(&network.id).map_or(&[][..], Vec::as_slice);
            let pool = pool_bounds(network).map(|(start, stop)| {
                // Two clients can report one address, which is one lease.
                let held: HashSet<Ipv4Addr> = clients
                    .iter()
                    .filter_map(|client| match client.ip? {
                        IpAddr::V4(ip) => (start..=stop).contains(&ip).then_some(ip),
                        IpAddr::V6(_) => None,
                    })
                    .collect();
                Pool {
                    held: u32::try_from(held.len()).unwrap_or(u32::MAX),
                    size: (u32::from(stop) - u32::from(start)).saturating_add(1),
                }
            });
            let usage = Usage {
                clients: clients.len(),
                pool,
            };
            (network.id.clone(), usage)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn network(id: &str, vlan: u16, dhcp: &Value) -> Arc<Network> {
        Arc::new(
            serde_json::from_value(json!({
                "id": id, "name": id.to_uppercase(), "vlan_id": vlan, "enabled": true,
                "management": "Gateway", "purpose": "Corporate", "is_default": false,
                "subnet": format!("10.40.{vlan}.1/24"), "gateway_ip": null,
                "isolation_enabled": false, "internet_access_enabled": true,
                "mdns_forwarding_enabled": false, "ipv6_enabled": false, "ipv6_mode": null,
                "ipv6_prefix": null, "dhcpv6_enabled": false, "slaac_enabled": false,
                "ntp_server": null, "pxe_enabled": false, "tftp_server": null,
                "firewall_zone_id": null, "cellular_backup_enabled": false, "origin": null,
                "dhcp": dhcp,
            }))
            .expect("network fixture"),
        )
    }

    fn client(patch: &Value) -> Arc<Client> {
        crate::tui::screens::devices::fixtures::client(7, "someone", patch)
    }

    #[test]
    fn clients_are_counted_by_whatever_names_their_network() {
        let networks = [
            network("lan", 10, &Value::Null),
            network("iot", 40, &Value::Null),
        ];
        let nowhere = json!({ "network_id": null, "vlan": null, "ip": null });
        let on = |field: &str, value: Value| {
            let mut patch = nowhere.clone();
            patch[field] = value;
            client(&patch)
        };
        let clients = [
            on("network_id", json!("iot")),
            on("network_name", json!("IOT")),
            on("vlan", json!(40)),
            on("ip", json!("10.40.40.9")),
            on("ip", json!("10.40.10.9")),
            client(&nowhere),
        ];
        let usage = measure(&networks, &clients);
        assert_eq!(usage[&EntityId::from("iot")].clients, 4);
        assert_eq!(usage[&EntityId::from("lan")].clients, 1);
    }

    #[test]
    fn a_pool_counts_the_addresses_in_its_range_and_only_when_it_serves() {
        let dhcp = |enabled: bool, stop: &str| {
            json!({
                "enabled": enabled, "range_start": "10.40.10.100", "range_stop": stop,
                "lease_time_secs": null, "dns_servers": [], "gateway": null,
            })
        };
        let clients =
            ["10.40.10.100", "10.40.10.109", "10.40.10.50"].map(|ip| client(&json!({ "ip": ip })));
        let pool = |dhcp: &Value| {
            let usage = measure(&[network("lan", 10, dhcp)], &clients);
            usage[&EntityId::from("lan")].pool
        };
        let served = pool(&dhcp(true, "10.40.10.109")).expect("a pool");
        assert_eq!(served, Pool { held: 2, size: 10 });
        assert_eq!(served.percent(), 20);
        assert_eq!(pool(&dhcp(false, "10.40.10.109")), None);
        assert_eq!(pool(&dhcp(true, "10.40.10.9")), None);
        assert_eq!(pool(&Value::Null), None);
    }

    /// Two sites' worth of networks can share one range. A client takes an
    /// address only where it is, and two on one address take it once.
    #[test]
    fn a_pool_counts_each_address_once_and_only_for_its_own_network() {
        let dhcp = json!({
            "enabled": true, "range_start": "10.40.10.100", "range_stop": "10.40.10.101",
            "lease_time_secs": null, "dns_servers": [], "gateway": null,
        });
        let mut twin = Network::clone(&network("lab", 20, &dhcp));
        twin.subnet = Some("10.40.10.1/24".into());
        let networks = [network("lan", 10, &dhcp), Arc::new(twin)];
        let at = |vlan: Option<u16>, ip: &str| {
            client(&json!({ "network_id": null, "vlan": vlan, "ip": ip }))
        };
        let clients = [
            at(Some(10), "10.40.10.100"),
            at(Some(10), "10.40.10.100"),
            // On either, for all that can be told.
            at(None, "10.40.10.101"),
        ];
        let usage = measure(&networks, &clients);
        let lan = usage[&EntityId::from("lan")];
        assert_eq!(
            (lan.clients, lan.pool),
            (2, Some(Pool { held: 1, size: 2 }))
        );
        let lab = usage[&EntityId::from("lab")];
        assert_eq!(
            (lab.clients, lab.pool),
            (0, Some(Pool { held: 0, size: 2 }))
        );
    }
}
