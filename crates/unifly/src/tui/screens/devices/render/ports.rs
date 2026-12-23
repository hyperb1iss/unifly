//! The Ports tab: the switch faceplate where there is room, and a port
//! list with a cursor that reaches every port.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use unifly_api::Device;
use unifly_api::model::{
    PoeMode, Port, PortConnector, PortMode, PortProfile, PortState, UplinkMedium,
};

use super::clients::client_name;
use super::detail::list_rows;
use super::grid;
use crate::tui::screens::devices::DevicesScreen;
use crate::tui::screens::devices::commands::device_name;
use crate::tui::screens::devices::detail::{Detail, Profiles, ordered_ports};
use crate::tui::table::{Sheet, known, marker};
use crate::tui::theme;
use crate::tui::widgets::bytes_fmt::fmt_link_speed;
use crate::tui::widgets::hyperchart::SwitchFaceplate;

/// Fewest ports worth a faceplate: an access point's one or two say
/// nothing the list does not.
const FACEPLATE_PORTS: usize = 4;

/// Narrowest pane the faceplate is drawn in.
const FACEPLATE_WIDTH: u16 = 44;

/// Port rows the list keeps when the faceplate is drawn above it.
const MIN_LIST_ROWS: u16 = 5;

pub(super) fn render(
    screen: &DevicesScreen,
    frame: &mut Frame,
    area: Rect,
    device: &Device,
    detail: &Detail,
) {
    let ports = ordered_ports(device);
    if ports.is_empty() {
        grid::note(frame, area, "This device reports no ports");
        return;
    }

    let note = profile_note(&detail.profiles);
    let note_rows = u16::from(note.is_some());
    let faceplate = faceplate_rows(&ports, area.width);
    let show_faceplate = faceplate > 0 && area.height >= faceplate + note_rows + 1 + MIN_LIST_ROWS;
    let layout = Layout::vertical([
        Constraint::Length(if show_faceplate { faceplate } else { 0 }),
        Constraint::Length(note_rows),
        Constraint::Min(0),
    ])
    .split(area);

    if show_faceplate {
        frame.render_widget(SwitchFaceplate::new(&device.ports), layout[0]);
    }
    if let Some(note) = note {
        let text = grid::truncate(&format!("  {note}"), usize::from(area.width));
        frame.render_widget(
            Paragraph::new(Span::styled(text, Style::default().fg(theme::text_muted()))),
            layout[1],
        );
    }
    let plugged_in: Vec<Option<String>> = ports
        .iter()
        .map(|port| plugged_in(screen, device, port.index))
        .collect();
    render_list(screen, frame, layout[2], &ports, &plugged_in, detail);
}

/// Rows the tab wants at `width`: the faceplate, the note about missing
/// profiles, and every port under the list's header.
pub(super) fn wanted_rows(device: &Device, detail: &Detail, width: u16) -> u16 {
    let ports = ordered_ports(device);
    if ports.is_empty() {
        return list_rows(0);
    }
    let note_rows = u16::from(profile_note(&detail.profiles).is_some());
    faceplate_rows(&ports, width)
        .saturating_add(note_rows)
        .saturating_add(list_rows(ports.len()))
}

/// Rows the faceplate takes at `width`, or none where it is not drawn: too
/// few ports to be worth one, or too narrow a pane.
fn faceplate_rows(ports: &[&Port], width: u16) -> u16 {
    if ports.len() >= FACEPLATE_PORTS && width >= FACEPLATE_WIDTH {
        faceplate_height(ports, width)
    } else {
        0
    }
}

/// Rows the faceplate takes at `width`: four per bank of ports, and the
/// legend. Mirrors how the widget wraps its banks.
fn faceplate_height(ports: &[&Port], width: u16) -> u16 {
    let max_index = ports.iter().map(|port| port.index).max().unwrap_or(0);
    let pairs = max_index.div_ceil(2).max(1);
    let pairs_per_bank = u32::from(width.saturating_sub(2) / 4).max(1);
    let banks = u16::try_from(pairs.div_ceil(pairs_per_bank)).unwrap_or(u16::MAX);
    banks.saturating_mul(4).saturating_add(1)
}

/// Why the profile columns are missing, when they are.
fn profile_note(profiles: &Profiles) -> Option<String> {
    match profiles {
        Profiles::Unasked | Profiles::Loaded(_) => None,
        Profiles::Loading => Some("Loading the port profiles\u{2026}".into()),
        Profiles::Unavailable(reason) => Some(format!("No port profiles: {reason}")),
    }
}

/// The speed a port's link runs at, or that it is down.
fn link_cell(port: &Port) -> Line<'static> {
    let color = Style::default();
    match port.state {
        PortState::Up => Line::styled(
            port.speed_mbps
                .map_or_else(|| "up".to_owned(), fmt_link_speed),
            color.fg(theme::success()),
        ),
        PortState::Down => Line::styled("down", color.fg(theme::text_muted())),
        PortState::Unknown => known::<&str>(None),
    }
}

/// The port's name: the one set in its profile, or the switch's own.
fn port_name(port: &Port, profile: Option<&PortProfile>) -> Option<String> {
    profile
        .and_then(|profile| profile.name.clone())
        .or_else(|| port.name.clone())
}

fn connector_label(connector: PortConnector) -> &'static str {
    match connector {
        PortConnector::Rj45 => "RJ45",
        PortConnector::Sfp => "SFP",
        PortConnector::SfpPlus => "SFP+",
        PortConnector::Sfp28 => "SFP28",
        PortConnector::Qsfp28 => "QSFP28",
    }
}

/// The port's PoE setting, and whether it is delivering power.
fn poe_cell(port: &Port, profile: Option<&PortProfile>) -> Line<'static> {
    let Some(poe) = &port.poe else {
        return known::<&str>(None);
    };
    // A mode the profile does not name follows whether power is on.
    let mode = match profile.and_then(|profile| profile.poe_mode) {
        Some(PoeMode::Passive24V) => "24V",
        Some(PoeMode::Passthrough) => "pass",
        Some(PoeMode::Auto) => "auto",
        Some(PoeMode::Other) | None if poe.enabled => "auto",
        Some(PoeMode::Off | PoeMode::Other) | None => "off",
    };
    let color = |color| Style::default().fg(color);
    if poe.enabled && poe.state == PortState::Up {
        Line::styled(format!("{mode} \u{26A1}"), color(theme::accent_secondary()))
    } else if poe.enabled {
        Line::styled(mode, color(theme::text_secondary()))
    } else {
        Line::styled(mode, color(theme::text_muted()))
    }
}

fn mode_label(profile: &PortProfile) -> Option<&'static str> {
    match profile.mode {
        PortMode::Access => Some("access"),
        PortMode::Trunk => Some("trunk"),
        PortMode::Mirror => Some("mirror"),
        PortMode::Unknown => None,
    }
}

/// The untagged network, by name where the controller resolved it.
fn native_label(profile: &PortProfile) -> Option<String> {
    profile
        .native_network_name
        .clone()
        .or_else(|| profile.native_vlan_id.map(|vlan| format!("VLAN {vlan}")))
}

/// The tagged networks, by name where the controller resolved them.
fn tagged_label(profile: &PortProfile) -> Option<String> {
    if profile.tagged_all {
        return Some("all".to_owned());
    }
    if !profile.tagged_network_names.is_empty() {
        return Some(profile.tagged_network_names.join(", "));
    }
    if !profile.tagged_vlan_ids.is_empty() {
        let vlans: Vec<String> = profile
            .tagged_vlan_ids
            .iter()
            .map(ToString::to_string)
            .collect();
        return Some(vlans.join(", "));
    }
    (profile.mode != PortMode::Unknown).then(|| "none".to_owned())
}

/// What is plugged into port `index` of `device`: the switch or access
/// point that uplinks through it, else the clients on it.
fn plugged_in(screen: &DevicesScreen, device: &Device, index: u32) -> Option<String> {
    let downstream = screen.devices.iter().find(|other| {
        let through = other.uplink_device_mac.as_ref() == Some(&device.mac)
            || other.uplink_device_id.as_ref() == Some(&device.id);
        through
            && other.uplink_port_idx == Some(index)
            && other.uplink_medium != Some(UplinkMedium::Wireless)
    });
    if let Some(downstream) = downstream {
        return Some(device_name(downstream).to_owned());
    }
    let mut clients = screen.clients.iter().filter(|client| {
        client.switch_port == Some(index)
            && screen
                .attach_device(client)
                .is_some_and(|at| at.id == device.id)
    });
    let first = client_name(clients.next()?).to_owned();
    Some(match clients.count() {
        0 => first,
        more => format!("{first} +{more}"),
    })
}

fn render_list(
    screen: &DevicesScreen,
    frame: &mut Frame,
    area: Rect,
    ports: &[&Port],
    plugged_in: &[Option<String>],
    detail: &Detail,
) {
    let profile = |row: usize| detail.profile(ports[row].index);
    let selected = detail.cursor_index();
    let len = ports.len();
    let mut sheet = Sheet::new(len, Some(selected));
    sheet.column("", |row| marker(row == selected)).tight();
    sheet
        .column("Port", |row| ports[row].index.to_string())
        .number();
    sheet
        .column("Name", |row| {
            let name = port_name(ports[row], profile(row));
            known(name.map(|name| Line::styled(name, theme::row_name(row == selected))))
        })
        .max(28)
        .shrink_to(8);
    // Where every port is named after what is on it, the names say it.
    let news = |row: usize| {
        let there = plugged_in[row].as_deref();
        there.is_some() && port_name(ports[row], profile(row)).as_deref() != there
    };
    if (0..len).any(news) {
        sheet
            .column("Connected", |row| known(plugged_in[row].clone()))
            .max(28)
            .rank(1);
    }
    sheet
        .column("Link", |row| link_cell(ports[row]))
        .at_least(8)
        .number();
    sheet.column("PoE", |row| poe_cell(ports[row], profile(row)));
    if (0..len).any(|row| profile(row).is_some()) {
        sheet.column("Mode", |row| known(profile(row).and_then(mode_label)));
        sheet
            .column("Native", |row| known(profile(row).and_then(native_label)))
            .max(40)
            .shrink_to(6);
        sheet
            .column("Tagged", |row| known(profile(row).and_then(tagged_label)))
            .max(40)
            .shrink_to(6);
    } else {
        // Until the profiles load there is still the hardware to show.
        sheet.column("Type", |row| {
            known(ports[row].connector.map(connector_label))
        });
        sheet
            .column("Max", |row| {
                known(ports[row].max_speed_mbps.map(fmt_link_speed))
            })
            .number();
    }

    let table = sheet.lay_out(area.width).into_table();
    let drawn = detail
        .scroll
        .render(frame, table, area, &detail.cursor, len);
    register_rows(screen, area, drawn.offset(), len);
}

/// Register each visible row of a detail list drawn in `area` under a
/// one-row header, first row `offset`, so a tap moves the cursor to it.
pub(super) fn register_rows(screen: &DevicesScreen, area: Rect, offset: usize, len: usize) {
    let mut hits = screen.detail_hits.borrow_mut();
    let body = Rect {
        y: area.y.saturating_add(1),
        height: area.height.saturating_sub(1),
        ..area
    };
    for (row, index) in (body.y..body.bottom()).zip(offset..len) {
        hits.rows.push(
            Rect {
                y: row,
                height: 1,
                ..body
            },
            index,
        );
    }
}
