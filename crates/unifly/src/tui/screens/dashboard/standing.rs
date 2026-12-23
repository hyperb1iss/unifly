//! How the clients compare, and where they are. Ranking and placing all
//! of them is too slow to do on every draw of a large site, so the screen
//! does it once for each list it is sent.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::Arc;

use unifly_api::{Client, EntityId, Network};

use crate::tui::screens::networks::network_of_client;

/// The bytes a client has moved, as far as it has been counted.
pub(super) fn traffic(client: &Client) -> u64 {
    client
        .tx_bytes
        .unwrap_or(0)
        .saturating_add(client.rx_bytes.unwrap_or(0))
}

/// The clients with traffic, busiest first. One with no counters is not a
/// top client at zero bytes: it has no ranking at all.
pub(super) fn busiest(clients: &[Arc<Client>]) -> Vec<Arc<Client>> {
    let mut ranked: Vec<_> = clients
        .iter()
        .filter(|client| traffic(client) > 0)
        .cloned()
        .collect();
    ranked.sort_by_key(|client| Reverse(traffic(client)));
    ranked
}

/// The clients on each network that has any, or `None` when there are
/// clients and none of them can be placed.
pub(super) fn on_networks(
    networks: &[Arc<Network>],
    clients: &[Arc<Client>],
) -> Option<HashMap<EntityId, usize>> {
    let mut counts = HashMap::new();
    for client in clients {
        if let Some(network) = network_of_client(client, networks) {
            *counts.entry(network.id.clone()).or_default() += 1;
        }
    }
    (clients.is_empty() || !counts.is_empty()).then_some(counts)
}
