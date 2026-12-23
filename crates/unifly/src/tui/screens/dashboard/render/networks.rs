use std::collections::HashMap;
use std::sync::Arc;

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use unifly_api::{Client, EntityId, Network};

use crate::tui::screens::events::render::clip;
use crate::tui::theme;
use crate::tui::widgets::bytes_fmt;

use super::super::DashboardScreen;
use super::super::focus::Panel;
use super::{counting_rest, muted_line};

/// Widest a network's name is drawn.
const NAME_MAX: usize = 16;
/// Narrowest and widest a client share's bar is worth drawing.
const BAR_MIN: usize = 6;
const BAR_MAX: usize = 24;

/// The columns a row has room for. Each is dropped whole when the panel
/// is too narrow for it, least telling first, so no value is cut partway
/// to make room for another.
#[derive(Clone, Copy)]
struct Columns {
    name: usize,
    /// VLAN IDs, right-aligned under a header that may reach back over
    /// the unused end of the name column.
    vlan: Option<usize>,
    subnet: Option<usize>,
    /// Client counts, right-aligned under a header that may reach back
    /// over the unused end of the subnet column.
    clients: Option<usize>,
    /// A bar for each network's share of the busiest one's clients, in
    /// whatever width the other columns leave.
    bar: usize,
    ipv6: bool,
}

/// Cells the IPv6 mark takes past the client count: a gap and its own.
const IPV6_COLUMN: usize = 1 + "v6".len();

impl Columns {
    /// The fullest set of columns that fits `width`, sized to `names`,
    /// `vlans`, `subnets`, and `clients` as they will be drawn.
    fn fit(
        width: usize,
        names: &[String],
        vlans: &[String],
        subnets: &[&str],
        clients: &[String],
    ) -> Self {
        let widest = |cells: &mut dyn Iterator<Item = usize>| cells.max().unwrap_or(0);
        let cells = |text: &str| Span::raw(text).width();
        let name = widest(&mut names.iter().map(|name| cells(name))).max("Name".len());
        let subnet = widest(&mut subnets.iter().map(|subnet| cells(subnet))).max("Subnet".len());
        // A right-aligned header needs its own width past the header to
        // its left; the column is widened only by what the neighbor's
        // unused cells do not already give it.
        let vlan = widest(&mut vlans.iter().map(|vlan| cells(vlan)))
            .max(("Name VLAN".len() - 1).saturating_sub(name));
        let count = widest(&mut clients.iter().map(|count| cells(count)))
            .max(("Subnet Clients".len() - 1).saturating_sub(subnet));

        let names_only = Self {
            name,
            vlan: None,
            subnet: None,
            clients: None,
            bar: 0,
            ipv6: false,
        };
        let subnets = Self {
            subnet: Some(subnet),
            ..names_only
        };
        let vlans = Self {
            vlan: Some(vlan),
            ..subnets
        };
        let counts = Self {
            clients: Some(count),
            ..vlans
        };
        let full = Self {
            ipv6: true,
            ..counts
        };
        let fitted = [full, counts, vlans, subnets]
            .into_iter()
            .find(|columns| columns.width() <= width)
            .unwrap_or(names_only);
        // A gap before the bar, and a margin at the panel's edge.
        let spare = width.saturating_sub(fitted.width() + 2);
        Self {
            bar: if fitted.clients.is_some() && spare >= BAR_MIN {
                spare.min(BAR_MAX)
            } else {
                0
            },
            ..fitted
        }
    }

    fn width(self) -> usize {
        1 + self.name
            + self.vlan.map_or(0, |vlan| 1 + vlan)
            + self.subnet.map_or(0, |subnet| 1 + subnet)
            + self.clients.map_or(0, |clients| 1 + clients)
            + if self.bar > 0 { 1 + self.bar } else { 0 }
            + if self.ipv6 { IPV6_COLUMN } else { 0 }
    }

    /// The header row. A right-aligned label ends where its column does.
    fn header(self) -> Line<'static> {
        let name = match self.vlan {
            Some(vlan) => format!(" {:<pad$}VLAN", "Name", pad = self.name + 1 + vlan - 4),
            None => format!(" {:<pad$}", "Name", pad = self.name),
        };
        let subnet = match (self.subnet, self.clients) {
            (Some(subnet), Some(clients)) => {
                let pad = subnet + 1 + clients - "Clients".len();
                format!(" {:<pad$}Clients", "Subnet")
            }
            (Some(_), None) => " Subnet".to_owned(),
            (None, _) => String::new(),
        };
        let bar = if self.bar > 0 { 1 + self.bar } else { 0 };
        let ipv6 = if self.ipv6 { " v6" } else { "" };
        let text = format!("{name}{subnet}{:bar$}{ipv6}", "");
        Line::from(Span::styled(
            text,
            Style::default()
                .fg(theme::text_muted())
                .add_modifier(Modifier::BOLD),
        ))
    }

    /// One network's row. `clients` is its count and the busiest one's.
    fn row(
        self,
        net: &Network,
        name: &str,
        vlan: &str,
        clients: Option<(usize, usize)>,
    ) -> Line<'static> {
        let padding = self.name.saturating_sub(Span::raw(name).width());
        let mut spans = vec![Span::styled(
            format!(" {name}{}", " ".repeat(padding)),
            Style::default().fg(theme::accent_secondary()),
        )];
        if let Some(width) = self.vlan {
            spans.push(Span::styled(
                format!(" {vlan:>width$}"),
                Style::default().fg(theme::text_muted()),
            ));
        }
        if let Some(width) = self.subnet {
            let subnet = net.subnet.as_deref().unwrap_or("─");
            spans.push(Span::styled(
                format!(" {subnet:<width$}"),
                Style::default().fg(theme::text_secondary()),
            ));
        }
        if let Some(width) = self.clients {
            let count = count_text(clients);
            let color = match clients {
                None | Some((0, _)) => theme::text_muted(),
                Some(_) => theme::text_primary(),
            };
            spans.push(Span::styled(
                format!(" {count:>width$}"),
                Style::default().fg(color),
            ));
        }
        if self.bar > 0 {
            let (count, most) = clients.unwrap_or_default();
            let cells = |count| u64::try_from(count).unwrap_or(0);
            let width = u16::try_from(self.bar).unwrap_or(0);
            let bar = bytes_fmt::fmt_traffic_bar(cells(count), cells(most), width);
            spans.push(Span::styled(
                format!(" {bar}"),
                Style::default().fg(theme::accent_secondary()),
            ));
        }
        if self.ipv6 && net.ipv6_enabled {
            spans.push(Span::styled(" on", Style::default().fg(theme::info())));
        }
        Line::from(spans)
    }
}

fn count_text(clients: Option<(usize, usize)>) -> String {
    clients.map_or_else(|| "─".into(), |(count, _)| count.to_string())
}

impl DashboardScreen {
    /// The network `client` is on. Which of these a client carries, and
    /// whether its ID is the one the network list uses, depends on the API
    /// that reported it.
    fn network_of(&self, client: &Client) -> Option<&Network> {
        let find = |on: &dyn Fn(&Network) -> bool| {
            let mut networks = self.networks.iter().map(|net| &**net);
            networks.find(|net| on(net))
        };
        find(&|net| client.network_id.as_ref() == Some(&net.id))
            .or_else(|| find(&|net| client.network_name.as_ref() == Some(&net.name)))
            .or_else(|| find(&|net| client.vlan.is_some() && client.vlan == net.vlan_id))
    }

    /// Clients on each of `networks`, or `None` when there are clients and
    /// none of them can be placed.
    fn clients_on(&self, networks: &[&Arc<Network>]) -> Option<Vec<usize>> {
        let mut counts: HashMap<&EntityId, usize> = HashMap::new();
        for client in self.clients.iter() {
            if let Some(net) = self.network_of(client) {
                *counts.entry(&net.id).or_default() += 1;
            }
        }
        if counts.is_empty() && !self.clients.is_empty() {
            return None;
        }
        let count = |net: &&Arc<Network>| counts.get(&net.id).copied().unwrap_or(0);
        Some(networks.iter().map(count).collect())
    }

    /// Networks panel: one line per network under a header. What a
    /// network's IPv6 setup is belongs to the Networks screen; here a
    /// mark says only that it has one.
    pub(super) fn render_networks(&self, frame: &mut ratatui::Frame, area: ratatui::layout::Rect) {
        let block = self.panel_block(Panel::Networks, "Networks");
        let inner = block.inner(area);

        if self.networks.is_empty() {
            let why = if self.access.is_some_and(|access| !access.integration) {
                "Networks need the Integration API (an API key)"
            } else {
                self.empty_text("No networks")
            };
            frame.render_widget(Paragraph::new(muted_line(why)).block(block), area);
            return;
        }

        let mut sorted: Vec<_> = self.networks.iter().collect();
        sorted.sort_by_key(|n| n.vlan_id.unwrap_or(0));

        let rows = usize::from(inner.height).saturating_sub(1);
        let listed = sorted.len().min(rows);
        let shown = &sorted[..listed];

        let names: Vec<String> = shown.iter().map(|net| clip(&net.name, NAME_MAX)).collect();
        let vlans: Vec<String> = shown
            .iter()
            .map(|net| net.vlan_id.map_or_else(|| "─".into(), |v| v.to_string()))
            .collect();
        let subnets: Vec<&str> = shown
            .iter()
            .map(|net| net.subnet.as_deref().unwrap_or("─"))
            .collect();
        let counts = self.clients_on(shown);
        let most = counts.iter().flatten().max().copied().unwrap_or(0);
        let clients: Vec<Option<(usize, usize)>> = (0..listed)
            .map(|index| Some((*counts.as_ref()?.get(index)?, most)))
            .collect();
        let count_texts: Vec<String> = clients.iter().copied().map(count_text).collect();
        let width = usize::from(inner.width);
        let mut columns = Columns::fit(width, &names, &vlans, &subnets, &count_texts);
        if most == 0 {
            columns.bar = 0;
        }

        let mut lines = vec![columns.header()];
        for (index, net) in shown.iter().enumerate() {
            lines.push(columns.row(net, &names[index], &vlans[index], clients[index]));
        }

        let block = counting_rest(block, sorted.len() - listed, "");
        frame.render_widget(Paragraph::new(lines).block(block), area);
    }
}
