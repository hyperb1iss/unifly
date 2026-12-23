//! A site's VPNs and their state, read together.

use serde_json::Value;

use super::{
    magic_site_to_site_vpn_config_from_raw, remote_access_vpn_server_from_raw,
    site_to_site_vpn_from_raw, vpn_client_connection_from_raw, vpn_client_profile_from_raw,
    wireguard_peer_from_raw,
};
use crate::controller::Controller;
use crate::controller::support::require_session;
use crate::core_error::CoreError;
use crate::error::Error;
use crate::model::{IpsecSa, VpnInventory};

impl Controller {
    /// Every VPN the site has configured, with the state the controller
    /// reports for it. Servers, tunnels, and client profiles all sit in one
    /// collection, which is read once and has to answer. The live reads
    /// each belong to one controller version or another, so one that fails
    /// leaves its list `None`.
    pub async fn vpn_inventory(&self) -> Result<VpnInventory, CoreError> {
        #[cfg(feature = "demo")]
        if let Some(demo) = self.demo_runtime() {
            return Ok(demo.with(|sim| sim.vpn_inventory()));
        }
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        let (configured, peers, connections, ipsec_sas, magic) = tokio::join!(
            session.list_network_conf(),
            session.list_all_wireguard_peers(),
            session.list_vpn_client_connections(),
            session.ipsec_sa_if_listed(),
            session.list_magic_site_to_site_vpn_configs(),
        );
        Ok(inventory_from_raw(
            &configured?,
            answered("WireGuard peers", peers).as_deref(),
            answered("VPN client connections", connections).as_deref(),
            answered("IPsec security associations", ipsec_sas).flatten(),
            answered("Site Magic tunnels", magic).as_deref(),
        ))
    }
}

fn answered<T>(what: &str, read: Result<T, Error>) -> Option<T> {
    read.inspect_err(|error| tracing::debug!(%error, "could not read {what}"))
        .ok()
}

pub(crate) fn inventory_from_raw(
    configured: &[Value],
    peers: Option<&[Value]>,
    connections: Option<&[Value]>,
    ipsec_sas: Option<Vec<IpsecSa>>,
    magic: Option<&[Value]>,
) -> VpnInventory {
    VpnInventory {
        servers: parsed(configured, remote_access_vpn_server_from_raw),
        site_to_site: parsed(configured, site_to_site_vpn_from_raw),
        clients: parsed(configured, vpn_client_profile_from_raw),
        peers: peers.and_then(|raw| {
            readable("WireGuard peers", raw, |peer| {
                wireguard_peer_from_raw(peer, None)
            })
            .ok()
        }),
        connections: connections.and_then(|raw| {
            readable(
                "VPN client connections",
                raw,
                vpn_client_connection_from_raw,
            )
            .ok()
        }),
        ipsec_sas,
        magic_site_to_site: magic.and_then(|raw| {
            readable(
                "Site Magic tunnels",
                raw,
                magic_site_to_site_vpn_config_from_raw,
            )
            .ok()
        }),
    }
}

fn parsed<T>(raw: &[Value], parse: impl Fn(&Value) -> Option<T>) -> Vec<T> {
    raw.iter().filter_map(parse).collect()
}

/// The same for a live read, where rows that all fail to parse mean the
/// controller uses a shape this client does not know.
pub(super) fn readable<T>(
    what: &str,
    raw: &[Value],
    parse: impl Fn(&Value) -> Option<T>,
) -> Result<Vec<T>, CoreError> {
    let rows = parsed(raw, parse);
    if rows.is_empty() && !raw.is_empty() {
        return Err(CoreError::Internal(format!(
            "the controller lists {} {what} in a shape unifly does not know",
            raw.len()
        )));
    }
    let unread = raw.len() - rows.len();
    if unread > 0 {
        tracing::warn!(unread, "left out {what} in a shape unifly does not know");
    }
    Ok(rows)
}
