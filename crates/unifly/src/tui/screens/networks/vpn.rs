//! The VPN sub-tab: the site's servers and who is on them, its tunnels to
//! other sites, and the connections it makes as a client. None of it is in
//! the controller's store, so the tab reads it while it is on screen.

mod evidence;
mod render;
mod rows;

use std::sync::Arc;
use std::time::{Duration, Instant};

use crossterm::event::KeyCode;
use unifly_api::{Client, EntityId, HealthSummary, VpnInventory};

use crate::tui::action::{Action, ConfirmRequest, NetworksSubTab, Notification, ServiceWrite};
use crate::tui::copy::Copyable;
use crate::tui::widgets::click::{self, Hint};

use super::NetworksScreen;
use super::list::List;

use self::evidence::Health;
use self::rows::{Kind, State, VpnRow};

const REFRESH_INTERVAL: Duration = Duration::from_secs(30);
/// How soon a read that failed is tried again.
const RETRY_INTERVAL: Duration = Duration::from_secs(15);
/// After a restart the connection is watched this closely, for this long.
const WATCH_INTERVAL: Duration = Duration::from_secs(3);
const WATCH_FOR: Duration = Duration::from_secs(45);

#[derive(Default)]
pub(super) struct VpnTab {
    pub(super) list: List<VpnRow>,
    inventory: Option<Arc<VpnInventory>>,
    health: Health,
    /// Why the last read failed. What an earlier one brought stays.
    error: Option<String>,
    asked_at: Option<Instant>,
    watch_until: Option<Instant>,
}

impl VpnTab {
    /// Whether the site's VPNs have been read.
    pub(super) fn is_loaded(&self) -> bool {
        self.inventory.is_some()
    }

    /// Whether what is on screen is older than the last read.
    pub(super) fn is_stale(&self) -> bool {
        self.is_loaded() && self.error.is_some()
    }

    fn is_due(&self, now: Instant) -> bool {
        let interval = if self.watch_until.is_some_and(|until| now < until) {
            WATCH_INTERVAL
        } else if self.error.is_some() {
            RETRY_INTERVAL
        } else {
            REFRESH_INTERVAL
        };
        self.asked_at
            .is_none_or(|asked| now.duration_since(asked) >= interval)
    }

    /// Read again on the next tick.
    pub(super) fn mark_due(&mut self) {
        self.asked_at = None;
    }

    pub(super) fn watch_restart(&mut self) {
        self.watch_until = Some(Instant::now() + WATCH_FOR);
    }

    pub(super) fn settle(
        &mut self,
        result: &Result<Arc<VpnInventory>, String>,
        clients: &[Arc<Client>],
    ) {
        match result {
            Ok(inventory) => {
                self.inventory = Some(Arc::clone(inventory));
                self.error = None;
                self.rebuild(clients);
            }
            Err(error) => self.error = Some(error.clone()),
        }
    }

    pub(super) fn follow_health(&mut self, health: &[HealthSummary], clients: &[Arc<Client>]) {
        let health = Health::of(health);
        if self.health != health {
            self.health = health;
            self.rebuild(clients);
        }
    }

    pub(super) fn rebuild(&mut self, clients: &[Arc<Client>]) {
        if let Some(inventory) = &self.inventory {
            self.list
                .replace(rows::build(inventory, clients, self.health));
        }
    }
}

/// One of the site's VPNs as another part of the app lists it.
pub(crate) struct Listing {
    pub(crate) id: EntityId,
    pub(crate) name: String,
    pub(crate) kind: &'static str,
    pub(crate) address: Option<String>,
}

/// The VPNs the tab has rows for, under the same IDs.
pub(crate) fn listing(inventory: &VpnInventory) -> Vec<Listing> {
    rows::build(inventory, &[], Health::default())
        .iter()
        .map(|row| Listing {
            id: row.id.clone(),
            name: row.name.clone(),
            kind: row.kind.label(),
            address: row.address.clone(),
        })
        .collect()
}

/// Where the row's other end is, or its name when that is not known, and
/// its ID. A key is never on a row.
pub(super) fn copyable(row: &VpnRow) -> Vec<Copyable> {
    // A server on whatever address the WAN has shows only its port.
    let address = row.address.as_ref().filter(|at| at.contains(['.', ':']));
    let known_by = address.map_or_else(
        || Copyable::new("name", row.name.as_str()),
        |address| Copyable::new("address", address.as_str()),
    );
    vec![known_by, Copyable::id(&row.id)]
}

/// A connection that can be restarted: one of the gateway's own that is
/// switched on.
fn restartable(row: &VpnRow) -> bool {
    row.kind == Kind::Client && row.state != State::Off
}

impl NetworksScreen {
    /// The read this tick asks for, if the tab is on screen and what it
    /// shows is due.
    pub(super) fn vpn_request(&mut self) -> Option<Action> {
        let now = Instant::now();
        let wanted = self.focused
            && self.sub_tab == NetworksSubTab::Vpn
            && self.access.is_some_and(|access| access.session)
            && self.vpn.is_due(now);
        wanted.then(|| {
            self.vpn.asked_at = Some(now);
            Action::RequestVpn
        })
    }

    pub(super) fn handle_vpn_key(&mut self, key: KeyCode) -> Option<Action> {
        if key != KeyCode::Char('R') {
            return None;
        }
        let row = self.vpn.list.selected()?;
        if !restartable(row) {
            let reason = if row.kind == Kind::Client {
                format!(
                    "{} is switched off, so there is nothing to restart",
                    row.name
                )
            } else {
                "Only a client connection can be restarted".to_owned()
            };
            return Some(Action::Notify(Notification::info(reason)));
        }
        let restart = ServiceWrite::RestartVpn {
            id: row.id.clone(),
            name: row.name.clone(),
        };
        Some(Action::ShowConfirm(
            ConfirmRequest::new(
                format!("Restart the VPN connection {}?", row.name),
                Action::ServiceWrite(restart),
            )
            .detail("Whatever is routed through it stops until it is back."),
        ))
    }

    pub(super) fn vpn_hints(&self) -> Vec<(u8, Hint)> {
        self.vpn
            .list
            .selected()
            .filter(|row| restartable(row))
            .map(|_| (1, Hint::button("R", "restart", click::char_key('R'))))
            .into_iter()
            .collect()
    }

    pub(super) fn vpn_empty_reason(&self) -> String {
        match self.access {
            None => "Waiting for the controller\u{2026}".into(),
            Some(access) if !access.session => {
                "The VPN settings need a direct controller session, which this profile does not \
                 have. A cloud connection cannot read them."
                    .into()
            }
            Some(_) => match &self.vpn.error {
                _ if self.vpn.is_loaded() => "No VPN is set up on this site.".into(),
                Some(error) => format!("Could not read the VPN settings: {error}"),
                None => "Reading the VPN settings\u{2026}".into(),
            },
        }
    }
}

#[cfg(test)]
mod tests;
