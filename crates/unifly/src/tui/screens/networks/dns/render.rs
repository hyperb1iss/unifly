use std::net::IpAddr;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;

use unifly_api::Client;
use unifly_api::model::{DnsPolicy, DnsPolicyType};

use crate::tui::screens::networks::NetworksScreen;
use crate::tui::screens::networks::list::Cursor;
use crate::tui::screens::networks::render::{name_cell, stepped_back};
use crate::tui::screens::networks::state::format_lease_time;
use crate::tui::table::{Sheet, known};
use crate::tui::theme;
use crate::tui::widgets::detail_grid::{DetailGrid, NONE};

use super::{answer, owner_name};

impl NetworksScreen {
    pub(in crate::tui::screens::networks) fn render_dns_table(
        &self,
        frame: &mut Frame,
        area: Rect,
    ) {
        let rows = self.dns.rows();
        let selected = self.dns.selected_index();
        // A record that is switched off answers nothing, so its row steps
        // back.
        let cell = |index: usize, line: Line<'static>| stepped_back(rows[index].enabled, line);

        let mut sheet = Sheet::new(rows.len(), Some(selected));
        sheet
            .column(" Name", |index| {
                let record = &rows[index];
                name_cell(index == selected, record.enabled, owner_name(record))
            })
            .max(49)
            .shrink_to(21);
        sheet.column("Type", |index| {
            cell(index, rows[index].policy_type.to_string().into())
        });
        sheet
            .column("Answers with", |index| {
                let answer = Line::styled(answer(&rows[index]), theme::accent_tertiary());
                cell(index, answer)
            })
            .max(72)
            .shrink_to(16);
        sheet
            .column("TTL", |index| {
                let ttl = rows[index].ttl_seconds;
                cell(index, known(ttl.map(|ttl| format_lease_time(ttl.into()))))
            })
            .number();
        sheet.column("On", |index| {
            if rows[index].enabled {
                Line::styled("\u{2713}", theme::success())
            } else {
                Line::styled("\u{2717}", theme::border_unfocused())
            }
        });
        self.draw_sheet(frame, area, &self.dns, sheet);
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
