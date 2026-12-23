//! What the palette can jump to, read from the data the screens show.
//!
//! The index is built from the same updates the screens are sent, which a
//! redacting session has already rewritten. The controller's store holds
//! the real names and addresses, so nothing here may read it.

use std::collections::HashMap;
use std::sync::Arc;

use unifly_api::model::{
    AclAction, AclRule, DnsPolicy, FirewallAction, FirewallPolicy, FirewallZone, NatPolicy,
    NatType, WifiBroadcast,
};
use unifly_api::{Client, Device, EntityId, Network, VpnInventory};

use super::score::{Field, Query};
use crate::cli::commands::util::order;
use crate::tui::action::{Action, FirewallSubTab, NetworksSubTab, WifiSubTab};
use crate::tui::screen::ScreenId;
use crate::tui::screens::networks::{dns_record_answer, dns_record_name, vpn_listing};

/// Something the App itself does, on every screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::tui::app) enum Command {
    Refresh,
    Notifications,
    Settings,
    Theme,
    Help,
    About,
    Quit,
}

impl Command {
    const ALL: [Self; 7] = [
        Self::Refresh,
        Self::Theme,
        Self::Settings,
        Self::Notifications,
        Self::Help,
        Self::About,
        Self::Quit,
    ];

    /// What it is called, the key that does the same, and other words for
    /// it.
    fn describe(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Refresh => ("Refresh now", "^r", "reload reconnect retry"),
            Self::Theme => ("Change the theme", "", "color colour appearance"),
            Self::Settings => ("Settings", ",", "profile connection preferences"),
            Self::Notifications => ("Notifications", "n", "messages history errors"),
            Self::Help => ("Keyboard shortcuts", "?", "help keys"),
            Self::About => ("About unifly", "a", "version sponsor github"),
            Self::Quit => ("Quit", "q", "exit"),
        }
    }
}

/// Where an entry leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::tui::app) enum Target {
    Screen(ScreenId),
    NetworksTab(NetworksSubTab),
    FirewallTab(FirewallSubTab),
    WifiTab(WifiSubTab),
    Alarms,
    Command(Command),
    Device(EntityId),
    Client(EntityId),
    Network(EntityId),
    Ssid(EntityId),
    /// A row of one of the Networks screen's other tabs.
    Service(NetworksSubTab, EntityId),
    /// A row of one of the Firewall screen's tables.
    Rule(FirewallSubTab, EntityId),
}

impl Target {
    /// The entry's kind, as the list tags it.
    pub(super) fn tag(&self) -> &'static str {
        match self {
            Self::Screen(_)
            | Self::NetworksTab(_)
            | Self::FirewallTab(_)
            | Self::WifiTab(_)
            | Self::Alarms => "screen",
            Self::Command(_) => "command",
            Self::Device(_) => "device",
            Self::Client(_) => "client",
            Self::Network(_) | Self::Service(NetworksSubTab::Networks, _) => "network",
            Self::Ssid(_) => "SSID",
            Self::Service(NetworksSubTab::Dns, _) => "DNS record",
            Self::Service(NetworksSubTab::Vpn, _) => "VPN",
            Self::Service(NetworksSubTab::Vouchers, _) => "voucher",
            Self::Rule(FirewallSubTab::Policies, _) => "policy",
            Self::Rule(FirewallSubTab::Zones, _) => "zone",
            Self::Rule(FirewallSubTab::AclRules, _) => "ACL rule",
            Self::Rule(FirewallSubTab::NatPolicies, _) => "NAT rule",
        }
    }

    /// How far this kind leads another that matched as well: `net` should
    /// find the Networks screen before a client called `netbook`.
    fn lead(&self) -> i32 {
        match self {
            Self::Screen(_) => 30,
            Self::NetworksTab(_)
            | Self::FirewallTab(_)
            | Self::WifiTab(_)
            | Self::Alarms
            | Self::Command(_) => 20,
            Self::Device(_) => 15,
            Self::Network(_) | Self::Ssid(_) => 10,
            Self::Client(_) | Self::Rule(..) | Self::Service(..) => 0,
        }
    }
}

/// One line of the palette.
#[derive(Debug, Clone)]
pub(super) struct Entry {
    pub(super) target: Target,
    pub(super) label: Field,
    /// What its line says about it, the most useful first.
    pub(super) facts: Vec<Field>,
    /// Other words it is found by, which its line does not show.
    aliases: Option<Field>,
    /// The key that leads to the same place, where there is one.
    pub(super) key: String,
}

impl Entry {
    fn new(target: Target, label: Field, facts: Vec<Field>) -> Self {
        Self {
            target,
            label,
            facts,
            aliases: None,
            key: String::new(),
        }
    }

    /// Whether an empty query lists this under a heading that already says
    /// what it is.
    pub(super) fn under_heading(&self) -> bool {
        matches!(self.target, Target::Screen(_) | Target::Command(_))
    }

    pub(super) fn score(&self, query: &Query) -> Option<i32> {
        query
            .score(
                self.target.tag(),
                &self.label,
                &self.facts,
                self.aliases.as_ref(),
            )
            .map(|score| score + self.target.lead())
    }
}

/// The site's entities as the screens last got them.
#[derive(Debug, Default)]
pub(in crate::tui::app) struct Inventory {
    devices: Arc<Vec<Arc<Device>>>,
    clients: Arc<Vec<Arc<Client>>>,
    networks: Arc<Vec<Arc<Network>>>,
    ssids: Arc<Vec<Arc<WifiBroadcast>>>,
    policies: Arc<Vec<Arc<FirewallPolicy>>>,
    zones: Arc<Vec<Arc<FirewallZone>>>,
    acl_rules: Arc<Vec<Arc<AclRule>>>,
    nat_rules: Arc<Vec<Arc<NatPolicy>>>,
    dns: Arc<Vec<Arc<DnsPolicy>>>,
    /// Unknown until the VPNs are read.
    vpns: Option<Arc<VpnInventory>>,
}

impl Inventory {
    /// Keep the list `action` carries. Returns whether it carried one.
    pub(in crate::tui::app) fn note(&mut self, action: &Action) -> bool {
        match action {
            Action::DevicesUpdated(devices) => self.devices = Arc::clone(devices),
            Action::ClientsUpdated(clients) => self.clients = Arc::clone(clients),
            Action::NetworksUpdated(networks) => self.networks = Arc::clone(networks),
            Action::WifiBroadcastsUpdated(ssids) => self.ssids = Arc::clone(ssids),
            Action::FirewallPoliciesUpdated(policies) => self.policies = Arc::clone(policies),
            Action::FirewallZonesUpdated(zones) => self.zones = Arc::clone(zones),
            Action::AclRulesUpdated(rules) => self.acl_rules = Arc::clone(rules),
            Action::NatPoliciesUpdated(rules) => self.nat_rules = Arc::clone(rules),
            Action::DnsPoliciesUpdated(records) => self.dns = Arc::clone(records),
            Action::VpnFetched(Ok(vpns)) => self.vpns = Some(Arc::clone(vpns)),
            _ => return false,
        }
        true
    }

    pub(in crate::tui::app) fn has_vpns(&self) -> bool {
        self.vpns.is_some()
    }

    /// Whether nothing of the site has arrived yet.
    pub(super) fn is_empty(&self) -> bool {
        self.devices.is_empty() && self.clients.is_empty() && self.networks.is_empty()
    }

    /// Everything the palette offers. Of two entries that match equally
    /// well, the one listed first here is shown first.
    pub(super) fn entries(&self) -> Vec<Entry> {
        let mut entries: Vec<Entry> = ScreenId::ALL.into_iter().map(screen).collect();
        entries.extend(
            [
                (NetworksSubTab::Dns, "DNS", "local records names"),
                (
                    NetworksSubTab::Vpn,
                    "VPN",
                    "wireguard openvpn ipsec tunnel remote",
                ),
                (NetworksSubTab::Vouchers, "Vouchers", "hotspot guest codes"),
            ]
            .map(|(tab, name, aliases)| Entry {
                aliases: Some(Field::plain(aliases)),
                ..sub_tab(Target::NetworksTab(tab), ScreenId::Networks, name)
            }),
        );
        entries.extend(FirewallSubTab::ALL.into_iter().map(|tab| {
            let name = match tab {
                FirewallSubTab::Policies => "Policies",
                FirewallSubTab::Zones => "Zones",
                FirewallSubTab::AclRules => "ACL Rules",
                FirewallSubTab::NatPolicies => "NAT",
            };
            sub_tab(Target::FirewallTab(tab), ScreenId::Firewall, name)
        }));
        entries.push(sub_tab(Target::Alarms, ScreenId::Events, "Alarms"));
        entries.extend(
            WifiSubTab::ALL
                .into_iter()
                .map(|tab| sub_tab(Target::WifiTab(tab), ScreenId::Wifi, tab.label())),
        );
        entries.extend(Command::ALL.into_iter().map(command));
        entries.extend(
            order::devices(&self.devices)
                .iter()
                .map(|held| device(held)),
        );
        entries.extend(
            order::networks(&self.networks)
                .iter()
                .map(|held| network(held)),
        );
        entries.extend(order::wifi_broadcasts(&self.ssids).iter().map(|ssid| {
            Entry::new(
                Target::Ssid(ssid.id.clone()),
                Field::name(ssid.name.as_str()),
                Vec::new(),
            )
        }));
        entries.extend(
            order::clients(&self.clients)
                .iter()
                .map(|held| client(held)),
        );
        self.push_services(&mut entries);
        self.push_rules(&mut entries);
        entries
    }

    fn push_services(&self, entries: &mut Vec<Entry>) {
        let text = |text: String| match text.parse() {
            Ok(address) => Field::address(address),
            Err(_) => Field::plain(text),
        };
        entries.extend(order::dns_policies(&self.dns).iter().map(|record| {
            Entry::new(
                Target::Service(NetworksSubTab::Dns, record.id.clone()),
                Field::name(dns_record_name(record)),
                vec![
                    text(dns_record_answer(record)),
                    Field::plain(record.policy_type.to_string()),
                ],
            )
        }));
        let vpns = self.vpns.as_deref().map(vpn_listing).unwrap_or_default();
        entries.extend(vpns.into_iter().map(|vpn| {
            let mut facts: Vec<Field> = vpn.address.map(text).into_iter().collect();
            facts.push(Field::plain(vpn.kind));
            Entry::new(
                Target::Service(NetworksSubTab::Vpn, vpn.id),
                Field::name(vpn.name),
                facts,
            )
        }));
    }

    fn push_rules(&self, entries: &mut Vec<Entry>) {
        let zones: HashMap<&EntityId, &str> = self
            .zones
            .iter()
            .map(|zone| (&zone.id, zone.name.as_str()))
            .collect();
        let zone_name = |id: Option<&EntityId>| id.and_then(|id| zones.get(id).copied());

        let policies = order::firewall_policies(&self.policies, &self.zones);
        entries.extend(policies.iter().map(|policy| {
            let action = match policy.action {
                FirewallAction::Allow => "Allow",
                FirewallAction::Block => "Block",
                FirewallAction::Reject => "Reject",
            };
            let from = zone_name(policy.source.zone_id.as_ref());
            let to = zone_name(policy.destination.zone_id.as_ref());
            let what = match (from, to) {
                (Some(from), Some(to)) => format!("{action} {from} \u{2192} {to}"),
                _ => action.to_owned(),
            };
            rule(FirewallSubTab::Policies, &policy.id, &policy.name, what)
        }));
        entries.extend(order::firewall_zones(&self.zones).iter().map(|zone| {
            let count = zone.network_ids.len();
            let what = format!("{count} network{}", if count == 1 { "" } else { "s" });
            rule(FirewallSubTab::Zones, &zone.id, &zone.name, what)
        }));
        entries.extend(order::acl_rules(&self.acl_rules).iter().map(|acl| {
            let what = match acl.action {
                AclAction::Allow => "Allow",
                AclAction::Block => "Block",
            };
            rule(FirewallSubTab::AclRules, &acl.id, &acl.name, what)
        }));
        entries.extend(order::nat_policies(&self.nat_rules).iter().map(|nat| {
            let what = match nat.nat_type {
                NatType::Masquerade => "Masquerade",
                NatType::Source => "Source",
                NatType::Destination => "Destination",
            };
            rule(FirewallSubTab::NatPolicies, &nat.id, &nat.name, what)
        }));
    }
}

/// A screen's name written out: the tab bar shortens one of them.
fn screen_name(id: ScreenId) -> &'static str {
    match id {
        ScreenId::Topology => "Topology",
        _ => id.label(),
    }
}

fn screen(id: ScreenId) -> Entry {
    Entry {
        key: id.number().to_string(),
        ..Entry::new(Target::Screen(id), Field::name(screen_name(id)), Vec::new())
    }
}

fn sub_tab(target: Target, screen: ScreenId, name: &str) -> Entry {
    Entry::new(
        target,
        Field::name(format!("{} \u{203A} {name}", screen_name(screen))),
        Vec::new(),
    )
}

fn command(command: Command) -> Entry {
    let (label, key, aliases) = command.describe();
    Entry {
        aliases: Some(Field::plain(aliases)),
        key: key.to_owned(),
        ..Entry::new(Target::Command(command), Field::name(label), Vec::new())
    }
}

fn given(name: Option<&String>) -> Option<&str> {
    name.map(String::as_str)
        .filter(|name| !name.trim().is_empty())
}

fn device(device: &Device) -> Entry {
    let mac = || Field::mac(device.mac.to_string());
    let name = given(device.name.as_ref());
    let model = given(device.model.as_ref());
    let mut facts: Vec<Field> = device.ip.map(Field::address).into_iter().collect();
    facts.extend(model.map(Field::plain));
    if name.is_some() {
        facts.push(mac());
    }
    facts.extend(
        device
            .ipv6_addresses
            .iter()
            .map(|ip| Field::address((*ip).into())),
    );
    let label = name.map_or_else(mac, Field::name);
    Entry::new(Target::Device(device.id.clone()), label, facts)
}

fn client(client: &Client) -> Entry {
    let mac = client.hardware_mac().map(|mac| Field::mac(mac.to_string()));
    let hostname = given(client.hostname.as_ref());
    let name = given(client.name.as_ref()).or(hostname);
    let mut facts: Vec<Field> = client.addresses().map(Field::address).collect();
    if let Some(mac) = mac.clone().filter(|_| name.is_some()) {
        facts.insert(facts.len().min(1), mac);
    }
    facts.extend(hostname.filter(|host| Some(*host) != name).map(Field::name));
    let label = name
        .map(Field::name)
        .or(mac)
        .unwrap_or_else(|| Field::plain("Unnamed client"));
    Entry::new(Target::Client(client.id.clone()), label, facts)
}

fn network(network: &Network) -> Entry {
    let mut facts: Vec<Field> = given(network.subnet.as_ref())
        .map(Field::plain)
        .into_iter()
        .collect();
    facts.extend(
        network
            .vlan_id
            .map(|vlan| Field::plain(format!("VLAN {vlan}"))),
    );
    Entry::new(
        Target::Network(network.id.clone()),
        Field::name(network.name.as_str()),
        facts,
    )
}

fn rule(tab: FirewallSubTab, id: &EntityId, name: &str, what: impl Into<String>) -> Entry {
    Entry::new(
        Target::Rule(tab, id.clone()),
        Field::name(name),
        vec![Field::plain(what)],
    )
}
