//! How well each access point serves the clients on it.

use std::collections::HashMap;
use std::sync::Arc;

use unifly_api::{Client, MacAddress};

/// Scores at or above this are good; the WiFi screen draws the same line.
pub(super) const GOOD: u32 = 80;
/// Scores under this are poor.
pub(super) const POOR: u32 = 50;

/// The WiFi experience of one access point's clients.
#[derive(Debug, Clone)]
pub(super) struct Experience {
    total: u32,
    /// Clients that report a score.
    pub(super) scored: u32,
    pub(super) weakest: Arc<Client>,
    pub(super) weakest_score: u8,
}

impl Experience {
    pub(super) fn mean(&self) -> u32 {
        self.total / self.scored.max(1)
    }
}

/// The experience on every access point that has a client reporting one.
pub(super) fn by_access_point(clients: &[Arc<Client>]) -> HashMap<MacAddress, Experience> {
    let mut scores: HashMap<MacAddress, Experience> = HashMap::new();
    for client in clients {
        let Some(wireless) = client.wireless.as_ref() else {
            continue;
        };
        let Some(score) = wireless.satisfaction else {
            continue;
        };
        // A client names its access point as its uplink, its BSSID, or both.
        let uplink = client.uplink_device_mac.as_ref();
        let bssid = wireless
            .bssid
            .as_ref()
            .filter(|bssid| Some(*bssid) != uplink);
        for ap in uplink.into_iter().chain(bssid) {
            scores
                .entry(ap.clone())
                .and_modify(|held| {
                    held.total += u32::from(score);
                    held.scored += 1;
                    if score < held.weakest_score {
                        held.weakest = Arc::clone(client);
                        held.weakest_score = score;
                    }
                })
                .or_insert_with(|| Experience {
                    total: u32::from(score),
                    scored: 1,
                    weakest: Arc::clone(client),
                    weakest_score: score,
                });
        }
    }
    scores
}
