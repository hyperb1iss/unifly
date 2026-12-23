//! The panel under the map: what the selected device is and how it is
//! connected, with its clients on request. With nothing selected it sums
//! up the site.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use unifly_api::{Client, ClientType, Device, DeviceState, DeviceType};

use super::face::{cell_width, fit_cells, speed_label, state_style, traffic};
use super::site::{LinkKind, client_matches, client_name, full_name, kind_label, trouble};
use super::{Target, TopologyScreen};
use crate::tui::theme;
use crate::tui::widgets::bytes_fmt::{fmt_rate, fmt_uptime};
use crate::tui::widgets::status_indicator::status_span;

/// Width from which one row holds a device's facts; below it they take two.
const ONE_ROW_WIDTH: u16 = 150;
/// Most devices in trouble the site's row names one by one.
const NAMED_TROUBLE: usize = 3;
/// Fewest rows the map keeps once the panel has taken its own.
const MAP_ROWS: u16 = 8;
/// Columns between two facts, or two clients.
const GAP: usize = 3;
/// Widest a client's name is drawn.
const CLIENT_NAME_MAX: usize = 20;
/// Columns the panel's text stays in from the frame.
const INDENT: usize = 1;

type Fact = Vec<Span<'static>>;

/// Rows of facts under the panel's rule.
fn fact_rows(width: u16) -> u16 {
    if width >= ONE_ROW_WIDTH { 1 } else { 2 }
}

fn label(text: &'static str) -> Span<'static> {
    Span::styled(text, Style::default().fg(theme::text_muted()))
}

fn plain(text: impl Into<String>) -> Span<'static> {
    Span::styled(text.into(), Style::default().fg(theme::text_primary()))
}

fn width_of(spans: &[Span<'_>]) -> usize {
    spans.iter().map(Span::width).sum()
}

/// `facts` run into at most `rows` lines `width` wide, whole or not at
/// all, so they are given most important first.
fn flow(facts: Vec<Fact>, width: usize, rows: usize) -> Vec<Line<'static>> {
    let mut lines: Vec<Fact> = Vec::new();
    for fact in facts {
        let needed = width_of(&fact);
        if let Some(line) = lines.last_mut()
            && width_of(line) + GAP + needed <= width
        {
            line.push(Span::raw(" ".repeat(GAP)));
            line.extend(fact);
        } else if lines.len() < rows && INDENT + needed <= width {
            let mut line = vec![Span::raw(" ".repeat(INDENT))];
            line.extend(fact);
            lines.push(line);
        }
    }
    lines.into_iter().map(Line::from).collect()
}

/// How a client is connected: its signal, or the port it is plugged into.
/// Neither is always reported, and then its type says what is known.
fn client_link(client: &Client) -> Span<'static> {
    let signal = client.wireless.as_ref().and_then(|wifi| wifi.signal_dbm);
    if let Some(dbm) = signal {
        let color = match dbm {
            -49.. => theme::success(),
            -69.. => theme::accent_secondary(),
            -79.. => theme::warning(),
            _ => theme::error(),
        };
        return Span::styled(format!("{dbm} dBm"), Style::default().fg(color));
    }
    let link = match (client.client_type, client.switch_port) {
        (ClientType::Wireless, _) => "WiFi".to_owned(),
        (_, Some(port)) => format!("port {port}"),
        (ClientType::Wired, None) => "wired".to_owned(),
        _ => "\u{2500}".to_owned(),
    };
    Span::styled(link, Style::default().fg(theme::text_muted()))
}

impl TopologyScreen {
    /// Rows the panel takes inside `area`, with its client list when
    /// `open`. The list is sized for the busiest device, so the map keeps
    /// its place while the cursor moves.
    pub(super) fn panel_rows(&self, area: Rect, open: bool) -> u16 {
        let facts = 1 + fact_rows(area.width);
        if self.site.devices.is_empty() || area.height < facts + MAP_ROWS {
            return 0;
        }
        if !open {
            return facts;
        }
        let columns = self.client_columns(area.width).0;
        let needed = self.site.most_clients().div_ceil(columns).max(1);
        let most = (area.height / 3).min(area.height - facts - MAP_ROWS);
        facts + u16::try_from(needed).unwrap_or(u16::MAX).min(most)
    }

    /// How many columns of clients fit `width`, and how wide each is.
    fn client_columns(&self, width: u16) -> (usize, usize) {
        let widest = (0..self.site.devices.len())
            .flat_map(|index| self.site.clients_of(index))
            .map(|client| {
                let name = cell_width(&client_name(client)).min(CLIENT_NAME_MAX);
                name + 1 + client_link(client).width()
            })
            .max()
            .unwrap_or(1);
        let room = usize::from(width).saturating_sub(2 * INDENT) + GAP;
        ((room / (widest + GAP)).max(1), widest)
    }

    pub(super) fn render_panel(&self, frame: &mut Frame, area: Rect, border: Style) {
        if area.is_empty() {
            return;
        }
        let selected = self.selected_index();
        let (heading, facts) = match selected {
            Some(index) => (self.device_heading(index), self.device_facts(index)),
            None => (Vec::new(), self.site_facts()),
        };

        // The rule joins the frame on both sides, one column out.
        let rule = Rect {
            x: area.x.saturating_sub(1),
            width: area.width + 2,
            height: 1,
            ..area
        };
        let line = format!("\u{251C}{}\u{2524}", "\u{2500}".repeat(area.width.into()));
        frame.render_widget(Paragraph::new(Span::styled(line, border)), rule);
        let title = Rect {
            x: area.x + 1,
            width: area.width.saturating_sub(2),
            height: 1,
            ..area
        };
        let title = Rect {
            width: title
                .width
                .min(u16::try_from(width_of(&heading)).unwrap_or(u16::MAX)),
            ..title
        };
        frame.render_widget(Paragraph::new(Line::from(heading)), title);

        let below = Rect {
            y: area.y + 1,
            height: area.height.saturating_sub(1),
            ..area
        };
        let width = usize::from(area.width).saturating_sub(INDENT);
        let rows = fact_rows(area.width);
        let lines = flow(facts, width, rows.into());
        frame.render_widget(Paragraph::new(lines), below);

        if let Some(index) = selected {
            let list = Rect {
                y: below.y + rows.min(below.height),
                height: below.height.saturating_sub(rows),
                ..below
            };
            if self.lists_clients() {
                self.render_clients(frame, list, index);
            }
        }
    }

    fn device_heading(&self, index: usize) -> Fact {
        let device = &self.site.devices[index];
        let state = trouble(device.state).unwrap_or("online");
        vec![
            Span::raw(" "),
            status_span(device.state),
            Span::raw(" "),
            Span::styled(full_name(device), theme::row_name(true)),
            Span::raw("  "),
            Span::styled(state, state_style(device.state)),
            Span::raw(" "),
        ]
    }

    fn device_facts(&self, index: usize) -> Vec<Fact> {
        let site = &self.site;
        let device = &site.devices[index];
        let mut facts = vec![vec![
            label(kind_label(device.device_type)),
            Span::raw(" "),
            plain(device.model.clone().unwrap_or_default()),
        ]];
        if let Some(address) = device.addresses().next() {
            facts.push(vec![label("IP "), plain(address.to_string())]);
        }
        facts.extend(self.uplink_fact(index));
        if let Some(count) = site.client_count(index) {
            facts.push(vec![label("clients "), plain(count.to_string())]);
        }
        let below = site.children(index).len();
        if below > 0 {
            facts.push(vec![label("devices below "), plain(below.to_string())]);
        }
        if let Some(rates) = traffic(device, fmt_rate) {
            facts.push(rates);
        }
        if device.firmware_updatable {
            facts.push(vec![Span::styled(
                "update available",
                Style::default().fg(theme::warning()),
            )]);
        }
        if device.state == DeviceState::Online
            && let Some(up) = device.stats.uptime_secs
        {
            facts.push(vec![label("up "), plain(fmt_uptime(up))]);
        }
        facts
    }

    /// What the device connects through. A gateway is where the network
    /// starts, so it has no uplink to be missing.
    fn uplink_fact(&self, index: usize) -> Option<Fact> {
        let site = &self.site;
        let Some((parent, kind)) = site.uplink(index) else {
            let gateway = site.devices[index].device_type == DeviceType::Gateway;
            return (!gateway).then(|| vec![label("uplink "), plain("unknown")]);
        };
        let mut fact = vec![label("uplink "), plain(full_name(&site.devices[parent]))];
        if kind == LinkKind::Mesh {
            fact.push(Span::styled(
                " over mesh",
                Style::default().fg(theme::info()),
            ));
        }
        if let Some(port) = site.uplink_port(index) {
            fact.push(plain(format!(" port {port}")));
        }
        if let Some(mbps) = site.link_speed(index) {
            fact.push(plain(format!(" at {}", speed_label(mbps))));
        }
        Some(fact)
    }

    /// The site at a glance: how many devices are online, the ones that
    /// are not by name while they are few, clients, and devices by kind.
    fn site_facts(&self) -> Vec<Fact> {
        let devices = &self.site.devices;
        let mut troubled: Vec<&Device> = devices
            .iter()
            .map(AsRef::as_ref)
            .filter(|device| trouble(device.state).is_some())
            .collect();
        troubled.sort_by_key(|device| trouble(device.state));
        let state = |state: DeviceState, what: String| {
            vec![
                status_span(state),
                Span::raw(" "),
                plain(what),
                Span::raw(" "),
                Span::styled(trouble(state).unwrap_or("online"), state_style(state)),
            ]
        };
        let online = devices.len() - troubled.len();
        let mut facts = vec![state(DeviceState::Online, online.to_string())];
        if troubled.len() <= NAMED_TROUBLE {
            facts.extend(
                troubled
                    .iter()
                    .map(|each| state(each.state, full_name(each))),
            );
        } else {
            let groups = troubled.chunk_by(|left, right| left.state == right.state);
            facts.extend(groups.map(|group| state(group[0].state, group.len().to_string())));
        }
        if let Some(clients) = self.site.total_clients() {
            facts.push(vec![plain(clients.to_string()), label(" clients")]);
        }
        for (kind, one, many) in [
            (DeviceType::Gateway, " gateway", " gateways"),
            (DeviceType::Switch, " switch", " switches"),
            (DeviceType::AccessPoint, " access point", " access points"),
        ] {
            match devices
                .iter()
                .filter(|device| device.device_type == kind)
                .count()
            {
                0 => {}
                1 => facts.push(vec![plain("1"), label(one)]),
                count => facts.push(vec![plain(count.to_string()), label(many)]),
            }
        }
        facts
    }

    /// The device's clients in columns, read down and then across. A click
    /// on one opens it, and one on the count of those left out opens the
    /// device.
    fn render_clients(&self, frame: &mut Frame, area: Rect, index: usize) {
        if area.is_empty() {
            return;
        }
        // What the search found by client comes first, where a cut list
        // cannot hide it.
        let by_client = self.found.as_ref().is_some_and(|found| found.by_client);
        let needle = self.needle().filter(|_| by_client);
        let mut clients: Vec<_> = self.site.clients_of(index).collect();
        let sought = |client: &Client| {
            needle
                .as_ref()
                .is_none_or(|query| client_matches(client, query))
        };
        clients.sort_by_key(|client| !sought(client));
        let total = clients.len();
        if total == 0 {
            let note = Line::from(vec![
                Span::raw(" ".repeat(INDENT)),
                label(self.no_clients_note(index)),
            ]);
            frame.render_widget(Paragraph::new(note), area);
            return;
        }
        let (columns, width) = self.client_columns(area.width);
        let rows = usize::from(area.height).min(total.div_ceil(columns));
        // The last cell says how many are left out, when any are.
        let shown = if total > rows * columns {
            rows * columns - 1
        } else {
            total
        };
        let cell = |at: usize| {
            let offset = |cells: usize| u16::try_from(cells).unwrap_or(u16::MAX);
            Rect {
                x: area.x + offset(INDENT + at / rows * (width + GAP)),
                y: area.y + offset(at % rows),
                width: offset(width),
                height: 1,
            }
            .intersection(area)
        };
        let mut hits = self.hits.borrow_mut();
        for (at, client) in clients.into_iter().take(shown).enumerate() {
            let link = client_link(client);
            let room = width.saturating_sub(link.width() + 1);
            let name = fit_cells(&client_name(client), room);
            let pad = " ".repeat(room + 1 - cell_width(&name).min(room));
            let style = Style::default().fg(if sought(client) {
                theme::accent_secondary()
            } else {
                theme::text_muted()
            });
            let entry = Line::from(vec![Span::styled(name, style), Span::raw(pad), link]);
            frame.render_widget(Paragraph::new(entry), cell(at));
            hits.push(cell(at), Target::Client(client.id.clone()));
        }
        if shown < total {
            let more = Span::styled(
                format!("+{} more", total - shown),
                Style::default()
                    .fg(theme::text_secondary())
                    .add_modifier(Modifier::BOLD),
            );
            frame.render_widget(Paragraph::new(more), cell(shown));
            // The device's own screen lists every one of them.
            let device = self.site.devices[index].id.clone();
            hits.push(cell(shown), Target::Device(device));
        }
    }

    /// Why a device's client list is empty.
    fn no_clients_note(&self, index: usize) -> &'static str {
        let site = &self.site;
        match site.client_count(index) {
            Some(0) => "no clients on this device",
            Some(_) if site.devices[index].device_type == DeviceType::Gateway => {
                "every client reaches the gateway through another device"
            }
            None if !site.has_clients() => "clients have not been reported yet",
            _ => "the client list does not say which clients are on this device",
        }
    }
}
