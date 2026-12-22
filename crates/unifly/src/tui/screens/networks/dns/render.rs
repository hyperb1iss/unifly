use std::net::IpAddr;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::widgets::{Cell, Row, Table};

use unifly_api::Client;
use unifly_api::model::{DnsPolicy, DnsPolicyType};

use crate::tui::screens::networks::NetworksScreen;
use crate::tui::screens::networks::list::Cursor;
use crate::tui::screens::networks::state::format_lease_time;
use crate::tui::table::{Column, header_row, plan_columns};
use crate::tui::theme;
use crate::tui::widgets::detail_grid::{DetailGrid, NONE};

use super::{answer, owner_name};

struct RecordCells {
    name: String,
    kind: String,
    answer: String,
    ttl: String,
    enabled: bool,
}

impl RecordCells {
    fn new(record: &DnsPolicy) -> Self {
        Self {
            name: owner_name(record),
            kind: record.policy_type.to_string(),
            answer: answer(record),
            ttl: record
                .ttl_seconds
                .map_or_else(|| NONE.into(), |ttl| format_lease_time(ttl.into())),
            enabled: record.enabled,
        }
    }

    fn row(self, is_selected: bool) -> Row<'static> {
        let prefix = if is_selected { "\u{25B8}" } else { " " };
        // A record that is switched off answers nothing, so its row steps
        // back.
        let color = |color| {
            Style::default().fg(if self.enabled {
                color
            } else {
                theme::text_muted()
            })
        };
        let name_style = if is_selected {
            theme::row_name(true)
        } else {
            color(theme::accent_secondary())
        };
        let (glyph, glyph_color) = if self.enabled {
            ("\u{2713}", theme::success())
        } else {
            ("\u{2717}", theme::border_unfocused())
        };
        let row_style = if is_selected {
            theme::table_selected()
        } else {
            color(theme::text_secondary())
        };
        Row::new(vec![
            Cell::from(format!("{prefix}{}", self.name)).style(name_style),
            Cell::from(self.kind),
            Cell::from(self.answer).style(color(theme::accent_tertiary())),
            Cell::from(Line::from(self.ttl).right_aligned()),
            Cell::from(glyph).style(Style::default().fg(glyph_color)),
        ])
        .style(row_style)
    }
}

impl NetworksScreen {
    pub(in crate::tui::screens::networks) fn render_dns_table(
        &self,
        frame: &mut Frame,
        area: Rect,
    ) {
        let selected = self.dns.selected_index();
        let cells: Vec<RecordCells> = self
            .dns
            .rows()
            .iter()
            .map(|record| RecordCells::new(record))
            .collect();
        let columns = [
            Column::fit("Name", cells.iter().map(|c| &c.name), 48)
                .pad(1)
                .shrink_to(20),
            Column::fit("Type", cells.iter().map(|c| &c.kind), 7),
            Column::fit("Answers with", cells.iter().map(|c| &c.answer), 72).shrink_to(16),
            Column::fit("TTL", cells.iter().map(|c| &c.ttl), 7),
            Column::fixed(2),
        ];
        let header = header_row([
            Line::from(" Name"),
            Line::from("Type"),
            Line::from("Answers with"),
            Line::from("TTL").right_aligned(),
            Line::from("On"),
        ]);
        let len = cells.len();
        let rows: Vec<Row> = cells
            .into_iter()
            .enumerate()
            .map(|(index, cells)| cells.row(index == selected))
            .collect();
        let table = Table::new(rows, plan_columns(&columns, area.width)).header(header);
        let state = self
            .dns
            .scroll
            .render(frame, table, area, self.dns.state(), len);
        self.hits.borrow_mut().push_table_rows(area, &state, len);
    }

    /// Everything known about a record, and which host has the address it
    /// answers with.
    pub(in crate::tui::screens::networks) fn dns_detail(
        &self,
        record: &DnsPolicy,
        width: u16,
    ) -> (String, Vec<Line<'static>>) {
        let value = Style::default().fg(theme::accent_secondary());
        let muted = Style::default().fg(theme::text_muted());
        let mut grid = DetailGrid::default();
        let (status, style) = if record.enabled {
            ("Enabled", theme::success())
        } else {
            ("Disabled", theme::warning())
        };
        grid.field("Status", status, Style::default().fg(style));
        grid.field("Type", record.policy_type.to_string(), value);
        if let Some(ttl) = record.ttl_seconds {
            grid.field("TTL", format_lease_time(ttl.into()), value);
        }
        match record.policy_type {
            DnsPolicyType::ARecord | DnsPolicyType::AaaaRecord => {
                grid.field("Address", record.value.clone(), value);
                if let Ok(address) = record.value.parse::<IpAddr>() {
                    match self.host_at(address) {
                        Some(host) => grid.field("Host", host, value),
                        None if self.clients.is_empty() && self.devices.is_empty() => {
                            grid.field("Host", NONE, muted)
                        }
                        None => grid.field("Host", "nothing online has it", muted),
                    };
                }
            }
            DnsPolicyType::CnameRecord => {
                grid.wide("Points to", answer(record), value);
            }
            DnsPolicyType::MxRecord => {
                grid.wide("Mail server", answer(record), value);
            }
            DnsPolicyType::TxtRecord => {
                grid.wide("Text", answer(record), value);
            }
            DnsPolicyType::SrvRecord => {
                grid.wide("Server", answer(record), value);
            }
            DnsPolicyType::ForwardDomain => {
                grid.wide("DNS server", answer(record), value);
            }
        }
        for (label, number) in [("Priority", record.priority), ("Weight", record.weight)] {
            if let Some(number) = number {
                grid.field(label, number.to_string(), value);
            }
        }
        (owner_name(record), grid.lines(width))
    }

    /// The client or device that has an address now, by name.
    fn host_at(&self, address: IpAddr) -> Option<String> {
        let holds = |client: &Client| {
            client.ip == Some(address)
                || matches!(address, IpAddr::V6(v6) if client.ipv6_addresses.contains(&v6))
        };
        if let Some(client) = self.clients.iter().find(|client| holds(client)) {
            let name = client.name.as_ref().or(client.hostname.as_ref());
            return Some(name.map_or_else(|| client.mac.to_string(), Clone::clone));
        }
        self.devices
            .iter()
            .find(|device| device.ip == Some(address))
            .map(|device| {
                let name = device.name.as_ref().or(device.model.as_ref());
                name.map_or_else(|| device.mac.to_string(), Clone::clone)
            })
    }
}
