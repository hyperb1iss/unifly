//! The VPN tab's rows, put together from what the controller has
//! configured and the several places it says how each part is doing.

use std::collections::HashSet;
use std::sync::Arc;

use jiff::Timestamp;
use unifly_api::{
    Client, ClientType, EntityId, MagicSiteToSiteVpnConfig, RemoteAccessVpnServer, SiteToSiteVpn,
    VpnClientConnection, VpnClientProfile, VpnInventory, WireGuardPeer,
};

use crate::tui::screens::networks::list::Listed;
use crate::tui::screens::networks::subnet::Subnet;

use super::evidence::{Connected, Health, TunnelEvidence};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Server,
    /// Someone who may connect to a server, or who has.
    RemoteUser,
    SiteToSite,
    /// A connection the gateway makes to someone else's server.
    Client,
}

impl Kind {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Server => "Server",
            Self::RemoteUser => "Remote user",
            Self::SiteToSite => "Site-to-site",
            Self::Client => "Client",
        }
    }
}

/// Whether a part is up, as far as the controller says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum State {
    Up,
    Connecting,
    Down,
    /// Switched off in its settings.
    Off,
    /// A server that is on. `online` users are seen on it, and `all` says
    /// that nobody else can be.
    Serving {
        online: usize,
        all: bool,
    },
    /// A state the controller reports in words of its own.
    Other(String),
    Unknown,
}

impl State {
    /// A status word from the controller. Each protocol has its own set.
    pub(super) fn reported(word: Option<&str>) -> Self {
        let Some(word) = word.map(str::trim).filter(|word| !word.is_empty()) else {
            return Self::Unknown;
        };
        match word.to_ascii_lowercase().as_str() {
            "connected" | "up" | "established" | "installed" | "online" | "active" | "ok" => {
                Self::Up
            }
            "connecting" | "reconnecting" | "pending" | "starting" | "negotiating" => {
                Self::Connecting
            }
            "disconnected" | "down" | "offline" | "inactive" | "failed" | "error" => Self::Down,
            other => Self::Other(other.replace(['_', '-'], " ")),
        }
    }
}

#[derive(Debug, Clone)]
pub(in crate::tui::screens::networks) struct VpnRow {
    pub(super) id: EntityId,
    pub(super) kind: Kind,
    pub(super) name: String,
    pub(super) protocol: &'static str,
    pub(super) state: State,
    /// Where it is reached: a server's listening address, the far end of a
    /// tunnel or connection, a remote user's address on the VPN.
    pub(super) address: Option<String>,
    pub(super) subnets: Vec<String>,
    /// Bytes sent and received.
    pub(super) traffic: Option<(u64, u64)>,
    pub(super) up_since: Option<Timestamp>,
    pub(super) up_secs: Option<u64>,
    /// What only the detail has room for.
    pub(super) facts: Vec<(&'static str, String)>,
}

impl VpnRow {
    fn new(id: &EntityId, kind: Kind, name: String, protocol: &'static str) -> Self {
        Self {
            id: id.clone(),
            kind,
            name,
            protocol,
            state: State::Unknown,
            address: None,
            subnets: Vec::new(),
            traffic: None,
            up_since: None,
            up_secs: None,
            facts: Vec::new(),
        }
    }

    fn fact(&mut self, label: &'static str, value: Option<String>) {
        if let Some(value) = value.filter(|value| !value.is_empty()) {
            self.facts.push((label, value));
        }
    }
}

impl Listed for VpnRow {
    fn id(&self) -> &EntityId {
        &self.id
    }

    fn matches(&self, query: &str) -> bool {
        [
            self.name.as_str(),
            self.kind.label(),
            self.protocol,
            self.address.as_deref().unwrap_or_default(),
        ]
        .into_iter()
        .chain(self.subnets.iter().map(String::as_str))
        .any(|text| text.to_lowercase().contains(query))
    }
}

/// A protocol's name, from the controller's word for the kind of VPN.
pub(super) fn protocol(vpn_type: &str) -> &'static str {
    let vpn_type = vpn_type.to_ascii_lowercase();
    [
        ("wireguard", "WireGuard"),
        ("openvpn", "OpenVPN"),
        ("ipsec", "IPsec"),
        ("l2tp", "L2TP"),
        ("pptp", "PPTP"),
        ("uid", "Identity"),
        ("sdwan", "Site Magic"),
        ("teleport", "Teleport"),
        ("auto", "IPsec"),
    ]
    .into_iter()
    .find(|(word, _)| vpn_type.contains(word))
    .map_or("Other", |(_, name)| name)
}

/// The gateway's own addresses can be left to follow the WAN, which is
/// stored as `any`.
fn fixed_address(address: Option<&String>) -> Option<&String> {
    address.filter(|address| !address.eq_ignore_ascii_case("any"))
}

/// `wan` and `wan2` as the UniFi app writes them.
fn interface(name: Option<&String>) -> Option<String> {
    name.map(|name| name.to_uppercase())
}

fn with_port(address: Option<&String>, port: Option<u16>) -> Option<String> {
    match (address, port) {
        (Some(address), Some(port)) if address.contains(':') => Some(format!("[{address}]:{port}")),
        (Some(address), Some(port)) => Some(format!("{address}:{port}")),
        (Some(address), None) => Some(address.clone()),
        (None, Some(port)) => Some(format!("port {port}")),
        (None, None) => None,
    }
}

fn by_name<T>(items: &[T], name: impl Fn(&T) -> &str) -> Vec<&T> {
    let mut items: Vec<&T> = items.iter().collect();
    items.sort_by_cached_key(|item| name(item).to_lowercase());
    items
}

/// Every VPN of the site: each server over its users, the ones that are on
/// first, then the tunnels to other sites, then the gateway's own client
/// connections.
pub(super) fn build(
    vpn: &VpnInventory,
    clients: &[Arc<Client>],
    health: Health,
) -> Vec<Arc<VpnRow>> {
    let peers = vpn.peers.as_deref().unwrap_or_default();
    let connected = Connected::new(clients, peers, health);
    // A peer can come without its server, or name one that is not listed.
    // It gets no row then, so whoever is connected as it still needs one.
    let has_row = |peer: &&WireGuardPeer| {
        let server = peer.server_id.as_ref();
        server.is_some_and(|id| vpn.servers.iter().any(|server| server.id == *id))
    };
    let mut placed: HashSet<&EntityId> = peers
        .iter()
        .filter(has_row)
        .filter_map(|peer| connected.peers.get(&peer.id))
        .map(|client| &client.id)
        .collect();
    let on_subnet = |server: &RemoteAccessVpnServer, client: &Client| {
        let subnet = server.gateway_subnet.as_deref().and_then(Subnet::parse);
        subnet
            .zip(client.ip)
            .is_some_and(|(subnet, ip)| subnet.holds(ip))
    };
    // A user who fits no server may be on any of them.
    let everyone_is_placed = connected.complete
        && connected.users().all(|user| {
            placed.contains(&user.id) || vpn.servers.iter().any(|server| on_subnet(server, user))
        });
    let mut rows = Vec::new();
    let mut servers = by_name(&vpn.servers, |server| &server.name);
    servers.sort_by_key(|server| !server.enabled);
    for server in servers {
        let mut users: Vec<VpnRow> = by_name(peers, |peer| &peer.name)
            .into_iter()
            .filter(|peer| peer.server_id.as_ref() == Some(&server.id))
            .map(|peer| peer_row(peer, server, &connected))
            .collect();
        let configured = users.len();
        // Users of the other protocols are not listed anywhere, so only
        // the connected ones can be shown, by the address they were given.
        for client in by_name(&connected.clients, |client| client_name(client)) {
            if on_subnet(server, client) && placed.insert(&client.id) {
                users.push(user_row(client, Some(server)));
            }
        }
        rows.push(server_row(server, &users, configured, everyone_is_placed));
        rows.extend(users);
    }
    for client in by_name(&connected.clients, |client| client_name(client)) {
        if !placed.contains(&client.id) {
            rows.push(user_row(client, None));
        }
    }

    let evidence = TunnelEvidence::new(vpn, health);
    let mut tunnels: Vec<VpnRow> = vpn
        .site_to_site
        .iter()
        .map(|tunnel| tunnel_row(tunnel, &evidence))
        .chain(
            vpn.magic_site_to_site
                .iter()
                .flatten()
                .map(magic_tunnel_row),
        )
        .collect();
    tunnels.sort_by_cached_key(|row| row.name.to_lowercase());
    rows.extend(tunnels);
    rows.extend(
        by_name(&vpn.clients, |client| &client.name)
            .into_iter()
            .map(|profile| client_row(profile, vpn.connections.as_deref())),
    );
    rows.into_iter().map(Arc::new).collect()
}

fn server_row(
    server: &RemoteAccessVpnServer,
    users: &[VpnRow],
    configured: usize,
    everyone_is_placed: bool,
) -> VpnRow {
    let mut row = VpnRow::new(
        &server.id,
        Kind::Server,
        server.name.clone(),
        protocol(&server.vpn_type),
    );
    let online = users.iter().filter(|user| user.state == State::Up).count();
    row.state = if server.enabled {
        State::Serving {
            online,
            all: everyone_is_placed,
        }
    } else {
        State::Off
    };
    row.address = with_port(
        fixed_address(server.local_wan_ip.as_ref()),
        server.local_port,
    );
    row.subnets.extend(server.gateway_subnet.clone());
    row.fact("Interface", interface(server.interface.as_ref()));
    if configured > 0 {
        row.fact("Users", Some(format!("{configured} set up")));
    }
    row
}

fn peer_row(
    peer: &WireGuardPeer,
    server: &RemoteAccessVpnServer,
    connected: &Connected<'_>,
) -> VpnRow {
    let mut row = VpnRow::new(
        &peer.id,
        Kind::RemoteUser,
        peer.name.clone(),
        protocol(&server.vpn_type),
    );
    let client = connected.peers.get(&peer.id).copied();
    row.state = match client {
        Some(_) => State::Up,
        None if !server.enabled || connected.rules_out(peer) => State::Down,
        None => State::Unknown,
    };
    row.address.clone_from(&peer.interface_ip);
    row.subnets.clone_from(&peer.allowed_ips);
    row.fact("Server", Some(server.name.clone()));
    row.fact("IPv6", peer.interface_ipv6.clone());
    if let Some(client) = client {
        connected_client(&mut row, client);
    }
    row
}

fn client_name(client: &Client) -> &str {
    client
        .name
        .as_deref()
        .or(client.hostname.as_deref())
        .unwrap_or("Unnamed")
}

/// A connected user no list of peers names.
fn user_row(client: &Client, server: Option<&RemoteAccessVpnServer>) -> VpnRow {
    let kind = match (server, client.client_type) {
        (Some(server), _) => protocol(&server.vpn_type),
        (None, ClientType::Teleport) => "Teleport",
        (None, _) => "Other",
    };
    let mut row = VpnRow::new(
        &client.id,
        Kind::RemoteUser,
        client_name(client).to_owned(),
        kind,
    );
    row.state = State::Up;
    row.address = client.ip.map(|ip| ip.to_string());
    row.fact("Server", server.map(|server| server.name.clone()));
    connected_client(&mut row, client);
    row
}

fn connected_client(row: &mut VpnRow, client: &Client) {
    row.up_since = client.connected_at;
    row.traffic = client.tx_bytes.zip(client.rx_bytes);
}

fn tunnel_row(tunnel: &SiteToSiteVpn, evidence: &TunnelEvidence<'_>) -> VpnRow {
    let mut row = VpnRow::new(
        &tunnel.id,
        Kind::SiteToSite,
        tunnel.name.clone(),
        protocol(&tunnel.vpn_type),
    );
    let (state, association) = evidence.of(tunnel);
    row.state = state;
    row.address.clone_from(&tunnel.remote_host);
    row.subnets.clone_from(&tunnel.remote_vpn_subnets);
    if let Some(sa) = association {
        let bytes = |count: Option<i64>| count.and_then(|count| u64::try_from(count).ok());
        row.traffic = bytes(sa.tx_bytes).zip(bytes(sa.rx_bytes));
        row.up_secs = bytes(sa.uptime);
        row.fact(
            "IKE",
            sa.ike_version
                .as_ref()
                .map(|version| format!("version {}", version.trim_start_matches("IKEv"))),
        );
    }
    row.fact(
        "Local address",
        fixed_address(tunnel.local_ip.as_ref()).cloned(),
    );
    row.fact("Interface", interface(tunnel.interface.as_ref()));
    row
}

fn magic_tunnel_row(tunnel: &MagicSiteToSiteVpnConfig) -> VpnRow {
    let name = tunnel
        .name
        .as_ref()
        .or(tunnel.remote_site_name.as_ref())
        .cloned()
        .unwrap_or_else(|| "Unnamed".into());
    let mut row = VpnRow::new(&tunnel.id, Kind::SiteToSite, name, "Site Magic");
    row.state = if tunnel.enabled == Some(false) {
        State::Off
    } else {
        State::reported(tunnel.status.as_deref())
    };
    row.fact("Local site", tunnel.local_site_name.clone());
    row.fact("Remote site", tunnel.remote_site_name.clone());
    row
}

fn client_row(profile: &VpnClientProfile, connections: Option<&[VpnClientConnection]>) -> VpnRow {
    let mut row = VpnRow::new(
        &profile.id,
        Kind::Client,
        profile.name.clone(),
        protocol(&profile.vpn_type),
    );
    let connection = connections
        .unwrap_or_default()
        .iter()
        .find(|connection| connection.id == profile.id);
    row.state = if profile.enabled {
        State::reported(connection.and_then(|connection| connection.status.as_deref()))
    } else {
        State::Off
    };
    let remote = profile
        .server_address
        .as_ref()
        .or_else(|| connection?.remote_address.as_ref());
    row.address = with_port(remote, profile.server_port);
    let local = connection
        .and_then(|connection| connection.local_address.as_ref())
        .or(profile.local_address.as_ref());
    row.fact("VPN address", local.cloned());
    row.fact("User", profile.username.clone());
    row.fact("Interface", interface(profile.interface.as_ref()));
    row.fact(
        "Route distance",
        profile.route_distance.map(|distance| distance.to_string()),
    );
    row
}

#[cfg(test)]
mod tests;
