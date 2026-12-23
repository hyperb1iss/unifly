use std::cell::RefCell;
use std::net::IpAddr;
use std::sync::Arc;

use unifly_api::store::FailedReads;
use unifly_api::{EntityId, Network};

use super::NetworksScreen;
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
            vouchers: List::default(),
            failed_reads: FailedReads::default(),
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
            NetworksSubTab::Vouchers => &self.vouchers,
        }
    }

    pub(super) fn active_mut(&mut self) -> &mut dyn Cursor {
        match self.sub_tab {
            NetworksSubTab::Networks => &mut self.networks,
            NetworksSubTab::Dns => &mut self.dns,
            NetworksSubTab::Vpn => &mut self.vpn.list,
            NetworksSubTab::Vouchers => &mut self.vouchers,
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
            Action::VouchersUpdated(vouchers) => self.vouchers.replace(order::vouchers(vouchers)),
            Action::ServiceReads(failed) => self.failed_reads = *failed,
            Action::FirewallZonesUpdated(zones) => self.zones = Arc::clone(zones),
            Action::ClientsUpdated(clients) => {
                self.clients = Arc::clone(clients);
                self.vpn.rebuild(&self.clients);
                self.measure_usage();
            }
            Action::HealthUpdated(health) => {
                self.vpn.follow_health(health, &self.clients);
            }
            // The counts of an earlier report say nothing of the VPNs now.
            Action::HealthFailed => self.vpn.follow_health(&[], &self.clients),
            Action::VpnFetched(result) => self.vpn.settle(result, &self.clients),
            Action::Refresh | Action::Connected => self.vpn.mark_due(),
            Action::ServiceWrite(ServiceWrite::RestartVpn { .. }) => self.vpn.watch_restart(),
            Action::DevicesUpdated(devices) => self.devices = Arc::clone(devices),
            Action::AccessUpdated(access) => self.access = Some(*access),
            Action::ShowNetwork(id) => self.show(NetworksSubTab::Networks, id),
            Action::ShowService(sub_tab, id) => self.show(*sub_tab, id),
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
            Action::NetworkSave(..)
            | Action::NetworkCreate(_)
            | Action::ServiceWrite(ServiceWrite::CreateDns(_) | ServiceWrite::CreateVouchers(_)) => {
                if let Some(form) = self.form.as_mut() {
                    form.get_mut().sent();
                }
            }
            Action::NetworkEditResult(result) => {
                self.settle_form(result.as_ref().map(|()| None).map_err(String::as_str));
            }
            Action::ServiceCreated(result) => {
                self.settle_form(result.as_ref().map(Option::as_ref).map_err(String::as_str));
            }
            _ => {}
        }
    }

    fn show(&mut self, sub_tab: NetworksSubTab, id: &EntityId) {
        self.sub_tab = sub_tab;
        self.active_mut().show(id);
    }

    fn measure_usage(&mut self) {
        self.usage = Some(usage::measure(self.networks.all(), &self.clients));
    }

    /// What the open form sent is back: the form closes over the entry it
    /// made, or stays open with the reason nothing changed.
    fn settle_form(&mut self, result: Result<Option<&EntityId>, &str>) {
        let Some(open) = self.form.as_mut().filter(|open| open.get().is_saving()) else {
            return;
        };
        let created = match result {
            Ok(created) => created,
            Err(message) => return open.get_mut().refused(message.to_owned()),
        };
        match (self.form.take(), created) {
            (Some(OpenForm::Dns(_)), Some(id)) => self.dns.reveal(id),
            (Some(OpenForm::Vouchers(_)), Some(id)) => self.vouchers.reveal(id),
            _ => false,
        };
    }
}

#[cfg(test)]
mod tests;
