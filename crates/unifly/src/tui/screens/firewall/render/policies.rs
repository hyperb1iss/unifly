//! The Policies and Zones tables.

use std::collections::HashMap;
use std::sync::Arc;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Table};
use unifly_api::EntityId;
use unifly_api::model::{FirewallAction, FirewallPolicy, FirewallZone, IpVersion};

use super::detail::origin_label;
use super::{enabled_cell, position_cell};
use crate::tui::screens::firewall::FirewallScreen;
use crate::tui::screens::firewall::reorder::{Stage, is_fixed};
use crate::tui::table::{Laid, Sheet, group_row, known, marker};
use crate::tui::theme;
use crate::tui::widgets::click::Click;
use crate::tui::widgets::detail_grid::NONE;

/// The mark on a policy the controller keeps in place: it cannot be moved
/// or deleted.
pub(super) const FIXED_MARK: &str = "\u{25A3}";

/// One row of the Policies table as drawn.
enum Shown {
    /// The zone pair the policies under it run between.
    Pair(String),
    /// A policy, by its row in the table's data.
    Policy(usize),
}

impl FirewallScreen {
    /// The Policies table's rows under their zone pairs, and each policy's
    /// place in its pair, counted from one.
    fn policy_rows(&self, view: &[Arc<FirewallPolicy>]) -> (Vec<Shown>, Vec<usize>) {
        let zone_names = self.zone_names();
        let zone = |id: Option<&EntityId>| {
            id.and_then(|id| zone_names.get(id).copied())
                .unwrap_or(NONE)
        };

        let mut shown = Vec::new();
        let mut positions = Vec::new();
        let mut previous_pair = None;
        let mut position = 0;
        for (index, policy) in view.iter().enumerate() {
            let pair = (
                policy.source.zone_id.as_ref(),
                policy.destination.zone_id.as_ref(),
            );
            if previous_pair != Some(pair) {
                shown.push(Shown::Pair(format!(
                    "{} \u{2192} {}",
                    zone(pair.0),
                    zone(pair.1)
                )));
                previous_pair = Some(pair);
                position = 0;
            }
            position += 1;
            shown.push(Shown::Policy(index));
            positions.push(position);
        }
        (shown, positions)
    }

    /// Whether `policy` is the one being moved: `Some(true)` while the move
    /// is still only on screen, `Some(false)` once it is on its way.
    fn moving(&self, policy: &FirewallPolicy) -> Option<bool> {
        self.reorder
            .as_ref()
            .filter(|reorder| reorder.policy.id == policy.id)
            .map(|reorder| reorder.stage == Stage::Draft)
    }

    /// The Policies table at `width`, a row to each policy in `view`.
    fn policy_table<'a>(
        &'a self,
        view: &'a [Arc<FirewallPolicy>],
        positions: &'a [usize],
        selected: usize,
        width: u16,
    ) -> Laid<'a> {
        let last = positions.iter().copied().max().unwrap_or(0);
        let mut sheet = Sheet::new(view.len(), Some(selected));
        sheet
            .column(" #", move |row| {
                let mark = match self.moving(&view[row]) {
                    Some(_) => Span::raw("\u{2195}"),
                    None => marker(row == selected),
                };
                position_cell(mark, positions[row], last)
            })
            .number()
            .tight();
        sheet
            .column("On", |row| enabled_cell(view[row].enabled))
            .tight();
        sheet
            .column("", |row| {
                let mark = if is_fixed(&view[row]) {
                    FIXED_MARK
                } else {
                    " "
                };
                Line::styled(mark, Style::default().fg(theme::text_muted()))
            })
            .tight();
        sheet
            .column("Name", move |row| {
                // A policy being moved wears the style of its whole row.
                let style = match self.moving(&view[row]) {
                    Some(_) => Style::default(),
                    None => theme::row_name(row == selected),
                };
                Line::styled(view[row].name.clone(), style)
            })
            .max(40)
            .shrink_to(12);
        sheet
            .column("Action", |row| {
                let action = view[row].action;
                let color = match self.moving(&view[row]) {
                    Some(false) => theme::text_muted(),
                    _ => action_color(action),
                };
                Line::styled(action_label(action), Style::default().fg(color))
            })
            .at_least(6);
        sheet
            .column("Protocol", |row| {
                let protocol = view[row].protocol_summary.clone();
                protocol.unwrap_or_else(|| "Any".into())
            })
            .max(12);
        sheet
            .column("Source", |row| known(view[row].source_summary.clone()))
            .max(48)
            .shrink_to(8);
        sheet
            .column("Destination", |row| {
                known(view[row].destination_summary.clone())
            })
            .max(48)
            .shrink_to(11);
        sheet
            .column("States", |row| states_label(&view[row]))
            .max(32)
            .rank(2);
        sheet
            .column("IP", |row| ip_version_label(view[row].ip_version))
            .rank(3);
        sheet
            .column("Log", |row| {
                if view[row].logging_enabled {
                    Line::styled("on", Style::default().fg(theme::accent_secondary()))
                } else {
                    Line::styled("off", Style::default().fg(theme::text_muted()))
                }
            })
            .rank(1);
        sheet.lay_out(width)
    }

    pub(super) fn render_policies(&self, frame: &mut Frame, area: Rect) {
        let selected_idx = self.policy_table.selected().unwrap_or(0);
        let view = self.policy_view();
        let (shown, positions) = self.policy_rows(&view);
        let Laid {
            header,
            rows: policies,
            widths,
        } = self.policy_table(&view, &positions, selected_idx, area.width);
        let row = |y: u16| Rect {
            y,
            height: 1,
            ..area
        };
        frame.render_widget(Table::new([header], widths.clone()), row(area.y));

        // The table scrolls by hand: a zone-pair row is not a policy, so
        // the cursor never rests on one, and the pair above the selected
        // policy stays in view with it.
        let body = usize::from(area.height.saturating_sub(1));
        let selected_row = shown
            .iter()
            .position(|row| matches!(row, Shown::Policy(index) if *index == selected_idx))
            .unwrap_or(0);
        let lead = usize::from(
            selected_row > 0 && matches!(shown.get(selected_row - 1), Some(Shown::Pair(_))),
        );
        let mut offset = self
            .policy_offset
            .get()
            .min(shown.len().saturating_sub(body));
        offset = offset.min(selected_row - lead);
        if body > 0 && selected_row >= offset + body {
            offset = selected_row + 1 - body;
        }
        self.policy_offset.set(offset);

        let mut policies = policies.into_iter().map(Some).collect::<Vec<_>>();
        let rows = (area.y.saturating_add(1)..area.bottom()).zip(shown.iter().skip(offset));
        for (y, shown) in rows {
            match shown {
                Shown::Pair(label) => {
                    frame.render_widget(Paragraph::new(group_row(label, area.width)), row(y));
                }
                Shown::Policy(index) => {
                    let Some(line) = policies.get_mut(*index).and_then(Option::take) else {
                        continue;
                    };
                    // A policy picked up to move stands out; once sent it
                    // steps back until the controller has it.
                    let line = match self.moving(&view[*index]) {
                        Some(true) => line.style(
                            Style::default()
                                .fg(theme::warning())
                                .add_modifier(Modifier::BOLD),
                        ),
                        Some(false) => line.style(Style::default().fg(theme::text_muted())),
                        None => line,
                    };
                    frame.render_widget(Table::new([line], widths.clone()), row(y));
                    self.hits.borrow_mut().push(row(y), Click::Row(*index));
                }
            }
        }
    }

    pub(super) fn render_zones(&self, frame: &mut Frame, area: Rect) {
        let selected = self.zone_table.selected().unwrap_or(0);
        let network_names: HashMap<&EntityId, &str> = self
            .networks
            .iter()
            .map(|network| (&network.id, network.name.as_str()))
            .collect();

        let zones = &self.zones;
        let len = zones.len();
        let mut sheet = Sheet::new(len, Some(selected));
        sheet
            .column(" Name", |row| {
                let name = Span::styled(zones[row].name.clone(), theme::row_name(row == selected));
                Line::from(vec![marker(row == selected), name])
            })
            .max(32)
            .shrink_to(10);
        sheet
            .column("Policies", |row| {
                self.zone_policy_count(&zones[row]).to_string()
            })
            .number();
        sheet
            .column("Networks", |row| {
                zone_networks_label(&zones[row], &network_names)
            })
            .max(80)
            .shrink_to(10);
        sheet
            .column("Origin", |row| origin_label(zones[row].origin))
            .rank(1);

        let table = sheet.lay_out(area.width).into_table();
        let state = self
            .zone_scroll
            .render(frame, table, area, &self.zone_table, len);
        self.hits.borrow_mut().push_table_rows(area, &state, len);
    }

    fn zone_names(&self) -> HashMap<&EntityId, &str> {
        self.zones
            .iter()
            .map(|zone| (&zone.id, zone.name.as_str()))
            .collect()
    }

    /// The names of a policy's source and destination zones.
    pub(super) fn zone_pair_label(&self, policy: &FirewallPolicy) -> String {
        let names = self.zone_names();
        let zone = |id: Option<&EntityId>| id.and_then(|id| names.get(id).copied()).unwrap_or(NONE);
        format!(
            "{} \u{2192} {}",
            zone(policy.source.zone_id.as_ref()),
            zone(policy.destination.zone_id.as_ref())
        )
    }

    /// Policies whose source or destination is `zone`: `(from, to)`.
    pub(super) fn zone_policy_counts(&self, zone: &FirewallZone) -> (usize, usize) {
        let count = |from: bool| {
            self.policies
                .iter()
                .filter(|policy| {
                    let endpoint = if from {
                        &policy.source
                    } else {
                        &policy.destination
                    };
                    endpoint.zone_id.as_ref() == Some(&zone.id)
                })
                .count()
        };
        (count(true), count(false))
    }

    /// Policies whose source or destination is `zone`.
    fn zone_policy_count(&self, zone: &FirewallZone) -> usize {
        self.policies
            .iter()
            .filter(|policy| {
                policy.source.zone_id.as_ref() == Some(&zone.id)
                    || policy.destination.zone_id.as_ref() == Some(&zone.id)
            })
            .count()
    }
}

/// The zone's member networks by name; a count when some are unknown.
pub(super) fn zone_networks_label(zone: &FirewallZone, names: &HashMap<&EntityId, &str>) -> String {
    let resolved: Vec<&str> = zone
        .network_ids
        .iter()
        .filter_map(|id| names.get(id).copied())
        .collect();
    match zone.network_ids.len() {
        0 => NONE.into(),
        count if resolved.len() < count => {
            format!("{count} network{}", if count == 1 { "" } else { "s" })
        }
        _ => resolved.join(", "),
    }
}

pub(super) fn action_label(action: FirewallAction) -> &'static str {
    match action {
        FirewallAction::Allow => "Allow",
        FirewallAction::Block => "Block",
        FirewallAction::Reject => "Reject",
    }
}

pub(super) fn action_color(action: FirewallAction) -> ratatui::style::Color {
    match action {
        FirewallAction::Allow => theme::success(),
        FirewallAction::Block => theme::error(),
        FirewallAction::Reject => theme::accent_tertiary(),
    }
}

/// The connection states a policy matches: "Established, related".
pub(super) fn states_label(policy: &FirewallPolicy) -> String {
    let states = policy.connection_states.join(", ").to_lowercase();
    let mut letters = states.chars();
    letters.next().map_or_else(
        || "Any".to_owned(),
        |first| first.to_uppercase().chain(letters).collect(),
    )
}

pub(super) fn ip_version_label(version: IpVersion) -> &'static str {
    match version {
        IpVersion::Ipv4 => "IPv4",
        IpVersion::Ipv6 => "IPv6",
        IpVersion::Both => "IPv4 and IPv6",
    }
}

#[cfg(test)]
mod tests;
