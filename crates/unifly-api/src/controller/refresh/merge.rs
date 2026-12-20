use std::collections::HashMap;
use std::net::IpAddr;

use crate::model::{Client, Device, MacAddress};
use crate::session::models::{SessionClientEntry, SessionDevice, SessionUserEntry};

use crate::convert::{parse_ipv6_list, parse_wan_ipv6};

pub(super) fn merge_session_clients(
    clients: &mut [Client],
    session_clients: &[SessionClientEntry],
    session_users: &[SessionUserEntry],
) {
    if session_clients.is_empty() && session_users.is_empty() {
        return;
    }
    let mut stations = HashMap::new();
    let mut unique_ips = HashMap::<IpAddr, Option<&SessionClientEntry>>::new();
    for station in session_clients {
        if let Ok(mac) = MacAddress::try_new(&station.mac) {
            stations.insert(mac, station);
        }
        if let Some(ip) = station.ip.as_deref().and_then(|ip| ip.parse().ok()) {
            unique_ips
                .entry(ip)
                .and_modify(|found| *found = None)
                .or_insert(Some(station));
        }
    }
    let users: HashMap<_, _> = session_users
        .iter()
        .filter_map(|user| Some((MacAddress::try_new(&user.mac).ok()?, user)))
        .collect();

    for client in &mut *clients {
        // An Integration record without a MAC uses a UUID as its key. Only
        // those records can use an address, and only for a unique station.
        let (station, user) = if let Ok(mac) = MacAddress::try_new(client.mac.as_str()) {
            (stations.get(&mac).copied(), users.get(&mac))
        } else {
            let station = client.ip.and_then(|ip| *unique_ips.get(&ip)?);
            let user = station.and_then(|s| users.get(&MacAddress::try_new(&s.mac).ok()?));
            (station, user)
        };
        if let Some(station) = station {
            merge_station_fields(client, station);
        }
        if let Some(user) = user {
            client.use_fixedip = user.use_fixedip.unwrap_or(false);
            client.fixed_ip = user.fixed_ip.as_deref().and_then(|ip| ip.parse().ok());
        }
    }
    super::client_state::merge(clients, session_clients, session_users);
}

pub(super) fn merge_session_devices(devices: &mut [Device], session_devices: &[SessionDevice]) {
    if session_devices.is_empty() {
        return;
    }

    let session_by_mac: HashMap<&str, &SessionDevice> = session_devices
        .iter()
        .map(|device| (device.mac.as_str(), device))
        .collect();
    for device in devices {
        if let Some(legacy_device) = session_by_mac.get(device.mac.as_str()) {
            if device.client_count.is_none() {
                device.client_count = legacy_device
                    .num_sta
                    .and_then(|count| count.try_into().ok());
            }
            if device.wan_ipv6.is_none() {
                device.wan_ipv6 = parse_wan_ipv6(
                    legacy_device
                        .wan1
                        .as_ref()
                        .and_then(|wan| wan.ipv6.as_ref()),
                );
            }
            if device.ipv6_addresses.is_empty() {
                device.ipv6_addresses = parse_ipv6_list(legacy_device.ipv6.as_ref());
            }
            if device.ports.is_empty()
                || device.radios.is_empty()
                || device.uplink_device_mac.is_none()
                || device.uplink_port_idx.is_none()
                || device.uplink_medium.is_none()
            {
                let session_dev: Device = Device::from((*legacy_device).clone());
                if device.ports.is_empty() && !session_dev.ports.is_empty() {
                    device.ports = session_dev.ports;
                }
                if device.radios.is_empty() && !session_dev.radios.is_empty() {
                    device.radios = session_dev.radios;
                }
                if device.uplink_device_mac.is_none() {
                    device.uplink_device_mac = session_dev.uplink_device_mac;
                }
                if device.uplink_port_idx.is_none() {
                    device.uplink_port_idx = session_dev.uplink_port_idx;
                }
                if device.uplink_medium.is_none() {
                    device.uplink_medium = session_dev.uplink_medium;
                }
            }
        }
    }
}

fn merge_station_fields(client: &mut Client, session_client: &SessionClientEntry) {
    if client.tx_bytes.is_none() {
        client.tx_bytes = session_client
            .tx_bytes
            .and_then(|bytes| u64::try_from(bytes).ok());
    }
    if client.rx_bytes.is_none() {
        client.rx_bytes = session_client
            .rx_bytes
            .and_then(|bytes| u64::try_from(bytes).ok());
    }
    if client.hostname.is_none() {
        client.hostname.clone_from(&session_client.hostname);
    }
    if client.ipv6_addresses.is_empty() {
        client.ipv6_addresses = parse_ipv6_list(
            session_client
                .ipv6_addresses
                .iter()
                .chain(session_client.last_ipv6.iter()),
        );
    }
    if client.network_name.is_none() {
        client.network_name = session_client
            .network
            .clone()
            .filter(|name| !name.is_empty());
    }
    if client.wireless.is_none() {
        let session_client: Client = Client::from((*session_client).clone());
        client.wireless = session_client.wireless;
    }
    let session_is_wired = session_client.is_wired.unwrap_or(false);
    if client.uplink_device_mac.is_none() {
        let uplink = if session_is_wired {
            session_client.sw_mac.as_deref()
        } else {
            session_client.ap_mac.as_deref()
        };
        client.uplink_device_mac = uplink.map(MacAddress::new);
    }
    if client.switch_port.is_none() && session_is_wired {
        client.switch_port = session_client.sw_port.and_then(|p| u32::try_from(p).ok());
    }
}

#[cfg(test)]
mod tests;
