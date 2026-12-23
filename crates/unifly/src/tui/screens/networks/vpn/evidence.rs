//! Which VPN a connected client, an IPsec association, or a count is
//! about. The controller reports the three apart from the VPNs, and more
//! than one VPN can fit. Then none is picked: a VPN that may be up is not
//! shown as down, nor the other way round.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;

use unifly_api::{
    Client, ClientType, EntityId, HealthSummary, IpsecSa, SiteToSiteVpn, VpnInventory,
    WireGuardPeer,
};

use super::rows::{State, protocol};

/// The VPN counts in site health.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Health {
    users: Option<usize>,
    tunnels_up: Option<usize>,
    tunnels_down: Option<usize>,
}

impl Health {
    pub(super) fn of(summaries: &[HealthSummary]) -> Self {
        let Some(vpn) = summaries
            .iter()
            .find(|summary| summary.subsystem.eq_ignore_ascii_case("vpn"))
        else {
            return Self::default();
        };
        let count = |key: &str| {
            let count = vpn.extra.get(key)?.as_u64()?;
            usize::try_from(count).ok()
        };
        Self {
            users: count("remote_user_num_active"),
            tunnels_up: count("site_to_site_num_active"),
            tunnels_down: count("site_to_site_num_inactive"),
        }
    }
}

fn address(text: Option<&String>) -> Option<IpAddr> {
    text?.split('/').next()?.trim().parse().ok()
}

fn peer_addresses(peer: &WireGuardPeer) -> impl Iterator<Item = IpAddr> {
    [&peer.interface_ip, &peer.interface_ipv6]
        .into_iter()
        .filter_map(|given| address(given.as_ref()))
}

/// Who is connected to the site's servers.
pub(super) struct Connected<'a> {
    pub(super) clients: Vec<&'a Client>,
    /// The peers that are connected, by the address each was given.
    pub(super) peers: HashMap<&'a EntityId, &'a Client>,
    /// Site health counts as many users as the client list has, so one who
    /// is not on it is not connected.
    pub(super) complete: bool,
}

impl<'a> Connected<'a> {
    pub(super) fn new(
        clients: &'a [Arc<Client>],
        peers: &'a [WireGuardPeer],
        health: Health,
    ) -> Self {
        let clients: Vec<&Client> = clients
            .iter()
            .map(AsRef::as_ref)
            .filter(|client| matches!(client.client_type, ClientType::Vpn | ClientType::Teleport))
            .collect();
        let peers = peers
            .iter()
            .filter_map(|peer| {
                let client = clients.iter().find(|client| {
                    peer_addresses(peer).any(|address| client.has_address(address))
                })?;
                Some((&peer.id, *client))
            })
            .collect();
        let mut connected = Self {
            clients,
            peers,
            complete: false,
        };
        connected.complete = health.users == Some(connected.users().count());
        connected
    }

    /// The users of the site's own servers. Teleport has none of them, and
    /// site health counts it apart.
    pub(super) fn users(&self) -> impl Iterator<Item = &'a Client> {
        self.clients
            .iter()
            .copied()
            .filter(|client| client.client_type == ClientType::Vpn)
    }

    /// Whether a peer that no client was matched to is offline for sure:
    /// every user is known, and none of them can be this one. A user on
    /// another address is not, but one whose address is missing, or of a
    /// kind the peer has none of, might be.
    pub(super) fn rules_out(&self, peer: &WireGuardPeer) -> bool {
        self.complete
            && self.users().all(|user| {
                let is_another_peer = self.peers.values().any(|known| known.id == user.id);
                is_another_peer
                    || user.primary_address().is_some_and(|own| {
                        peer_addresses(peer).any(|given| given.is_ipv4() == own.is_ipv4())
                    })
            })
    }
}

/// What says whether the tunnels to other sites are up.
pub(super) struct TunnelEvidence<'a> {
    /// The IPsec tunnels that are on.
    ipsec: Vec<&'a SiteToSiteVpn>,
    associations: Option<&'a [IpsecSa]>,
    health: Health,
    /// How many tunnels are on, of every kind.
    on: usize,
}

impl<'a> TunnelEvidence<'a> {
    pub(super) fn new(vpn: &'a VpnInventory, health: Health) -> Self {
        let on = || vpn.site_to_site.iter().filter(|tunnel| tunnel.enabled);
        let magic = vpn.magic_site_to_site.iter().flatten();
        Self {
            ipsec: on().filter(|tunnel| is_ipsec(tunnel)).collect(),
            associations: vpn.ipsec_sas.as_deref(),
            health,
            on: on().count() + magic.filter(|tunnel| tunnel.enabled != Some(false)).count(),
        }
    }

    /// A tunnel's state, and the association it was read from.
    pub(super) fn of(&self, tunnel: &SiteToSiteVpn) -> (State, Option<&'a IpsecSa>) {
        if !tunnel.enabled {
            return (State::Off, None);
        }
        // The list answers for IPsec alone.
        let Some(associations) = self.associations.filter(|_| is_ipsec(tunnel)) else {
            return (self.counted(), None);
        };
        let mut may_be = false;
        for association in associations {
            match self.belongs(association, tunnel) {
                // An association with no state of its own still means a tunnel.
                Some(true) if association.state.is_none() => return (State::Up, Some(association)),
                Some(true) => {
                    let state = State::reported(association.state.as_deref());
                    return (state, Some(association));
                }
                Some(false) => {}
                None => may_be = true,
            }
        }
        (if may_be { State::Unknown } else { State::Down }, None)
    }

    /// Whether an association is this tunnel's, or `None` when that cannot
    /// be told. Its name settles it, then its far end, as long as only one
    /// tunnel has that name or far end.
    fn belongs(&self, association: &IpsecSa, tunnel: &SiteToSiteVpn) -> Option<bool> {
        let far_end = |tunnel: &SiteToSiteVpn| address(tunnel.remote_host.as_ref());
        let remote = address(association.remote_ip.as_ref());
        let named = |tunnel: &SiteToSiteVpn| association.name.as_ref() == Some(&tunnel.name);
        let ends_there = |tunnel: &SiteToSiteVpn| remote.is_some() && far_end(tunnel) == remote;
        let clues: [&dyn Fn(&SiteToSiteVpn) -> bool; 2] = [&named, &ends_there];
        for fits in clues {
            match self.ipsec.iter().filter(|other| fits(other)).count() {
                0 => {}
                1 => return Some(fits(tunnel)),
                _ => return if fits(tunnel) { None } else { Some(false) },
            }
        }
        // A far end set up as a host name has an address nobody looked up.
        (remote.is_some() && far_end(tunnel).is_some()).then_some(false)
    }

    /// What the counts say of any one tunnel, which is something only when
    /// they cover every tunnel and all of those are in the same state.
    fn counted(&self) -> State {
        match (self.health.tunnels_up, self.health.tunnels_down) {
            (Some(up), Some(0)) if up == self.on => State::Up,
            (Some(0), Some(down)) if down == self.on => State::Down,
            _ => State::Unknown,
        }
    }
}

fn is_ipsec(tunnel: &SiteToSiteVpn) -> bool {
    protocol(&tunnel.vpn_type) == "IPsec"
}
