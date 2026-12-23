//! The site as the map draws it: which device hangs under which, and how
//! many clients each one serves.
//!
//! A device hangs under the one it reports as its uplink
//! (`uplink_device_mac`, falling back to `uplink_device_id`). A gateway is
//! where the network starts, so it needs none. Any other device without a
//! usable uplink is a stray: it is kept apart instead of being guessed
//! under the gateway.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use unifly_api::{
    Client, ClientType, Device, DeviceState, DeviceType, EntityId, MacAddress, PortState,
    UplinkMedium,
};

use super::face::Level;
use super::layout::{Map, lay_out};
use super::panel;
use crate::tui::search::address_matches;

/// How a device reaches its parent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LinkKind {
    /// Wired uplink, or an uplink whose medium the controller did not report.
    Wired,
    /// Wireless uplink as reported by the controller.
    Mesh,
}

/// Devices and clients, indexed by position in the device list.
#[derive(Default)]
pub(super) struct Site {
    pub devices: Arc<Vec<Arc<Device>>>,
    clients: Arc<Vec<Arc<Client>>>,
    uplinks: Vec<Option<(usize, LinkKind)>>,
    children: Vec<Vec<usize>>,
    /// Gateways with no uplink of their own.
    pub gateways: Vec<usize>,
    /// Devices whose uplink is unknown, with whatever hangs under them.
    pub strays: Vec<usize>,
    /// Client list positions by the device each client attaches to.
    attached: Vec<Vec<usize>>,
    /// Whether some connected client is on no device known here, so a
    /// device that shows none may still have it.
    unplaced: bool,
    /// Columns the widest client on any device takes in the panel.
    pub client_width: usize,
    /// The maps of this very site drawn so far, by level and width.
    maps: RefCell<Vec<(Level, i32, Arc<Map>)>>,
}

impl Site {
    pub(super) fn set_devices(&mut self, devices: &Arc<Vec<Arc<Device>>>) {
        self.devices = Arc::clone(devices);
        self.uplinks = resolve_uplinks(devices);

        let mut children = vec![Vec::new(); devices.len()];
        let (mut gateways, mut strays) = (Vec::new(), Vec::new());
        for (index, uplink) in self.uplinks.iter().enumerate() {
            match uplink {
                Some((parent, _)) => children[*parent].push(index),
                None if devices[index].device_type == DeviceType::Gateway => gateways.push(index),
                None => strays.push(index),
            }
        }
        for list in children.iter_mut().chain([&mut gateways, &mut strays]) {
            list.sort_by_cached_key(|index| {
                let device = &devices[*index];
                (type_rank(device.device_type), full_name(device))
            });
        }
        self.children = children;
        self.gateways = gateways;
        self.strays = strays;
        self.attach_clients();
    }

    pub(super) fn set_clients(&mut self, clients: &Arc<Vec<Arc<Client>>>) {
        self.clients = Arc::clone(clients);
        self.attach_clients();
    }

    /// File every client under the device it attaches to: by uplink MAC,
    /// else uplink ID, else, for a wireless client reporting neither, by
    /// BSSID.
    fn attach_clients(&mut self) {
        let (by_mac, by_id) = lookups(&self.devices);
        let mut attached = vec![Vec::new(); self.devices.len()];
        let (mut unplaced, mut client_width) = (false, 1);
        for (index, client) in self.clients.iter().enumerate() {
            let bssid = || client.wireless.as_ref()?.bssid.as_ref();
            let device = match (&client.uplink_device_mac, &client.uplink_device_id) {
                (Some(mac), _) => by_mac.get(mac.as_str()),
                (None, Some(id)) => by_id.get(id),
                (None, None) => bssid().and_then(|mac| by_mac.get(mac.as_str())),
            };
            if let Some(device) = device {
                attached[*device].push(index);
                client_width = client_width.max(panel::client_width(client));
            } else {
                // A VPN client is on no device, and neither is a blocked
                // one the controller only remembers.
                let remote = [ClientType::Vpn, ClientType::Teleport];
                unplaced |= !remote.contains(&client.client_type) && !client.blocked;
            }
        }
        for list in &mut attached {
            list.sort_by_cached_key(|index| {
                let client = &self.clients[*index];
                (client.switch_port, client_name(client).to_lowercase())
            });
        }
        self.attached = attached;
        self.unplaced = unplaced;
        self.client_width = client_width;
        self.maps.get_mut().clear();
    }

    /// The map at `level` in at most `columns` columns. It is laid out once
    /// and lasts until the site changes or the map gets another width.
    pub(super) fn map(&self, level: Level, columns: i32) -> Arc<Map> {
        let mut maps = self.maps.borrow_mut();
        maps.retain(|(_, width, _)| *width == columns);
        if let Some((.., map)) = maps.iter().find(|(at, ..)| *at == level) {
            return Arc::clone(map);
        }
        let map = Arc::new(lay_out(self, level, columns));
        maps.push((level, columns, Arc::clone(&map)));
        map
    }

    pub(super) fn uplink(&self, index: usize) -> Option<(usize, LinkKind)> {
        self.uplinks.get(index).copied().flatten()
    }

    pub(super) fn children(&self, index: usize) -> &[usize] {
        self.children.get(index).map_or(&[], Vec::as_slice)
    }

    /// `index` and the devices between it and the top of its tree.
    pub(super) fn path_up(&self, index: usize) -> Vec<usize> {
        std::iter::successors(Some(index), |at| self.uplink(*at).map(|(parent, _)| parent))
            .collect()
    }

    /// The clients attached to a device, by port and then by name.
    pub(super) fn clients_of(&self, index: usize) -> impl ExactSizeIterator<Item = &Arc<Client>> {
        self.attached
            .get(index)
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .map(|client| &self.clients[*client])
    }

    /// The longest list [`Self::clients_of`] returns for any device.
    pub(super) fn most_clients(&self) -> usize {
        self.attached.iter().map(Vec::len).max().unwrap_or(0)
    }

    /// The devices a lowercased `query` names, by name, model, IP, or MAC.
    /// Where it names none, the ones serving a client it does, which is how
    /// to see where a client is connected.
    pub(super) fn find(&self, query: &str) -> Found {
        let named = |index: &usize| {
            let device = &self.devices[*index];
            full_name(device).to_lowercase().contains(query)
                || given(device.model.as_ref())
                    .is_some_and(|model| model.to_lowercase().contains(query))
                || address_matches(device.addresses(), query)
                || mac_matches(&device.mac, query)
        };
        let serves = |index: &usize| {
            self.clients_of(*index)
                .any(|client| client_matches(client, query))
        };
        let devices: Vec<usize> = (0..self.devices.len()).filter(named).collect();
        if !devices.is_empty() {
            return Found {
                devices,
                by_client: false,
            };
        }
        let devices: Vec<usize> = (0..self.devices.len()).filter(serves).collect();
        Found {
            by_client: !devices.is_empty(),
            devices,
        }
    }

    /// Clients on a device and on every device under it.
    fn clients_below(&self, index: usize) -> usize {
        let below = self.children(index).iter();
        self.attached[index].len() + below.map(|child| self.clients_below(*child)).sum::<usize>()
    }

    /// How many clients a device serves: the controller's own count, else
    /// the ones the client list places on it. A gateway carries every
    /// client under it. `None` when neither source says, or when a client
    /// the list does not place could make the count wrong.
    pub(super) fn client_count(&self, index: usize) -> Option<usize> {
        let device = self.devices.get(index)?;
        if let Some(count) = device.client_count {
            return usize::try_from(count).ok();
        }
        if self.attached.iter().all(Vec::is_empty) {
            return None;
        }
        if device.device_type != DeviceType::Gateway {
            let count = self.attached[index].len();
            return (count > 0 || !self.unplaced).then_some(count);
        }
        // A device with no known uplink may hang under the gateway too.
        let stray = self.strays.iter().any(|each| self.clients_below(*each) > 0);
        (!stray && !self.unplaced).then(|| self.clients_below(index))
    }

    /// Whether the client list has anyone on it.
    pub(super) fn has_clients(&self) -> bool {
        !self.clients.is_empty()
    }

    /// Clients on the whole site, once anything has reported them.
    pub(super) fn total_clients(&self) -> Option<usize> {
        if !self.clients.is_empty() {
            return Some(self.clients.len());
        }
        self.gateways
            .first()
            .and_then(|gateway| self.client_count(*gateway))
    }

    /// The speed a device's wired uplink negotiated, read off the port it
    /// is plugged into.
    pub(super) fn link_speed(&self, index: usize) -> Option<u32> {
        let (parent, _) = self.uplink(index)?;
        let plugged = self.uplink_port(index)?;
        self.devices[parent]
            .ports
            .iter()
            .find(|port| port.index == plugged && port.state == PortState::Up)?
            .speed_mbps
    }

    /// The port on its parent a device is plugged into, when reported.
    pub(super) fn uplink_port(&self, index: usize) -> Option<u32> {
        match self.uplink(index)? {
            (_, LinkKind::Wired) => self.devices[index].uplink_port_idx,
            (_, LinkKind::Mesh) => None,
        }
    }
}

/// Devices a search found.
pub(super) struct Found {
    pub devices: Vec<usize>,
    /// Whether they were found by the clients they serve.
    pub by_client: bool,
}

impl Found {
    pub(super) fn summary(&self) -> String {
        match (self.devices.len(), self.by_client) {
            (0, _) => "no match".to_owned(),
            (1, false) => "1 match".to_owned(),
            (count, false) => format!("{count} matches"),
            (1, true) => "client on 1 device".to_owned(),
            (count, true) => format!("clients on {count} devices"),
        }
    }
}

type Lookups<'a> = (HashMap<&'a str, usize>, HashMap<&'a EntityId, usize>);

/// Device positions by MAC and by ID.
fn lookups(devices: &[Arc<Device>]) -> Lookups<'_> {
    let indexed = || devices.iter().enumerate();
    (
        indexed()
            .map(|(at, each)| (each.mac.as_str(), at))
            .collect(),
        indexed().map(|(at, each)| (&each.id, at)).collect(),
    )
}

/// Each device's parent and link kind, with loops cut.
fn resolve_uplinks(devices: &[Arc<Device>]) -> Vec<Option<(usize, LinkKind)>> {
    let (by_mac, by_id) = lookups(devices);
    let mut uplinks: Vec<Option<(usize, LinkKind)>> = devices
        .iter()
        .enumerate()
        .map(|(index, device)| {
            let mac = device.uplink_device_mac.as_ref();
            let id = device.uplink_device_id.as_ref();
            let parent = mac
                .and_then(|mac| by_mac.get(mac.as_str()))
                .or_else(|| id.and_then(|id| by_id.get(id)))
                .copied()
                .filter(|parent| *parent != index)?;
            // Trust the medium the controller reports. When it is unknown,
            // draw a plain link rather than guessing at mesh.
            let kind = if device.uplink_medium == Some(UplinkMedium::Wireless) {
                LinkKind::Mesh
            } else {
                LinkKind::Wired
            };
            Some((parent, kind))
        })
        .collect();

    // Bad data can describe a loop; cut it where the walk first repeats.
    for start in 0..uplinks.len() {
        let mut seen = vec![false; uplinks.len()];
        seen[start] = true;
        let mut cursor = start;
        while let Some((parent, _)) = uplinks[cursor] {
            if seen[parent] {
                uplinks[cursor] = None;
                break;
            }
            seen[parent] = true;
            cursor = parent;
        }
    }
    uplinks
}

fn type_rank(device_type: DeviceType) -> u8 {
    match device_type {
        DeviceType::Gateway => 0,
        DeviceType::Switch => 1,
        DeviceType::AccessPoint => 2,
        _ => 3,
    }
}

fn given(name: Option<&String>) -> Option<&str> {
    name.map(|name| name.trim()).filter(|name| !name.is_empty())
}

/// A device's name, or its MAC while it has none.
pub(super) fn full_name(device: &Device) -> String {
    given(device.name.as_ref()).map_or_else(|| device.mac.to_string(), str::to_owned)
}

pub(super) fn client_name(client: &Client) -> String {
    given(client.name.as_ref())
        .or_else(|| given(client.hostname.as_ref()))
        .map_or_else(|| client.mac.to_string(), str::to_owned)
}

/// Whether a lowercased `query` names a client, by name, IP, or MAC.
pub(super) fn client_matches(client: &Client, query: &str) -> bool {
    client_name(client).to_lowercase().contains(query)
        || address_matches(client.addresses(), query)
        || mac_matches(&client.mac, query)
}

/// Whether a lowercased `query` is part of a MAC. The start of a name is
/// often a hex pair as well, and most sites hold every pair somewhere, so
/// it takes more than one.
fn mac_matches(mac: &MacAddress, query: &str) -> bool {
    query.len() > 2 && mac.as_str().contains(query)
}

pub(super) fn kind_label(device_type: DeviceType) -> &'static str {
    match device_type {
        DeviceType::Gateway => "gateway",
        DeviceType::Switch => "switch",
        DeviceType::AccessPoint => "access point",
        _ => "device",
    }
}

/// What is out of the ordinary about a device, or `None` while it is
/// online.
pub(super) fn trouble(state: DeviceState) -> Option<&'static str> {
    Some(match state {
        DeviceState::Online => return None,
        DeviceState::Offline => "offline",
        DeviceState::PendingAdoption => "not adopted",
        DeviceState::Updating => "updating",
        DeviceState::GettingReady => "starting",
        DeviceState::Adopting => "adopting",
        DeviceState::Deleting => "removing",
        DeviceState::ConnectionInterrupted => "interrupted",
        DeviceState::Isolated => "isolated",
        _ => "state unknown",
    })
}
