use std::cell::RefCell;
use std::net::IpAddr;
use std::sync::Arc;

use unifly_api::{EntityId, Network};

use super::NetworksScreen;
use super::edit::FormError;
use super::form::OpenForm;
use super::list::{Cursor, List, Listed};
use super::usage;
use super::vpn::VpnTab;
use crate::cli::commands::util::order;
use crate::tui::action::{Action, NetworksSubTab, ServiceWrite};

pub(super) fn format_lease_time(secs: u64) -> String {
    if secs >= 86400 && secs.is_multiple_of(86400) {
        format!("{}d", secs / 86400)
    } else if secs >= 3600 && secs.is_multiple_of(3600) {
        format!("{}h", secs / 3600)
    } else if secs >= 60 && secs.is_multiple_of(60) {
        format!("{}m", secs / 60)
    } else {
        format!("{secs}s")
    }
}

impl Listed for Network {
    fn id(&self) -> &EntityId {
        &self.id
    }

    fn matches(&self, query: &str) -> bool {
        let gateway = self.gateway_ip.map(IpAddr::V4);
        self.name.to_lowercase().contains(query)
            || self.vlan_id.is_some_and(|vlan| vlan.to_string() == query)
            || self
                .subnet
                .as_ref()
                .is_some_and(|subnet| subnet.contains(query))
            || crate::tui::search::address_matches(gateway, query)
    }
}

impl NetworksScreen {
    pub fn new() -> Self {
        Self {
            focused: false,
            sub_tab: NetworksSubTab::default(),
            access: None,
            networks: List::default(),
            dns: List::default(),
            vpn: VpnTab::default(),
            zones: Arc::default(),
            clients: Arc::default(),
            devices: Arc::default(),
            usage: None,
            form: None,
            hits: RefCell::default(),
            action_tx: None,
        }
    }

    /// The list of the sub-tab on show.
    pub(super) fn active(&self) -> &dyn Cursor {
        self.list(self.sub_tab)
    }

    pub(super) fn list(&self, sub_tab: NetworksSubTab) -> &dyn Cursor {
        match sub_tab {
            NetworksSubTab::Networks => &self.networks,
            NetworksSubTab::Dns => &self.dns,
            NetworksSubTab::Vpn => &self.vpn.list,
        }
    }

    pub(super) fn active_mut(&mut self) -> &mut dyn Cursor {
        match self.sub_tab {
            NetworksSubTab::Networks => &mut self.networks,
            NetworksSubTab::Dns => &mut self.dns,
            NetworksSubTab::Vpn => &mut self.vpn.list,
        }
    }

    pub(super) fn selected_network(&self) -> Option<&Arc<Network>> {
        self.networks.selected()
    }

    pub(super) fn apply_action(&mut self, action: &Action) {
        match action {
            Action::NetworksUpdated(networks) => {
                self.networks.replace(order::networks(networks));
                if self.usage.is_some() {
                    self.measure_usage();
                }
            }
            Action::DnsPoliciesUpdated(records) => self.dns.replace(order::dns_policies(records)),
            Action::FirewallZonesUpdated(zones) => self.zones = Arc::clone(zones),
            Action::ClientsUpdated(clients) => {
                self.clients = Arc::clone(clients);
                self.vpn.rebuild(&self.clients);
                self.measure_usage();
            }
            Action::HealthUpdated(health) => {
                self.vpn.follow_health(health, &self.clients);
            }
            Action::VpnFetched(result) => self.vpn.settle(result, &self.clients),
            Action::Refresh | Action::Connected => self.vpn.mark_due(),
            Action::ServiceWrite(ServiceWrite::RestartVpn { .. }) => self.vpn.watch_restart(),
            Action::DevicesUpdated(devices) => self.devices = Arc::clone(devices),
            Action::AccessUpdated(access) => self.access = Some(*access),
            Action::ShowNetwork(id) => {
                self.sub_tab = NetworksSubTab::Networks;
                self.networks.show(id);
            }
            Action::NetworksSubTab(sub_tab) => self.sub_tab = *sub_tab,
            Action::SearchInput(query) => self.active_mut().search(query),
            Action::CloseSearch => self.active_mut().search(""),
            // Nothing of the old controller may stay on screen, least of
            // all a form that would save to it.
            Action::ControllerChanged => {
                *self = Self {
                    focused: self.focused,
                    sub_tab: self.sub_tab,
                    action_tx: self.action_tx.take(),
                    ..Self::new()
                };
            }
            Action::NetworkSave(..) | Action::NetworkCreate(_) => {
                if let Some(OpenForm::Network(form)) = self.form.as_mut() {
                    form.saving = true;
                    form.error = None;
                }
            }
            Action::NetworkEditResult(result) => {
                let Some(OpenForm::Network(form)) = self.form.as_mut() else {
                    return;
                };
                match result {
                    _ if !form.saving => {}
                    Ok(()) => self.form = None,
                    Err(message) => {
                        form.saving = false;
                        form.error = Some(FormError {
                            field: None,
                            message: message.clone(),
                        });
                    }
                }
            }
            Action::ServiceWrite(ServiceWrite::CreateDns(_)) => {
                if let Some(OpenForm::Dns(form)) = self.form.as_mut() {
                    form.draft.sent();
                }
            }
            Action::ServiceCreated(result) => self.settle_create(result),
            _ => {}
        }
    }

    fn measure_usage(&mut self) {
        self.usage = Some(usage::measure(self.networks.all(), &self.clients));
    }

    /// A create form's request is back: the form closes over the new
    /// entry, or stays open with the reason nothing was made.
    fn settle_create(&mut self, result: &Result<Option<EntityId>, String>) {
        let Some(OpenForm::Dns(form)) = self.form.as_mut() else {
            return;
        };
        if !form.draft.saving {
            return;
        }
        match result {
            Err(message) => form.draft.refused(message.clone()),
            Ok(created) => {
                self.form = None;
                if let Some(id) = created {
                    self.dns.select_when_listed(id.clone());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
