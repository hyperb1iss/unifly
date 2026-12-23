//! The ACL Rules and NAT tables.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;
use unifly_api::model::{AclAction, AclRuleType};

use super::{enabled_cell, position_cell};
use crate::tui::screens::firewall::FirewallScreen;
use crate::tui::table::{Sheet, known, marker};
use crate::tui::theme;
use crate::tui::widgets::detail_grid::NONE;

impl FirewallScreen {
    pub(super) fn render_acl_rules(&self, frame: &mut Frame, area: Rect) {
        let selected = self.acl_table.selected().unwrap_or(0);
        let rules = &self.acl_rules;
        let len = rules.len();
        let mut sheet = Sheet::new(len, Some(selected));
        lead_columns(&mut sheet, len, selected, |row| {
            (rules[row].enabled, rules[row].name.clone())
        });
        sheet.column("Type", |row| acl_type_label(rules[row].rule_type));
        sheet.column("Action", |row| {
            let (label, color) = match rules[row].action {
                AclAction::Allow => ("Allow", theme::success()),
                AclAction::Block => ("Block", theme::error()),
            };
            Line::styled(label, Style::default().fg(color))
        });
        sheet
            .column("Source", |row| known(rules[row].source_summary.clone()))
            .max(48)
            .shrink_to(8);
        sheet
            .column("Destination", |row| {
                known(rules[row].destination_summary.clone())
            })
            .max(48)
            .shrink_to(11);
        sheet
            .column("Scope", |row| rules[row].scope_summary())
            .max(48)
            .rank(1);

        let table = sheet.lay_out(area.width).into_table();
        let state = self
            .acl_scroll
            .render(frame, table, area, &self.acl_table, len);
        self.hits.borrow_mut().push_table_rows(area, &state, len);
    }

    pub(super) fn render_nat_policies(&self, frame: &mut Frame, area: Rect) {
        let selected = self.nat_table.selected().unwrap_or(0);
        let rules = &self.nat_policies;
        let len = rules.len();
        let mut sheet = Sheet::new(len, Some(selected));
        lead_columns(&mut sheet, len, selected, |row| {
            (rules[row].enabled, rules[row].name.clone())
        });
        sheet.column("Type", |row| format!("{:?}", rules[row].nat_type));
        sheet
            .column("Protocol", |row| {
                known(rules[row].protocol.as_ref().map(|name| name.to_uppercase()))
            })
            .max(10);
        sheet
            .column("Source", |row| {
                nat_endpoint(
                    rules[row].src_address.as_ref(),
                    rules[row].src_port.as_ref(),
                )
            })
            .max(48)
            .rank(1);
        sheet
            .column("Destination", |row| {
                nat_endpoint(
                    rules[row].dst_address.as_ref(),
                    rules[row].dst_port.as_ref(),
                )
            })
            .max(48)
            .shrink_to(11);
        sheet
            .column("Translation", |row| {
                let translated = nat_endpoint(
                    rules[row].translated_address.as_ref(),
                    rules[row].translated_port.as_ref(),
                );
                Line::styled(translated, Style::default().fg(theme::accent_tertiary()))
            })
            .max(48)
            .shrink_to(11);

        let table = sheet.lay_out(area.width).into_table();
        let state = self
            .nat_scroll
            .render(frame, table, area, &self.nat_table, len);
        self.hits.borrow_mut().push_table_rows(area, &state, len);
    }
}

/// The columns every rule table opens with: its place in the evaluation
/// order, whether it is on, and its name. `rule` gives the last two.
fn lead_columns<'a>(
    sheet: &mut Sheet<'a>,
    len: usize,
    selected: usize,
    rule: impl Fn(usize) -> (bool, String) + Copy + 'a,
) {
    sheet
        .column(" #", move |row| {
            position_cell(marker(row == selected), row + 1, len)
        })
        .number()
        .tight();
    sheet
        .column("On", move |row| enabled_cell(rule(row).0))
        .tight();
    sheet
        .column("Name", move |row| {
            Line::styled(rule(row).1, theme::row_name(row == selected))
        })
        .max(40)
        .shrink_to(12);
}

/// `address:port` for a NAT match or translation, `*` standing in for a
/// missing address.
pub(super) fn nat_endpoint(address: Option<&String>, port: Option<&String>) -> String {
    match (address, port) {
        (Some(address), Some(port)) => format!("{address}:{port}"),
        (Some(address), None) => address.clone(),
        (None, Some(port)) => format!("*:{port}"),
        (None, None) => NONE.into(),
    }
}

pub(super) fn acl_type_label(rule_type: AclRuleType) -> &'static str {
    match rule_type {
        AclRuleType::Ipv4 => "IPv4",
        AclRuleType::Mac => "MAC",
    }
}
