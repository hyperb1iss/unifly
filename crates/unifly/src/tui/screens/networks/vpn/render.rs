use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::Line;

use crate::tui::screens::networks::NetworksScreen;
use crate::tui::screens::networks::list::Cursor;
use crate::tui::screens::networks::render::{name_cell, stepped_back};
use crate::tui::table::{Sheet, known};
use crate::tui::theme;
use crate::tui::widgets::bytes_fmt::{fmt_bytes_short, fmt_uptime};
use crate::tui::widgets::detail_grid::{DetailGrid, NONE};

use super::rows::{Kind, State, VpnRow};

/// A state's dot, word, and color. A dot is filled while traffic can flow.
fn state_look(state: &State) -> (&'static str, String, Color) {
    match state {
        State::Up => ("\u{25CF}", "up".into(), theme::success()),
        State::Serving { online, all } => {
            let users = match (online, all) {
                (0, true) => "on, idle".into(),
                (0, false) => "on".into(),
                (online, true) => format!("{online} online"),
                // At least these: someone else may be on it.
                (online, false) => format!("{online}+ online"),
            };
            ("\u{25CF}", users, theme::success())
        }
        State::Connecting => ("\u{25D0}", "connecting".into(), theme::warning()),
        State::Down => ("\u{25CB}", "down".into(), theme::error()),
        State::Off => ("\u{25CB}", "off".into(), theme::text_muted()),
        State::Other(words) => ("\u{25D0}", words.clone(), theme::warning()),
        State::Unknown => (" ", NONE.into(), theme::text_muted()),
    }
}

/// How a row's state reads. Someone who is not connected is offline, which
/// is no fault of the VPN's.
fn look(row: &VpnRow) -> (&'static str, String, Color) {
    match (row.kind, &row.state) {
        (Kind::RemoteUser, State::Up) => ("\u{25CF}", "online".into(), theme::success()),
        (Kind::RemoteUser, State::Down) => ("\u{25CB}", "offline".into(), theme::text_muted()),
        (_, state) => state_look(state),
    }
}

fn up_for(row: &VpnRow) -> Option<String> {
    // A clock behind the controller's gives a negative duration, which is
    // none at all.
    let since = || u64::try_from((Timestamp::now() - row.up_since?).as_secs()).ok();
    row.up_secs.or_else(since).map(fmt_uptime)
}

/// The first subnets, and how many more there are.
fn subnet_cell(subnets: &[String]) -> String {
    let (first, rest) = subnets.split_at(subnets.len().min(2));
    let shown = first.join(", ");
    if rest.is_empty() {
        shown
    } else {
        format!("{shown} +{}", rest.len())
    }
}

fn status_cell(row: &VpnRow) -> Line<'static> {
    let (dot, state, color) = look(row);
    let up_for = up_for(row).map_or_else(String::new, |up_for| format!(" {up_for}"));
    Line::styled(format!("{dot} {state}{up_for}"), color)
}

fn is_offline(row: &VpnRow) -> bool {
    row.kind == Kind::RemoteUser && row.state == State::Down
}

impl NetworksScreen {
    pub(in crate::tui::screens::networks) fn render_vpn_table(
        &self,
        frame: &mut Frame,
        area: Rect,
    ) {
        let list = &self.vpn.list;
        let rows = list.rows();
        let selected = list.selected_index();
        // A VPN that is off, and someone who is not connected, step back.
        let on = |row: &VpnRow| !matches!(row.state, State::Off) && !is_offline(row);
        let address = |text: String| Line::styled(text, theme::accent_tertiary());

        let mut sheet = Sheet::new(rows.len(), Some(selected));
        sheet
            .column(" Name", |index| {
                let row = &rows[index];
                // A server's users sit under it.
                let indent = if row.kind == Kind::RemoteUser {
                    "  "
                } else {
                    ""
                };
                name_cell(index == selected, on(row), format!("{indent}{}", row.name))
            })
            .max(33)
            .shrink_to(19);
        sheet.column("Kind", |index| {
            stepped_back(on(&rows[index]), rows[index].kind.label())
        });
        sheet.column("Protocol", |index| {
            stepped_back(on(&rows[index]), rows[index].protocol)
        });
        sheet
            .column("Status", |index| status_cell(&rows[index]))
            .at_least(15);
        sheet
            .column("Address", |index| {
                let row = &rows[index];
                stepped_back(on(row), known(row.address.clone().map(address)))
            })
            .max(46)
            .shrink_to(15);
        sheet
            .column("Subnets", |index| {
                let row = &rows[index];
                let subnets = (!row.subnets.is_empty()).then(|| subnet_cell(&row.subnets));
                stepped_back(on(row), known(subnets.map(address)))
            })
            .max(44)
            .rank(2);
        let moved = |bytes: Option<u64>| known(bytes.map(fmt_bytes_short));
        sheet
            .column("TX total", |index| {
                moved(rows[index].traffic.map(|both| both.0))
            })
            .rank(1)
            .number();
        sheet
            .column("RX total", |index| {
                moved(rows[index].traffic.map(|both| both.1))
            })
            .rank(1)
            .number();
        self.draw_sheet(frame, area, list, sheet);
    }

    pub(in crate::tui::screens::networks) fn vpn_detail(
        row: &VpnRow,
        width: u16,
    ) -> (String, Vec<Line<'static>>) {
        let value = Style::default().fg(theme::accent_secondary());
        let mut grid = DetailGrid::default();
        let (_, state, color) = look(row);
        let mut chars = state.chars();
        let state = chars
            .next()
            .map(|first| first.to_uppercase().chain(chars).collect::<String>())
            .unwrap_or_default();
        grid.field("Status", state, Style::default().fg(color));
        grid.field("Kind", row.kind.label(), value);
        grid.field("Protocol", row.protocol, value);
        let label = match row.kind {
            Kind::Server => "Listens on",
            Kind::RemoteUser => "VPN address",
            Kind::SiteToSite => "Far end",
            Kind::Client => "Server",
        };
        if let Some(address) = &row.address {
            grid.field(label, address.clone(), value);
        }
        if let Some(up_for) = up_for(row) {
            grid.field("Connected for", up_for, value);
        }
        for (label, fact) in &row.facts {
            grid.field(label, fact.clone(), value);
        }
        if let Some((sent, received)) = row.traffic {
            grid.field("TX total", fmt_bytes_short(sent), value);
            grid.field("RX total", fmt_bytes_short(received), value);
        }
        if !row.subnets.is_empty() {
            let label = match row.kind {
                Kind::Server => "VPN subnet",
                Kind::RemoteUser => "Routes",
                Kind::SiteToSite | Kind::Client => "Remote subnets",
            };
            grid.wide(label, row.subnets.join(", "), value);
        }
        (row.name.clone(), grid.lines(width))
    }
}
