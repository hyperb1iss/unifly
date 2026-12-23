//! Which wireless clients are on each AP and SSID, worked out once per
//! snapshot, and how much of that the snapshot really knows. The details of
//! a client's link come from a read of their own, which can fail while the
//! list of clients itself is current.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use unifly_api::model::Bandwidth;
use unifly_api::{Client, ClientType, Device, EntityId, MacAddress};

use super::state::mean_health;

/// How current the clients' link details are.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Links {
    #[default]
    Current,
    /// Some were kept from an earlier refresh, as the last could not read
    /// them.
    Kept,
    /// There are clients, and not one has any yet.
    Unread,
}

/// What the clients on one SSID add up to.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct SsidClients {
    pub count: usize,
    pub health: Option<u8>,
    /// What they move right now, where any of them reports it.
    pub bandwidth: Option<Bandwidth>,
}

#[derive(Default)]
pub(super) struct Stations {
    by_ap: HashMap<MacAddress, Vec<Arc<Client>>>,
    by_ssid: HashMap<String, SsidClients>,
    /// MACs of the site's devices by ID.
    macs: HashMap<EntityId, MacAddress>,
    /// Whether every client is on an AP, or on an SSID, known here. While
    /// one is not, an AP or SSID that shows nobody may still have it.
    pub all_on_aps: bool,
    pub all_on_ssids: bool,
    pub links: Links,
}

/// Whether `client` is on the air. A blocked one with no link is only
/// remembered by the controller.
pub(super) fn on_air(client: &Client) -> bool {
    client.client_type == ClientType::Wireless && (client.wireless.is_some() || !client.blocked)
}

impl Stations {
    pub(super) fn new(clients: &[Arc<Client>], devices: &[Arc<Device>]) -> Self {
        let mut stations = Self {
            macs: devices
                .iter()
                .map(|device| (device.id.clone(), device.mac.clone()))
                .collect(),
            all_on_aps: true,
            all_on_ssids: true,
            ..Self::default()
        };
        let known: HashSet<&MacAddress> = devices.iter().map(|device| &device.mac).collect();
        let mut by_ssid: HashMap<&str, Vec<&Arc<Client>>> = HashMap::new();
        let (mut any, mut any_read, mut any_kept) = (false, false, false);
        for client in clients.iter().filter(|client| on_air(client)) {
            any = true;
            any_read |= client.wireless.is_some();
            any_kept |= client.link_last_observed_at.is_some();
            let macs: Vec<MacAddress> = stations.ap_macs(client).cloned().collect();
            stations.all_on_aps &= macs.iter().any(|mac| known.contains(mac));
            for mac in macs {
                let on_ap = stations.by_ap.entry(mac).or_default();
                on_ap.push(Arc::clone(client));
            }
            let wireless = client.wireless.as_ref();
            match wireless.and_then(|wireless| wireless.ssid.as_deref()) {
                Some(ssid) => by_ssid.entry(ssid).or_default().push(client),
                None => stations.all_on_ssids = false,
            }
        }
        stations.by_ssid = by_ssid
            .into_iter()
            .map(|(ssid, clients)| (ssid.to_owned(), SsidClients::of(&clients)))
            .collect();
        stations.links = match (any, any_read) {
            (true, false) => Links::Unread,
            _ if any_kept => Links::Kept,
            _ => Links::Current,
        };
        stations
    }

    /// The MACs `client` gives for its AP: its uplink's, by MAC or by ID,
    /// and its BSSID where that is another one.
    pub(super) fn ap_macs<'a>(
        &'a self,
        client: &'a Client,
    ) -> impl Iterator<Item = &'a MacAddress> + use<'a> {
        let by_id = || self.macs.get(client.uplink_device_id.as_ref()?);
        let uplink = client.uplink_device_mac.as_ref().or_else(by_id);
        let wireless = client.wireless.as_ref();
        let bssid = wireless.and_then(|wireless| wireless.bssid.as_ref());
        uplink
            .into_iter()
            .chain(bssid.filter(move |mac| Some(*mac) != uplink))
    }

    pub(super) fn on_ap(&self, mac: &MacAddress) -> &[Arc<Client>] {
        self.by_ap.get(mac).map_or(&[], Vec::as_slice)
    }

    pub(super) fn on_ssid(&self, name: &str) -> SsidClients {
        self.by_ssid.get(name).copied().unwrap_or_default()
    }
}

impl SsidClients {
    fn of(clients: &[&Arc<Client>]) -> Self {
        let rates = clients.iter().filter_map(|client| client.bandwidth);
        Self {
            count: clients.len(),
            health: mean_health(clients.iter().copied()),
            bandwidth: rates.reduce(|sum, client| Bandwidth {
                tx_bytes_per_sec: sum.tx_bytes_per_sec.saturating_add(client.tx_bytes_per_sec),
                rx_bytes_per_sec: sum.rx_bytes_per_sec.saturating_add(client.rx_bytes_per_sec),
            }),
        }
    }
}
