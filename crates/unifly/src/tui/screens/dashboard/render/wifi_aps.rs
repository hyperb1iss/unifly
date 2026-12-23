use std::fmt::Write as _;
use std::sync::Arc;

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use unifly_api::{Device, DeviceState, DeviceType};

use crate::tui::action::Action;
use crate::tui::screens::events::render::clip;
use crate::tui::theme;
use crate::tui::widgets::bytes_fmt;
use crate::tui::widgets::click::{self, Click};
use crate::tui::widgets::status_indicator::status_span;

use super::super::DashboardScreen;
use super::super::experience::{self, Experience};
use super::super::focus::Panel;
use super::{counting_rest, muted_line};

/// Widest an access point's name is drawn.
const NAME_MAX: usize = 16;

/// How a column of channels is written.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ChannelForm {
    /// Band and channel: `2G:1 5G:36`.
    Labelled,
    /// Channels alone, low band first: `1/36`.
    Bare,
}

/// An access point's channels in `form`.
fn channels(ap: &Device, form: ChannelForm) -> String {
    let radios = ap.radios.iter().map(|radio| {
        let band = if radio.frequency_ghz >= 5.9 {
            "6G"
        } else if radio.frequency_ghz >= 4.9 {
            "5G"
        } else {
            "2G"
        };
        let channel = radio
            .channel
            .map_or_else(|| "─".into(), |channel| channel.to_string());
        (band, channel)
    });
    match form {
        ChannelForm::Labelled => radios
            .map(|(band, channel)| format!("{band}:{channel}"))
            .collect::<Vec<_>>()
            .join(" "),
        ChannelForm::Bare => radios
            .map(|(_, channel)| channel)
            .collect::<Vec<_>>()
            .join("/"),
    }
}

/// The fullest form in which every one of `aps` fits `width` whole, so
/// the column reads one way and no value is cut partway. `None` when not
/// even the bare channels fit.
fn channel_form(aps: &[&Arc<Device>], width: usize) -> Option<ChannelForm> {
    [ChannelForm::Labelled, ChannelForm::Bare]
        .into_iter()
        .find(|form| aps.iter().all(|ap| channels(ap, *form).len() <= width))
}

/// Narrowest and widest the airtime bar is drawn.
const AIR_BAR_MIN: usize = 4;
const AIR_BAR_MAX: usize = 12;
/// Columns of the airtime cell besides its bar: a gap, a percentage, and
/// the panel's margin.
const AIR_REST: usize = 1 + " 100%".len() + 1;
/// Airtime, in percent, from which clients have to wait their turn. Most
/// of the scale is ordinary use, so only this is colored.
const AIR_CROWDED: f64 = 70.0;

/// How busy the air is on an access point's busiest radio, in percent.
fn airtime(ap: &Device) -> Option<f64> {
    ap.radios
        .iter()
        .filter_map(|radio| radio.channel_utilization_pct)
        .max_by(f64::total_cmp)
}

fn air_spans(ap: &Device, bar: usize) -> Vec<Span<'static>> {
    let muted = Style::default().fg(theme::text_muted());
    let Some(busy) = airtime(ap) else {
        return vec![Span::styled(
            format!("{:>width$}", "─", width = AIR_REST + bar - 1),
            muted,
        )];
    };
    let color = if busy >= AIR_CROWDED {
        theme::error()
    } else {
        theme::accent_secondary()
    };
    let (filled, empty) = bytes_fmt::fmt_pct_bar(busy, u16::try_from(bar).unwrap_or(0));
    vec![
        Span::raw(" "),
        Span::styled(filled, Style::default().fg(color)),
        Span::styled(empty, Style::default().fg(theme::bg_highlight())),
        Span::styled(format!("{busy:>4.0}%"), muted),
    ]
}

/// What an access point that is not serving clients is doing, short
/// enough for the columns its figures would take.
fn state_word(state: DeviceState) -> &'static str {
    match state {
        DeviceState::Online => "online",
        DeviceState::Offline => "offline",
        DeviceState::ConnectionInterrupted => "lost",
        DeviceState::Isolated => "isolated",
        DeviceState::PendingAdoption => "to adopt",
        DeviceState::Updating => "updating",
        DeviceState::GettingReady => "starting",
        DeviceState::Adopting => "adopting",
        DeviceState::Deleting => "removing",
        _ => "unknown",
    }
}

/// The columns one frame has room for.
struct Columns {
    name: usize,
    /// How channels are written and how wide, where they fit.
    channels: Option<(ChannelForm, usize)>,
    /// The airtime bar's width, where it fits and something reports it.
    air_bar: Option<usize>,
}

const DOT_COLUMN: usize = 3;
const CLIENTS_COLUMN: usize = 4;
const EXPERIENCE_COLUMN: usize = 5;

impl Columns {
    fn plan(shown: &[&Arc<Device>], width: usize) -> Self {
        // The name column is as wide as the longest name, so the others
        // get every cell the names do not need.
        let longest = shown
            .iter()
            .map(|ap| Span::raw(ap_name(ap)).width())
            .max()
            .unwrap_or(2);
        let remaining = width.saturating_sub(DOT_COLUMN + CLIENTS_COLUMN + EXPERIENCE_COLUMN);
        let name = longest.clamp(2, NAME_MAX).min(remaining.max(2));
        let room = remaining.saturating_sub(name + 1);
        let channels = shown
            .iter()
            .any(|ap| !ap.radios.is_empty())
            .then(|| channel_form(shown, room))
            .flatten()
            .map(|form| {
                let written = shown.iter().map(|ap| channels(ap, form).len());
                (form, written.max().unwrap_or(0).max("Chan".len()))
            });
        let air_bar = channels
            .map(|(_, used)| room.saturating_sub(used + AIR_REST).min(AIR_BAR_MAX))
            .filter(|bar| *bar >= AIR_BAR_MIN)
            .filter(|_| shown.iter().any(|ap| airtime(ap).is_some()));
        Self {
            name,
            channels,
            air_bar,
        }
    }

    fn header(&self) -> Line<'static> {
        let name = self.name;
        let mut header = format!(
            "{:DOT_COLUMN$}{:<name$}{:>CLIENTS_COLUMN$}{:>EXPERIENCE_COLUMN$}",
            "", "AP", "Cli", "Exp"
        );
        if let Some((_, width)) = self.channels {
            let _ = write!(header, " {:<width$}", "Chan");
        }
        if self.air_bar.is_some() {
            header.push_str(" Airtime");
        }
        Line::from(Span::styled(
            header,
            Style::default()
                .fg(theme::text_muted())
                .add_modifier(Modifier::BOLD),
        ))
    }

    /// One access point: its state, then its figures, or what it is doing
    /// where it has none.
    fn row(&self, ap: &Device, experience: Option<&Experience>) -> Line<'static> {
        let muted = Style::default().fg(theme::text_muted());
        let dash = |width: usize| Span::styled(format!("{:>width$}", "─"), muted);
        let name = clip(ap_name(ap), self.name);
        let padding = self.name.saturating_sub(Span::raw(name.as_str()).width());
        let name = format!(" {name}{}", " ".repeat(padding));
        let dot = status_span(ap.state);
        let state_style = dot.style;

        if ap.state != DeviceState::Online {
            // The word ends where the figures it stands in for do.
            let width = CLIENTS_COLUMN + EXPERIENCE_COLUMN;
            return Line::from(vec![
                Span::raw(" "),
                dot,
                Span::styled(name, muted),
                Span::styled(format!("{:>width$}", state_word(ap.state)), state_style),
            ]);
        }
        let mut spans = vec![
            Span::raw(" "),
            dot,
            Span::styled(name, Style::default().fg(theme::accent_secondary())),
            ap.client_count.map_or_else(
                || dash(CLIENTS_COLUMN),
                |count| {
                    Span::styled(
                        format!("{count:>CLIENTS_COLUMN$}"),
                        Style::default().fg(theme::text_primary()),
                    )
                },
            ),
            experience.map_or_else(|| dash(EXPERIENCE_COLUMN), experience_span),
        ];
        if let Some((form, width)) = self.channels {
            let written = channels(ap, form);
            spans.push(Span::styled(format!(" {written:<width$}"), muted));
        }
        if let Some(bar) = self.air_bar {
            spans.extend(air_spans(ap, bar));
        }
        Line::from(spans)
    }
}

fn ap_name(ap: &Device) -> &str {
    ap.name.as_deref().unwrap_or("AP")
}

fn experience_span(held: &Experience) -> Span<'static> {
    let mean = held.mean();
    let color = match mean {
        experience::GOOD.. => theme::success(),
        experience::POOR.. => theme::warning(),
        _ => theme::error(),
    };
    let width = EXPERIENCE_COLUMN - 1;
    Span::styled(format!("{mean:>width$}%"), Style::default().fg(color))
}

impl DashboardScreen {
    /// WiFi / APs panel: a row per access point, busiest first and those
    /// not in service last.
    pub(super) fn render_wifi_aps(&self, frame: &mut ratatui::Frame, area: ratatui::layout::Rect) {
        let block = self.panel_block(Panel::Wifi, "WiFi / APs");
        let inner = block.inner(area);

        let mut aps: Vec<_> = self
            .devices
            .iter()
            .filter(|d| d.device_type == DeviceType::AccessPoint)
            .collect();
        if aps.is_empty() {
            let line = muted_line(self.empty_text("No access points"));
            frame.render_widget(Paragraph::new(line).block(block), area);
            return;
        }
        aps.sort_by_key(|ap| {
            let serving = ap.state == DeviceState::Online;
            std::cmp::Reverse((serving, ap.client_count))
        });

        let rows = usize::from(inner.height).saturating_sub(1);
        let shown = &aps[..aps.len().min(rows)];
        let columns = Columns::plan(shown, usize::from(inner.width));
        let mut lines = vec![columns.header()];
        for ap in shown {
            lines.push(columns.row(ap, self.experience.get(&ap.mac)));
            self.hits.borrow_mut().push(
                click::paragraph_row(inner, lines.len() - 1),
                Click::Action(Action::ShowDevice(ap.id.clone())),
            );
        }

        let hidden = &aps[shown.len()..];
        let down = hidden.iter().filter(|ap| ap.state != DeviceState::Online);
        let note = match down.count() {
            0 => String::new(),
            down => format!(", {down} not online"),
        };
        let block = counting_rest(block, hidden.len(), &note);
        frame.render_widget(Paragraph::new(lines).block(block), area);
    }
}
