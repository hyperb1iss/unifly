//! What a device shows on the map at each zoom level.

use ratatui::style::{Modifier, Style};
use ratatui::text::Span;

use unifly_api::{Device, DeviceState};

use super::site::{LinkKind, Site, full_name, kind_label, trouble};
use crate::tui::theme;
use crate::tui::widgets::bytes_fmt::fmt_rate_axis;
use crate::tui::widgets::status_indicator::status_span;

/// Widest a device name is drawn on the map. The panel under the map
/// spells out the selected one in full.
const NAME_MAX: usize = 20;

/// Fewest columns between the two ends of a row.
const SPLIT_GAP: usize = 2;

/// How close the map is, furthest first. Each step drops whole facts, so
/// no level ever cuts one short.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Level {
    /// One line a device, with no box around it.
    Names,
    /// One line in a box.
    Compact,
    /// Name, kind, and clients.
    Cards,
    /// Adds the model, the address, and the traffic.
    CloseUp,
}

impl Level {
    /// Every level, closest first.
    pub(super) const CLOSEST_FIRST: [Self; 4] =
        [Self::CloseUp, Self::Cards, Self::Compact, Self::Names];

    pub(super) fn closer(self) -> Option<Self> {
        match self {
            Self::Names => Some(Self::Compact),
            Self::Compact => Some(Self::Cards),
            Self::Cards => Some(Self::CloseUp),
            Self::CloseUp => None,
        }
    }

    pub(super) fn further(self) -> Option<Self> {
        match self {
            Self::Names => None,
            Self::Compact => Some(Self::Names),
            Self::Cards => Some(Self::Compact),
            Self::CloseUp => Some(Self::Cards),
        }
    }

    pub(super) fn boxed(self) -> bool {
        self != Self::Names
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Names => "names",
            Self::Compact => "compact",
            Self::Cards => "cards",
            Self::CloseUp => "close-up",
        }
    }
}

/// One row of a device: spans from the left edge, and for some a value
/// set against the right one.
pub(super) struct FaceRow {
    pub left: Vec<Span<'static>>,
    pub right: Option<Span<'static>>,
}

impl FaceRow {
    fn new(left: Vec<Span<'static>>) -> Self {
        Self { left, right: None }
    }

    pub(super) fn width(&self) -> usize {
        let left: usize = self.left.iter().map(Span::width).sum();
        left + self
            .right
            .as_ref()
            .map_or(0, |right| SPLIT_GAP + right.width())
    }
}

/// Width of `text` in terminal cells. Wide characters (CJK, most emoji)
/// take two cells, so a character count would under-size boxes for them.
pub(super) fn cell_width(text: &str) -> usize {
    Span::raw(text).width()
}

/// `text` in at most `max` cells, closing a cut with an ellipsis and never
/// splitting a wide character across the limit.
pub(super) fn fit_cells(text: &str, max: usize) -> String {
    if cell_width(text) <= max {
        return text.to_owned();
    }
    let mut fitted = String::new();
    let mut used = 1;
    for ch in text.chars() {
        used += cell_width(ch.encode_utf8(&mut [0; 4]));
        if used > max {
            break;
        }
        fitted.push(ch);
    }
    fitted.push('\u{2026}');
    fitted
}

/// A negotiated link speed, such as `2.5G`.
pub(super) fn speed_label(mbps: u32) -> String {
    match mbps {
        0..1000 => format!("{mbps}M"),
        _ if mbps.is_multiple_of(1000) => format!("{}G", mbps / 1000),
        _ => format!("{:.1}G", f64::from(mbps) / 1000.0),
    }
}

/// The color a state is written in, the one its glyph has.
pub(super) fn state_style(state: DeviceState) -> Style {
    status_span(state).style
}

pub(super) fn counted_clients(count: usize) -> String {
    match count {
        1 => "1 client".to_owned(),
        _ => format!("{count} clients"),
    }
}

/// A device's rates, up and then down, in the traffic colors.
pub(super) fn traffic(device: &Device, rate: impl Fn(u64) -> String) -> Option<Vec<Span<'static>>> {
    let bandwidth = device.stats.uplink_bandwidth.as_ref()?;
    let part = |arrow: char, bytes: u64, color| {
        Span::styled(
            format!("{arrow} {}", rate(bytes)),
            Style::default().fg(color),
        )
    };
    Some(vec![
        part(
            '\u{2191}',
            bandwidth.tx_bytes_per_sec,
            theme::accent_secondary(),
        ),
        Span::raw("  "),
        part(
            '\u{2193}',
            bandwidth.rx_bytes_per_sec,
            theme::accent_tertiary(),
        ),
    ])
}

#[allow(clippy::cast_precision_loss, clippy::as_conversions)]
fn short_rate(bytes_per_sec: u64) -> String {
    fmt_rate_axis(bytes_per_sec as f64)
}

/// The columns and rows [`face`] takes, which selecting it does not change.
pub(super) fn face_size(site: &Site, index: usize, level: Level) -> (usize, usize) {
    let rows = face(site, index, level, false);
    let width = rows.iter().map(FaceRow::width).max();
    (width.unwrap_or(0), rows.len())
}

/// The rows device `index` shows at `level`, inside its box if it has one.
pub(super) fn face(site: &Site, index: usize, level: Level, selected: bool) -> Vec<FaceRow> {
    let Some(device) = site.devices.get(index) else {
        return Vec::new();
    };
    let quiet = Style::default().fg(theme::text_secondary());
    let bright = Style::default().fg(theme::text_primary());
    let mut name = FaceRow::new(vec![
        status_span(device.state),
        Span::raw(" "),
        Span::styled(
            fit_cells(&full_name(device), NAME_MAX),
            theme::row_name(selected),
        ),
    ]);
    let trouble = trouble(device.state)
        .map(|word| Span::styled(word, state_style(device.state).add_modifier(Modifier::BOLD)));
    let clients = site.client_count(index);

    match level {
        Level::Names => {
            let status = trouble.or_else(|| Some(Span::styled(clients?.to_string(), quiet)));
            if let Some(status) = status {
                name.left.extend([Span::raw(" "), status]);
            }
            // No row between two lines of names has room to label a link.
            if let Some((_, LinkKind::Mesh)) = site.uplink(index) {
                name.left
                    .push(Span::styled(" mesh", Style::default().fg(theme::info())));
            }
            vec![name]
        }
        Level::Compact => {
            // The link into a device names its trouble. One with no known
            // uplink has only its box to say it in.
            let linked = site.uplink(index).is_some();
            name.right = match trouble {
                Some(word) => (!linked).then_some(word),
                None => clients.map(|count| Span::styled(count.to_string(), quiet)),
            };
            vec![name]
        }
        Level::Cards | Level::CloseUp => {
            let mut rows = vec![
                name,
                FaceRow::new(vec![Span::styled(kind_label(device.device_type), quiet)]),
            ];
            let dash = || Span::styled("\u{2500}", Style::default().fg(theme::text_muted()));
            if level == Level::CloseUp {
                let or_dash = |text: Option<String>| {
                    FaceRow::new(vec![
                        text.map_or_else(dash, |text| Span::styled(text, quiet)),
                    ])
                };
                rows.push(or_dash(
                    device
                        .model
                        .as_ref()
                        .map(|model| fit_cells(model, NAME_MAX)),
                ));
                // An IPv6 address would stretch every box in the row; the
                // panel under the map has it.
                rows.push(or_dash(
                    device
                        .ip
                        .filter(std::net::IpAddr::is_ipv4)
                        .map(|ip| ip.to_string()),
                ));
            }
            // A device that is down or restarting has no traffic to miss.
            let idle = if trouble.is_some() {
                Span::raw("")
            } else {
                dash()
            };
            rows.push(FaceRow::new(vec![trouble.unwrap_or_else(|| {
                clients.map_or_else(dash, |count| Span::styled(counted_clients(count), bright))
            })]));
            if level == Level::CloseUp {
                rows.push(FaceRow::new(
                    traffic(device, short_rate).unwrap_or_else(|| vec![idle]),
                ));
            }
            rows
        }
    }
}
