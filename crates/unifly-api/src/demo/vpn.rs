// ── Demo VPN state: what is connected, and restarting a connection ──

use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

use super::config::not_found;
use super::fleet::vpn::SOUNDSTAGE_IP;
use super::rng::{from_u64, to_u64};
use super::sim::{Delta, Pending, Simulation};
use crate::controller::vpn_inventory_from_raw;
use crate::core_error::CoreError;
use crate::demo::catalog::WAN_IP;
use crate::model::{ClientType, EntityId, EventCategory, EventSeverity, IpsecSa, VpnInventory};

/// Ticks a restarted connection takes to come up.
const DIAL_TICKS: u64 = 8;
/// How long the site-to-site tunnel had been up at launch.
const TUNNEL_UPTIME: SignedDuration = SignedDuration::from_hours(83);
/// The tunnel's typical rates, received and sent, in bytes per second.
const TUNNEL_RATES: (f64, f64) = (410_000.0, 165_000.0);

fn text<'a>(record: &'a Value, key: &str) -> &'a str {
    record.get(key).and_then(Value::as_str).unwrap_or_default()
}

impl Simulation {
    pub(crate) fn vpn_inventory(&self) -> VpnInventory {
        let vpn = &self.fleet.vpn;
        vpn_inventory_from_raw(
            &vpn.configured,
            Some(&vpn.peers),
            Some(&vpn.connections),
            Some(vec![self.tunnel()]),
            Some(&[]),
        )
    }

    fn tunnel(&self) -> IpsecSa {
        let up = TUNNEL_UPTIME.as_secs() + i64::try_from(self.tick).unwrap_or(0);
        let moved = |rate: f64| {
            i64::try_from(to_u64(rate * from_u64(up.unsigned_abs()))).unwrap_or(i64::MAX)
        };
        IpsecSa {
            name: Some("Soundstage B".into()),
            remote_ip: Some(SOUNDSTAGE_IP.into()),
            local_ip: Some(WAN_IP.into()),
            state: Some("ESTABLISHED".into()),
            tx_bytes: Some(moved(TUNNEL_RATES.1)),
            rx_bytes: Some(moved(TUNNEL_RATES.0)),
            uptime: Some(up),
            ike_version: Some("2".into()),
            extra: serde_json::Map::new(),
        }
    }

    /// The VPN part of site health, as `stat/health` spells it.
    pub(super) fn vpn_health(&self) -> Value {
        let (users, tx, rx) = self
            .fleet
            .clients
            .iter()
            .map(|demo| &demo.client)
            .filter(|client| client.client_type == ClientType::Vpn)
            .fold((0u32, 0u64, 0u64), |(users, tx, rx), client| {
                (
                    users + 1,
                    tx + client.tx_bytes.unwrap_or(0),
                    rx + client.rx_bytes.unwrap_or(0),
                )
            });
        json!({
            "remote_user_enabled": true,
            "remote_user_num_active": users,
            "remote_user_num_inactive": 0,
            "remote_user_tx_bytes": tx,
            "remote_user_rx_bytes": rx,
            "site_to_site_enabled": true,
            "site_to_site_num_active": 1,
            "site_to_site_num_inactive": 0,
        })
    }

    /// Dial a client connection again. It answers as connecting until it
    /// is up.
    pub(super) fn restart_vpn_connection(&mut self, id: &EntityId) -> Result<(), CoreError> {
        let connections = &mut self.fleet.vpn.connections;
        let connection = connections
            .iter()
            .position(|connection| text(connection, "network_id") == id.to_string())
            .ok_or_else(|| not_found("VPN client connection", id))?;
        connections[connection]["status"] = json!("CONNECTING");
        self.schedule(DIAL_TICKS, Pending::VpnConnected { connection });
        Ok(())
    }

    pub(super) fn vpn_connected(&mut self, connection: usize, now: Timestamp, delta: &mut Delta) {
        let Some(connection) = self.fleet.vpn.connections.get_mut(connection) else {
            return;
        };
        connection["status"] = json!("CONNECTED");
        let message = format!("VPN client {} connected", text(connection, "name"));
        let kind = (EventCategory::Vpn, EventSeverity::Info);
        delta
            .events
            .push(self.event(now, kind, "EVT_VPN_ClientConnected", message));
    }
}

#[cfg(test)]
mod tests;
