use std::sync::Arc;

use crate::model::{Client, Device, EntityId, Ipv6Mode, MacAddress, Network};

use super::merge;

/// Carry last known session-merged client fields from the stored record onto
/// a fresh Integration client when the session fetch that supplies them
/// failed this cycle, so a transient error does not blank them.
///
/// The carried fields are the ones `merge` fills from the session:
/// hostname, IPv6 addresses, network name, traffic counters, wireless info,
/// uplink MAC, and switch port from the session clients fetch, plus DHCP
/// reservation data from the session users fetch. The live rate is not
/// among them: an old one would pass for what the client moves now. Guest
/// state follows the clients fetch and blocked state the users fetch,
/// which lists every blocked client. Integration's
/// client conversion sets none of them but the guest state, and a field
/// the fresh record does set is never overwritten. Link fields
/// (wireless info, uplink MAC, switch port) are carried only while the
/// Integration connection type and uplink ID are unchanged, and only if
/// they were read on that uplink.
pub(super) fn session_client_fields(
    clients: &mut [Client],
    devices: &[Device],
    session_clients_failed: bool,
    session_users_failed: bool,
    stored: impl Fn(&MacAddress) -> Option<Arc<Client>>,
) {
    if !session_clients_failed && !session_users_failed {
        return;
    }
    let device_macs = merge::device_macs(devices);
    for client in clients {
        let Some(previous) = stored(&client.mac) else {
            continue;
        };
        if session_clients_failed {
            fill(&mut client.hostname, previous.hostname.as_ref());
            fill(&mut client.network_name, previous.network_name.as_ref());
            fill(&mut client.tx_bytes, previous.tx_bytes.as_ref());
            fill(&mut client.rx_bytes, previous.rx_bytes.as_ref());
            if client.ipv6_addresses.is_empty() {
                client.ipv6_addresses.clone_from(&previous.ipv6_addresses);
            }
            if previous.client_type == client.client_type
                && previous.uplink_device_id == client.uplink_device_id
                && merge::is_of_link(
                    merge::uplink(client, &device_macs),
                    previous.uplink_device_mac.as_ref(),
                )
            {
                if (client.wireless.is_none() && previous.wireless.is_some())
                    || (client.uplink_device_mac.is_none() && previous.uplink_device_mac.is_some())
                    || (client.switch_port.is_none() && previous.switch_port.is_some())
                {
                    client.link_last_observed_at = Some(
                        previous
                            .link_last_observed_at
                            .unwrap_or(previous.updated_at),
                    );
                }
                fill(&mut client.wireless, previous.wireless.as_ref());
                fill(
                    &mut client.uplink_device_mac,
                    previous.uplink_device_mac.as_ref(),
                );
                fill(&mut client.switch_port, previous.switch_port.as_ref());
            }
            if !client.is_guest && previous.is_guest {
                client.is_guest = true;
                client.guest_auth.clone_from(&previous.guest_auth);
            }
        }
        if session_users_failed {
            if !client.use_fixedip && client.fixed_ip.is_none() {
                client.use_fixedip = previous.use_fixedip;
                client.fixed_ip = previous.fixed_ip;
            }
            client.blocked |= previous.blocked;
        }
    }
}

/// Carry last known session-merged device fields from the stored record onto
/// a fresh Integration device when the session devices fetch failed.
///
/// Mirrors `merge::merge_session_devices`: client count, WAN IPv6, uplink
/// MAC, and uplink port fill only when the fresh record left them unset,
/// and ports, radios, and IPv6 addresses only when Integration reported
/// none, so Integration-sourced values always win.
pub(super) fn session_device_fields(
    devices: &mut [Device],
    stored: impl Fn(&MacAddress) -> Option<Arc<Device>>,
) {
    for device in devices {
        let Some(previous) = stored(&device.mac) else {
            continue;
        };
        // An old zero would say that nobody has joined since it was read,
        // against a client list that can be newer than it.
        let clients = previous.client_count.filter(|count| *count > 0);
        fill(&mut device.client_count, clients.as_ref());
        fill(&mut device.wan_ipv6, previous.wan_ipv6.as_ref());
        fill(
            &mut device.uplink_device_mac,
            previous.uplink_device_mac.as_ref(),
        );
        fill(
            &mut device.uplink_port_idx,
            previous.uplink_port_idx.as_ref(),
        );
        fill(&mut device.uplink_medium, previous.uplink_medium.as_ref());
        if device.ports.is_empty() {
            device.ports.clone_from(&previous.ports);
        }
        if device.radios.is_empty() {
            device.radios.clone_from(&previous.radios);
        }
        if device.ipv6_addresses.is_empty() {
            device.ipv6_addresses.clone_from(&previous.ipv6_addresses);
        }
    }
}

/// Carry the delegated subnet each network last showed when the session
/// devices fetch, the only source of it, failed. Only a prefix delegated
/// from the same WAN carries: one from a static setup or another WAN is
/// not the subnet the network serves now.
pub(super) fn delegated_prefixes(
    networks: &mut [Network],
    stored: impl Fn(&EntityId) -> Option<Arc<Network>>,
) {
    let delegated = Some(Ipv6Mode::PrefixDelegation);
    for network in networks {
        if network.ipv6_mode != delegated {
            continue;
        }
        if let Some(previous) = stored(&network.id)
            && previous.ipv6_mode == delegated
            && previous.ipv6_wan_id == network.ipv6_wan_id
        {
            fill(&mut network.ipv6_prefix, previous.ipv6_prefix.as_ref());
        }
    }
}

/// Fill `slot` from `previous` only when the fresh record left it unset.
fn fill<T: Clone>(slot: &mut Option<T>, previous: Option<&T>) {
    if slot.is_none() {
        *slot = previous.cloned();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;

    use super::{delegated_prefixes, session_client_fields, session_device_fields};
    use crate::integration_types::{ClientResponse, DeviceResponse};
    use crate::model::{Client, ClientType, Device, MacAddress, Network};
    use crate::session::models::SessionClientEntry;

    const CLIENT_MAC: &str = "aa:bb:cc:dd:ee:ff";

    fn integration_client(client_type: &str) -> Client {
        Client::from(
            serde_json::from_value::<ClientResponse>(json!({
                "id": "c56a4180-65aa-42ec-a945-5fd21dec0538",
                "name": "Laptop",
                "type": client_type,
                "ipAddress": "10.0.0.50",
                "connectedAt": null,
                "macAddress": CLIENT_MAC,
                "access": {},
            }))
            .unwrap(),
        )
    }

    /// A stored client as a successful session merge leaves it.
    fn stored_wireless_client() -> Arc<Client> {
        let session = Client::from(
            serde_json::from_value::<SessionClientEntry>(json!({
                "_id": "client-1",
                "mac": CLIENT_MAC,
                "ip": "10.0.0.50",
                "hostname": "laptop.lan",
                "network": "Studio",
                "is_wired": false,
                "essid": "home",
                "ap_mac": "11:22:33:44:55:66",
                "tx_bytes": 1234,
                "rx_bytes": 5678,
            }))
            .unwrap(),
        );
        let mut stored = integration_client("WIRELESS");
        stored.hostname = session.hostname;
        stored.network_name = session.network_name;
        stored.tx_bytes = session.tx_bytes;
        stored.rx_bytes = session.rx_bytes;
        stored.wireless = session.wireless;
        stored.uplink_device_mac = session.uplink_device_mac;
        stored.use_fixedip = true;
        stored.fixed_ip = Some("10.0.0.50".parse().unwrap());
        stored.is_guest = true;
        stored.guest_auth = Some(crate::model::GuestAuth {
            authorized: true,
            method: None,
            expires_at: None,
            tx_bytes: None,
            rx_bytes: None,
            elapsed_minutes: None,
        });
        stored.blocked = true;
        Arc::new(stored)
    }

    fn integration_device() -> Device {
        Device::from(
            serde_json::from_value::<DeviceResponse>(json!({
                "id": "9b2f6c1e-7a3d-4c5b-8e9f-0a1b2c3d4e5f",
                "macAddress": "aa:bb:cc:00:00:01",
                "ipAddress": "10.0.0.2",
                "name": "Core Switch",
                "model": "USW-24",
                "state": "ONLINE",
                "supported": true,
                "firmwareVersion": null,
                "firmwareUpdatable": false,
                "features": [],
                "interfaces": {},
            }))
            .unwrap(),
        )
    }

    #[test]
    fn failed_session_clients_fetch_carries_merged_fields() {
        let stored = stored_wireless_client();
        let mut clients = vec![integration_client("WIRELESS")];

        session_client_fields(&mut clients, &[], true, false, |_| {
            Some(Arc::clone(&stored))
        });

        let client = &clients[0];
        assert_eq!(client.hostname.as_deref(), Some("laptop.lan"));
        assert_eq!(client.network_name.as_deref(), Some("Studio"));
        assert_eq!(client.tx_bytes, Some(1234));
        assert_eq!(client.rx_bytes, Some(5678));
        assert!(client.bandwidth.is_none(), "an old rate is not a live one");
        assert_eq!(
            client.wireless.as_ref().and_then(|w| w.ssid.as_deref()),
            Some("home")
        );
        assert_eq!(
            client.uplink_device_mac,
            Some(MacAddress::new("11:22:33:44:55:66"))
        );
        assert!(client.is_guest);
        assert!(
            client
                .guest_auth
                .as_ref()
                .is_some_and(|auth| auth.authorized)
        );
        assert!(
            !client.use_fixedip,
            "users fetch succeeded; nothing to carry"
        );
        assert_eq!(client.fixed_ip, None);
        assert!(!client.blocked, "the users fetch lists blocked clients");
    }

    #[test]
    fn repeated_failures_keep_the_original_link_observation_time() {
        let stored = stored_wireless_client();
        let mut first = [integration_client("WIRELESS")];
        session_client_fields(&mut first, &[], true, false, |_| Some(Arc::clone(&stored)));
        assert_eq!(first[0].link_last_observed_at, Some(stored.updated_at));
        first[0].updated_at = stored.updated_at + jiff::SignedDuration::from_mins(5);
        let mut second = [integration_client("WIRELESS")];
        session_client_fields(&mut second, &[], true, false, |_| {
            Some(Arc::new(first[0].clone()))
        });
        assert_eq!(second[0].link_last_observed_at, Some(stored.updated_at));
    }

    #[test]
    fn failed_session_users_fetch_carries_reservation() {
        let stored = stored_wireless_client();
        let mut clients = vec![integration_client("WIRELESS")];

        session_client_fields(&mut clients, &[], false, true, |_| {
            Some(Arc::clone(&stored))
        });

        let client = &clients[0];
        assert!(client.use_fixedip);
        assert_eq!(client.fixed_ip, Some("10.0.0.50".parse().unwrap()));
        assert!(client.blocked);
        assert_eq!(client.hostname, None, "clients fetch succeeded");
        assert!(!client.is_guest, "clients fetch succeeded");
    }

    #[test]
    fn changing_uplink_drops_old_link_fields_after_session_failure() {
        let mut stored = stored_wireless_client();
        let old = Arc::make_mut(&mut stored);
        old.uplink_device_id = Some("ap-old".into());
        old.switch_port = Some(4);
        let mut clients = [integration_client("WIRELESS")];
        clients[0].uplink_device_id = Some("ap-new".into());
        session_client_fields(&mut clients, &[], true, false, |_| {
            Some(Arc::clone(&stored))
        });
        assert_eq!(clients[0].hostname.as_deref(), Some("laptop.lan"));
        assert!(clients[0].wireless.is_none());
        assert_eq!(clients[0].uplink_device_mac, None);
        assert_eq!(clients[0].switch_port, None);
    }

    /// The uplink was not in the device list when the station was read, so
    /// the station's own switch and port stood in for it.
    #[test]
    fn a_port_of_another_switch_is_not_carried_to_the_uplink_once_it_is_known() {
        let mut uplink = integration_device();
        uplink.mac = MacAddress::new("aa:bb:cc:00:00:02");
        let mut stored = stored_wireless_client();
        let old = Arc::make_mut(&mut stored);
        old.uplink_device_id = Some(uplink.id.clone());
        old.uplink_device_mac = Some(MacAddress::new("aa:bb:cc:00:00:01"));
        old.switch_port = Some(7);
        let carried = |devices: &[Device]| {
            let mut clients = [integration_client("WIRELESS")];
            clients[0].uplink_device_id = Some(uplink.id.clone());
            session_client_fields(&mut clients, devices, true, false, |_| {
                Some(Arc::clone(&stored))
            });
            let [client] = clients;
            (
                client.uplink_device_mac,
                client.switch_port,
                client.wireless.is_some(),
            )
        };
        let known = std::slice::from_ref(&uplink);
        assert_eq!(carried(known), (None, None, false));
        let other = stored.uplink_device_mac.clone();
        assert_eq!(carried(&[]), (other, Some(7), true));
    }

    #[test]
    fn connection_type_change_drops_link_fields() {
        let stored = stored_wireless_client();
        let mut clients = vec![integration_client("WIRED")];

        session_client_fields(&mut clients, &[], true, false, |_| {
            Some(Arc::clone(&stored))
        });

        let client = &clients[0];
        assert_eq!(client.client_type, ClientType::Wired);
        assert_eq!(client.hostname.as_deref(), Some("laptop.lan"));
        assert!(client.wireless.is_none());
        assert_eq!(client.uplink_device_mac, None);
    }

    #[test]
    fn fresh_values_win_and_successful_fetches_carry_nothing() {
        let stored = stored_wireless_client();
        let mut clients = vec![integration_client("WIRELESS")];
        clients[0].hostname = Some("fresh.lan".into());

        session_client_fields(&mut clients, &[], true, true, |_| Some(Arc::clone(&stored)));
        assert_eq!(clients[0].hostname.as_deref(), Some("fresh.lan"));

        let mut untouched = vec![integration_client("WIRELESS")];
        session_client_fields(&mut untouched, &[], false, false, |_| {
            Some(Arc::clone(&stored))
        });
        assert_eq!(untouched[0].hostname, None);
        assert_eq!(untouched[0].tx_bytes, None);
    }

    #[test]
    fn failed_session_devices_fetch_carries_merged_fields() {
        let mut stored = integration_device();
        stored.client_count = Some(7);
        stored.uplink_device_mac = Some(MacAddress::new("11:22:33:44:55:66"));
        stored.uplink_port_idx = Some(4);
        let stored = Arc::new(stored);

        let mut devices = vec![integration_device()];
        devices[0].client_count = Some(9);
        session_device_fields(&mut devices, |_| Some(Arc::clone(&stored)));

        let device = &devices[0];
        assert_eq!(device.client_count, Some(9), "fresh value wins");
        assert_eq!(
            device.uplink_device_mac,
            Some(MacAddress::new("11:22:33:44:55:66"))
        );
        assert_eq!(device.uplink_port_idx, Some(4));
    }

    /// A site whose first client joins while the device list cannot be read.
    #[test]
    fn a_client_count_of_zero_is_not_carried() {
        let stored = |count| {
            let mut device = integration_device();
            device.client_count = Some(count);
            Arc::new(device)
        };
        for (previous, carried) in [(0, None), (7, Some(7))] {
            let mut devices = vec![integration_device()];
            session_device_fields(&mut devices, |_| Some(stored(previous)));
            assert_eq!(devices[0].client_count, carried);
        }
    }

    fn delegated(wan: &str, prefix: Option<&str>) -> Network {
        let details: crate::integration_types::NetworkDetailsResponse =
            serde_json::from_value(serde_json::json!({
                "id": "8a1e5f3c-2b4d-4e6f-9a0b-1c2d3e4f5a01", "name": "Home", "enabled": true,
                "management": "GATEWAY", "vlanId": 13, "metadata": {"origin": "USER_DEFINED"},
                "ipv6Configuration": {
                    "interfaceType": "PREFIX_DELEGATION",
                    "prefixDelegationWanInterfaceId": wan,
                    "clientAddressAssignment": {"slaacEnabled": true},
                },
            }))
            .expect("network");
        let mut network = Network::from(details);
        network.ipv6_prefix = prefix.map(String::from);
        network
    }

    #[test]
    fn a_delegated_prefix_carries_only_from_the_same_wan() {
        let primary = "5b1e5f3c-2b4d-4e6f-9a0b-1c2d3e4f5a55";
        let backup = "6b1e5f3c-2b4d-4e6f-9a0b-1c2d3e4f5a66";
        let stored = Arc::new(delegated(primary, Some("2001:db8:3fa::1/64")));

        let mut same = [delegated(primary, None)];
        delegated_prefixes(&mut same, |_| Some(Arc::clone(&stored)));
        assert_eq!(same[0].ipv6_prefix.as_deref(), Some("2001:db8:3fa::1/64"));

        let mut moved = [delegated(backup, None)];
        delegated_prefixes(&mut moved, |_| Some(Arc::clone(&stored)));
        assert_eq!(moved[0].ipv6_prefix, None);
    }
}
