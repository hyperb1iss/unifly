use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::Line;

use unifly_api::Network;

use crate::tui::screens::networks::NetworksScreen;
use crate::tui::screens::networks::list::Cursor;
use crate::tui::screens::networks::usage::{Pool, Usage};
use crate::tui::table::{Sheet, known};
use crate::tui::theme;
use crate::tui::widgets::click::{self, Hint};

use super::detail::{detail_grid, dhcp_label, management_label, zone_name};
use super::{name_cell, stepped_back};

impl NetworksScreen {
    pub(in crate::tui::screens::networks) fn networks_empty_reason(&self) -> &'static str {
        match self.access {
            None => "Waiting for the controller\u{2026}",
            Some(access) if !access.integration => {
                "Networks come from the Integration API, which this profile cannot reach. \
                 Add an API key to it to see them."
            }
            Some(_) => "No networks on this site. Press c to create one.",
        }
    }

    /// What the status bar offers for the selected network. Nothing acts
    /// on a network when there is none, creating one needs the Integration
    /// API, and the default network cannot be deleted.
    pub(in crate::tui::screens::networks) fn network_hints(&self) -> Vec<(u8, Hint)> {
        let mut hints = Vec::new();
        let network = self.selected_network();
        if network.is_some() {
            hints.push((1, Hint::button("e", "edit", click::char_key('e'))));
        }
        let can_create =
            !self.networks.all().is_empty() || self.access.is_some_and(|access| access.integration);
        if can_create {
            hints.push((2, Hint::button("c", "new", click::char_key('c'))));
        }
        if network.is_some_and(|network| !network.is_default) {
            hints.push((3, Hint::button("D", "delete", click::char_key('D'))));
        }
        hints
    }

    pub(in crate::tui::screens::networks) fn network_detail(
        &self,
        network: &Network,
        width: u16,
    ) -> (String, Vec<Line<'static>>) {
        let grid = detail_grid(network, &self.zones, self.usage_of(network));
        (network.name.clone(), grid.lines(width))
    }

    pub(in crate::tui::screens::networks) fn render_network_table(
        &self,
        frame: &mut Frame,
        area: Rect,
    ) {
        let rows = self.networks.rows();
        let selected = self.networks.selected_index();
        // A network that is switched off carries no traffic, so its row
        // steps back.
        let cell = |index: usize, line: Line<'static>| stepped_back(rows[index].enabled, line);
        let address = |text: String| Line::styled(text, theme::accent_tertiary());

        let mut sheet = Sheet::new(rows.len(), Some(selected));
        sheet
            .column(" Name", |index| {
                let network = &rows[index];
                name_cell(index == selected, network.enabled, network.name.as_str())
            })
            .max(33)
            .shrink_to(10);
        sheet
            .column("VLAN", |index| {
                cell(index, known(rows[index].vlan_id.map(|id| id.to_string())))
            })
            .number();
        sheet
            .column("Clients", |index| {
                let clients = self.usage_of(&rows[index]).map(|usage| usage.clients);
                cell(index, known(clients.map(|count| count.to_string())))
            })
            .number();
        sheet
            .column("Subnet", |index| {
                cell(index, known(rows[index].subnet.clone().map(address)))
            })
            .max(43)
            .shrink_to(18);
        sheet
            .column("Gateway", |index| {
                let gateway = rows[index].gateway_ip.map(|ip| address(ip.to_string()));
                cell(index, known(gateway))
            })
            .rank(3);
        sheet.column("DHCP", |index| cell(index, dhcp_label(&rows[index]).into()));
        sheet
            .column("Pool", |index| {
                let pool = self.usage_of(&rows[index]).and_then(|usage| usage.pool);
                cell(index, known(pool.map(pool_cell)))
            })
            .rank(2)
            .number();
        sheet
            .column("IPv6", |index| cell(index, ipv6_label(&rows[index]).into()))
            .rank(1);
        sheet
            .column("Zone", |index| {
                let zone = zone_name(&rows[index], &self.zones).map(str::to_owned);
                cell(index, known(zone))
            })
            .max(20)
            .rank(4);
        sheet
            .column("Type", |index| {
                cell(index, management_label(rows[index].management).into())
            })
            .rank(5);
        self.draw_sheet(frame, area, &self.networks, sheet);
    }

    /// How much a network is used, once the clients are known.
    fn usage_of(&self, network: &Network) -> Option<&Usage> {
        self.usage.as_ref()?.get(&network.id)
    }
}

/// The share of a pool the clients online hold, as a color: a nearly full
/// one soon has no address for the next client.
pub(super) fn pool_color(pool: Pool) -> Option<Color> {
    match pool.percent() {
        95.. => Some(theme::error()),
        80.. => Some(theme::warning()),
        _ => None,
    }
}

fn pool_cell(pool: Pool) -> Line<'static> {
    let text = format!("{}/{}", pool.held, pool.size);
    match pool_color(pool) {
        Some(color) => Line::styled(text, color),
        None => text.into(),
    }
}

fn ipv6_label(network: &Network) -> String {
    if !network.ipv6_enabled {
        return "Off".into();
    }
    let mode = network.ipv6_mode.as_ref();
    mode.map_or_else(|| "On".into(), ToString::to_string)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;
    use unifly_api::Network;

    use crate::tui::action::Action;
    use crate::tui::screens::networks::NetworksScreen;
    use crate::tui::table::render_lines;

    fn network(name: &str, vlan: u16, ipv6_mode: Option<&str>) -> Arc<Network> {
        Arc::new(
            serde_json::from_value(json!({
                "id": format!("net-{vlan}"), "name": name, "vlan_id": vlan, "enabled": true,
                "management": "Gateway", "purpose": "Corporate", "is_default": false,
                "subnet": format!("10.40.{vlan}.0/24"), "gateway_ip": format!("10.40.{vlan}.1"),
                "isolation_enabled": false, "internet_access_enabled": true,
                "mdns_forwarding_enabled": false, "ipv6_enabled": ipv6_mode.is_some(),
                "ipv6_mode": ipv6_mode, "ipv6_prefix": null, "dhcpv6_enabled": false,
                "slaac_enabled": false, "ntp_server": null, "pxe_enabled": false,
                "tftp_server": null, "firewall_zone_id": null,
                "cellular_backup_enabled": false, "origin": null, "dhcp": null
            }))
            .expect("network fixture should deserialize"),
        )
    }

    /// Until the clients arrive nobody knows how many a network has.
    #[test]
    fn client_counts_show_once_the_clients_are_known() {
        let mut screen = NetworksScreen::new();
        let lan = network("Studio Floor", 10, None);
        screen.apply_action(&Action::NetworksUpdated(Arc::new(vec![lan])));
        let row = |screen: &NetworksScreen| {
            let lines = render_lines(110, 6, |frame, area| screen.render_screen(frame, area));
            let row = lines.into_iter().find(|line| line.contains("Studio Floor"));
            let cells: Vec<String> = row
                .iter()
                .flat_map(|row| row.split_whitespace())
                .map(ToOwned::to_owned)
                .collect();
            cells
        };
        assert_eq!(row(&screen)[2..4], ["10", "\u{2500}"], "{:?}", row(&screen));
        screen.apply_action(&Action::ClientsUpdated(Arc::default()));
        assert_eq!(row(&screen)[2..4], ["10", "0"], "{:?}", row(&screen));
    }

    #[test]
    fn ipv6_mode_and_subnets_render_whole_at_80_columns() {
        let mut screen = NetworksScreen::new();
        screen.apply_action(&Action::NetworksUpdated(Arc::new(vec![
            network("Studio Floor", 10, Some("PrefixDelegation")),
            network("IoT", 140, None),
        ])));

        let text = render_lines(80, 8, |frame, area| screen.render_screen(frame, area)).join("\n");
        for expected in ["Studio Floor", "10.40.140.0/24", "Prefix Delegation"] {
            assert!(text.contains(expected), "missing {expected:?}:\n{text}");
        }
    }
}
