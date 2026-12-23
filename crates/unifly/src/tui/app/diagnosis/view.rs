//! A client diagnosis as the terminal shows it: the verdict, what is known
//! about the connection now, what is not known, and the history behind it.

use jiff::Timestamp;
use jiff::tz::TimeZone;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

use crate::cli::diagnosis::{Conclusion, Current, Diagnosis, Gap, Link, Observation};
use crate::cli::event_name::{ConnectionChange, connection_change, event_name};
use crate::tui::table::{day_label, group_row};
use crate::tui::theme;
use crate::tui::widgets::bytes_fmt::fmt_uptime;
use crate::tui::widgets::detail_grid::DetailGrid;
use crate::tui::widgets::signal_bars::{signal_span, signal_word};
use crate::tui::widgets::status_indicator::change_mark;
use crate::tui::widgets::wrap::{wrap, wrap_clamped};

/// How far apart, in seconds, the two logs may stamp the same happening.
const SAME_MOMENT_SECS: i64 = 2;

/// Columns the bars and the reading of a signal take.
const SIGNAL_COLUMNS: usize = 12;

/// A diagnosis ready to be laid out, its two logs already merged with
/// [`merge_logs`], with the history newest first.
pub(super) struct View<'a> {
    report: &'a Diagnosis,
    /// The window the history covers, as in "the last 7 days".
    window: String,
    timezone: TimeZone,
    history: Vec<&'a Observation>,
}

impl<'a> View<'a> {
    pub(super) fn new(report: &'a Diagnosis, timezone: TimeZone) -> Self {
        let hours = report.observed_at.duration_since(report.since).as_hours();
        let window = if hours % 24 == 0 && hours > 24 {
            format!("last {} days", hours / 24)
        } else {
            format!("last {hours} hours")
        };
        Self {
            report,
            window,
            timezone,
            history: report.timeline.iter().rev().collect(),
        }
    }

    /// The times this client's connection changed in the way `change`
    /// says, newest first.
    fn own(&self, change: ConnectionChange) -> impl Iterator<Item = &'a Observation> {
        self.history.iter().copied().filter(move |item| {
            item.client_mac.as_ref() == Some(&self.report.mac)
                && connection_change(&item.event_type) == Some(change)
        })
    }

    fn count(&self, change: ConnectionChange) -> usize {
        self.own(change).count()
    }

    /// Whether the history lacks records the controller has or had, so
    /// that a count is a minimum and an absence proves nothing.
    fn partial(&self) -> bool {
        self.report.gaps.iter().any(|gap| match gap {
            Gap::Unread { .. } | Gap::UndatedRoams | Gap::CappedRoams => true,
            Gap::StaleLink { .. } | Gap::BrokenTrail { .. } => false,
        })
    }

    /// `count` as a fact: how much of it is known when records are
    /// missing.
    fn counted(&self, count: usize) -> String {
        match count {
            _ if !self.partial() => count.to_string(),
            0 => "none in what could be read".into(),
            _ => format!("at least {count}"),
        }
    }

    /// The answer, in a bold line, and where the client is now under it.
    pub(super) fn verdict(&self, width: u16) -> Vec<Line<'static>> {
        let (color, headline) = self.headline();
        let width = usize::from(width).saturating_sub(3).max(1);
        let bold = Style::default()
            .fg(theme::text_primary())
            .add_modifier(Modifier::BOLD);
        let dot = if self.report.current.is_some() {
            "\u{25CF}"
        } else {
            "\u{25CB}"
        };
        let mut lines: Vec<Line> = wrap(&headline, width)
            .into_iter()
            .enumerate()
            .map(|(index, text)| {
                let lead = if index == 0 { dot } else { " " };
                Line::from(vec![
                    Span::styled(format!(" {lead} "), Style::default().fg(color)),
                    Span::styled(text, bold),
                ])
            })
            .collect();
        lines.extend(wrap(&self.whereabouts(), width).into_iter().map(|text| {
            Line::from(Span::styled(
                format!("   {text}"),
                Style::default().fg(theme::text_secondary()),
            ))
        }));
        lines
    }

    fn headline(&self) -> (Color, String) {
        let connected = self.report.current.is_some();
        let quiet = if connected {
            theme::success()
        } else {
            theme::text_muted()
        };
        let window = &self.window;
        let disconnects = self.count(ConnectionChange::Disconnected);
        let removals = self.count(ConnectionChange::Removed);
        let times = |count: usize| {
            let at_least = if self.partial() { "at least " } else { "" };
            match count {
                1 => format!("{at_least}once"),
                2 => format!("{at_least}twice"),
                more => format!("{at_least}{more} times"),
            }
        };

        if disconnects > 0 {
            let cause = match self.report.conclusion {
                Conclusion::Unexplained => "cause unknown",
                Conclusion::AfterUplinkFailure => {
                    "with an uplink failure on the same device within 30 seconds"
                }
            };
            let times = times(disconnects);
            return (
                theme::warning(),
                format!("Disconnected {times} in the {window}, {cause}"),
            );
        }
        if removals > 0 {
            let times = times(removals);
            return (
                theme::warning(),
                format!("Removed by an administrator {times} in the {window}"),
            );
        }
        match (self.partial(), self.history.is_empty()) {
            (false, true) => (
                quiet,
                format!("Nothing recorded for this client in the {window}"),
            ),
            (false, false) => (quiet, format!("No disconnects in the {window}")),
            (true, true) => (
                theme::warning(),
                format!("No history to go on for the {window}"),
            ),
            (true, false) => (
                theme::warning(),
                format!("No disconnects in the part of the {window} that could be read"),
            ),
        }
    }

    /// Where the client is right now, in a sentence.
    fn whereabouts(&self) -> String {
        let Some(current) = &self.report.current else {
            return "Not connected right now".into();
        };
        let to = place(&current.link).map_or_else(String::new, |place| format!(" to {place}"));
        let radio = current.link.wireless.as_ref();
        let signal = radio
            .and_then(|radio| radio.signal_dbm)
            .map_or_else(String::new, |dbm| {
                format!(" with a {} signal", signal_word(dbm))
            });
        format!("Connected{to}{signal}")
    }

    /// The connection as it stands and the history in numbers, a labelled
    /// value each.
    pub(super) fn facts(&self, width: u16) -> Vec<Line<'static>> {
        let mut grid = DetailGrid::default();
        let plain = Style::default().fg(theme::text_primary());
        let address = Style::default().fg(theme::accent_tertiary());
        if let Some(current) = &self.report.current {
            self.link_facts(&mut grid, current);
            if let Some(first) = current.addresses.first() {
                grid.field("Address", first.to_string(), address);
            }
        } else if let Some(last) = self.history.first() {
            let when = self.moment(last.timestamp);
            let name = event_name(&last.event_type);
            grid.field("Last record", format!("{name}, {when}"), plain);
        }
        grid.field("MAC", self.report.mac.to_string(), address);
        let roams = self.counted(self.count(ConnectionChange::Roamed));
        grid.field("Roams", roams, plain);
        let disconnects = self.counted(self.count(ConnectionChange::Disconnected));
        match self.own(ConnectionChange::Disconnected).next() {
            Some(last) => {
                let text = format!("{disconnects}, last {}", self.moment(last.timestamp));
                grid.field("Disconnects", text, Style::default().fg(theme::warning()))
            }
            None => grid.field("Disconnects", disconnects, plain),
        };
        grid.lines(width)
    }

    fn link_facts(&self, grid: &mut DetailGrid, current: &Current) {
        let plain = Style::default().fg(theme::text_primary());
        if let Some(at) = current.connected_at {
            let secs = self.report.observed_at.duration_since(at).as_secs().max(0);
            let lasted = fmt_uptime(u64::try_from(secs).unwrap_or_default());
            let since = self.moment(at);
            grid.field("Connected", format!("{lasted}, since {since}"), plain);
        }
        // Readings kept from an older poll are still the last ones there
        // are; the gap that goes with them says how old they are.
        let radio = current
            .link
            .wireless
            .as_ref()
            .or_else(|| current.last_observed_link.as_ref()?.wireless.as_ref());
        let label = if radio.is_some() {
            "Access point"
        } else {
            "Uplink"
        };
        if let Some(place) = place(&current.link) {
            let route = current
                .link
                .via
                .as_ref()
                .map_or_else(|| place.clone(), |via| format!("{place} via {via}"));
            grid.field(label, route, Style::default().fg(theme::accent_secondary()));
        }
        let Some(radio) = radio else {
            return;
        };
        if let Some(ssid) = &radio.ssid {
            grid.field("Network", ssid.clone(), plain);
        }
        let band = radio.frequency_ghz.map(|ghz| format!("{ghz} GHz"));
        let channel = radio.channel.map(|channel| format!("channel {channel}"));
        let band: Vec<String> = band.into_iter().chain(channel).collect();
        if !band.is_empty() {
            grid.field("Band", band.join(", "), plain);
        }
        if let Some(dbm) = radio.signal_dbm {
            let bars = signal_span(Some(dbm));
            let text = format!("{} {dbm} dBm", bars.content);
            grid.field("Signal", text, bars.style);
        }
        if let Some(score) = radio.satisfaction {
            let color = match score {
                80.. => theme::success(),
                50..80 => theme::warning(),
                _ => theme::error(),
            };
            grid.field(
                "Experience",
                format!("{score}%"),
                Style::default().fg(color),
            );
        }
    }

    /// What the report cannot say, a bullet each. Empty when nothing is
    /// missing.
    pub(super) fn unknowns(&self, width: u16) -> Vec<Line<'static>> {
        let mut unknowns: Vec<String> = Vec::new();
        if self.report.conclusion == Conclusion::AfterUplinkFailure {
            unknowns.push("Whether the uplink failure caused the disconnect.".into());
        }
        let radio = |current: &Current| current.link.wireless.is_some();
        if self.report.current.as_ref().is_some_and(radio)
            && self
                .own(ConnectionChange::Disconnected)
                .any(|item| item.signal_dbm.is_none())
        {
            unknowns.push("The signal at every disconnect. The one above is from now.".into());
        }
        unknowns.extend(self.report.gaps.iter().map(|gap| self.gap_text(gap)));
        let width = usize::from(width).saturating_sub(3).max(1);
        unknowns
            .iter()
            .flat_map(|text| wrap(text, width).into_iter().enumerate())
            .map(|(index, text)| {
                let lead = if index == 0 { "\u{2500}" } else { " " };
                Line::from(vec![
                    Span::styled(
                        format!(" {lead} "),
                        Style::default().fg(theme::text_muted()),
                    ),
                    Span::styled(text, Style::default().fg(theme::text_secondary())),
                ])
            })
            .collect()
    }

    fn gap_text(&self, gap: &Gap) -> String {
        match gap {
            Gap::Unread { source, reason } => {
                let log = if *source == "roams" {
                    "This client's roam history"
                } else {
                    "The site's event log"
                };
                format!("{log} could not be read: {reason}.")
            }
            Gap::StaleLink { at, .. } => format!(
                "Its signal and port right now. The controller last reported them {}.",
                self.moment(*at)
            ),
            // The event log can run later than the roam history this gap
            // was found in, so naming that history's last stop could
            // contradict the timeline beside it.
            Gap::BrokenTrail { now, .. } => {
                format!("How it reached {now}. The latest roam on record leads elsewhere.")
            }
            Gap::UndatedRoams => "Some roams, whose records carry no time.".into(),
            Gap::CappedRoams => "Earlier roams. The controller returned the most it can.".into(),
        }
    }

    /// The history newest first, under a row for each day.
    pub(super) fn timeline(&self, width: u16) -> Vec<Line<'static>> {
        let rows: Vec<Entry> = self.history.iter().map(|item| self.entry(item)).collect();
        if rows.is_empty() {
            let text = if self.partial() {
                " Nothing in the part that could be read."
            } else {
                " Nothing recorded for this client."
            };
            return vec![Line::from(Span::styled(
                text,
                Style::default().fg(theme::text_muted()),
            ))];
        }
        let name_columns = rows
            .iter()
            .map(|row| width_of(&row.name))
            .max()
            .unwrap_or(0);
        let place_columns = rows
            .iter()
            .filter(|row| row.signal.is_some())
            .map(|row| width_of(&row.place))
            .max()
            .unwrap_or(0);
        // Margin, time, glyph, name, and the gaps between them.
        let lead = 1 + 8 + 2 + 2 + name_columns + 2;
        let room = usize::from(width).saturating_sub(lead);
        let place_columns = place_columns.min(room.saturating_sub(SIGNAL_COLUMNS + 2));

        let today = self.timezone.to_datetime(self.report.observed_at).date();
        let mut lines = Vec::new();
        let mut previous_day = None;
        for row in rows {
            let at = self.timezone.to_datetime(row.at);
            if previous_day != Some(at.date()) {
                if previous_day.is_some() {
                    lines.push(Line::default());
                }
                lines.push(group_row(&day_label(at.date(), today), width));
                previous_day = Some(at.date());
            }
            let columns = if row.signal.is_some() {
                place_columns
            } else {
                room
            };
            let place = wrap_clamped(&row.place, columns.max(1), 1).concat();
            let pad = place_columns.saturating_sub(width_of(&place)) + 2;
            let name = format!("{:<name_columns$}  ", row.name);
            let mut spans = vec![
                Span::styled(
                    format!(" {}  ", at.strftime("%H:%M:%S")),
                    Style::default().fg(theme::text_secondary()),
                ),
                Span::styled(format!("{} ", row.glyph), Style::default().fg(row.color)),
                Span::styled(name, Style::default().fg(row.color)),
                Span::styled(place, Style::default().fg(row.text)),
            ];
            if let Some(dbm) = row.signal {
                let bars = signal_span(Some(dbm));
                spans.push(Span::raw(" ".repeat(pad)));
                spans.push(Span::styled(format!("{} ", bars.content), bars.style));
                spans.push(Span::styled(
                    format!("{dbm:>3} dBm"),
                    Style::default().fg(theme::text_secondary()),
                ));
            }
            lines.push(Line::from(spans));
        }
        lines
    }

    fn entry(&self, item: &Observation) -> Entry {
        let name = event_name(&item.event_type);
        let own = item.client_mac.as_ref() == Some(&self.report.mac);
        let (glyph, color) = match connection_change(&item.event_type) {
            Some(change) => change_mark(change),
            // The only records of a device rather than a client are the
            // uplink failures that came before a disconnect.
            None if item.client_mac.is_none() => ("\u{25B2}", theme::error()),
            None => ("\u{00B7}", theme::text_secondary()),
        };
        let (color, text) = if own || item.client_mac.is_none() {
            (color, theme::text_primary())
        } else {
            (theme::text_muted(), theme::text_muted())
        };
        Entry {
            at: item.timestamp,
            glyph,
            color,
            text,
            place: if own {
                self.own_place(item, &name)
            } else {
                item.message.clone()
            },
            name,
            signal: item.signal_dbm,
        }
    }

    /// Where something happened to this client: the access points on the
    /// record, or what the event log's sentence says once the client's own
    /// name and the verb the row already shows are taken off its front.
    fn own_place(&self, item: &Observation, name: &str) -> String {
        let ends = [("from", &item.from_ap), ("to", &item.to_ap)];
        let mut parts: Vec<String> = ends
            .into_iter()
            .filter_map(|(word, ap)| Some(format!("{word} {}", ap.as_ref()?)))
            .collect();
        if parts.is_empty() {
            let current = self.report.current.as_ref();
            let client = current.and_then(|current| current.name.as_deref());
            let text = client
                .and_then(|client| item.message.strip_prefix(client))
                .map_or(item.message.as_str(), str::trim_start);
            let verb = name.to_lowercase();
            let text = text.strip_prefix(&verb).map_or(text, str::trim_start);
            return text.to_owned();
        }
        // The network only matters where it is not the one in use now.
        let in_use = self
            .report
            .current
            .as_ref()
            .and_then(|current| current.link.wireless.as_ref()?.ssid.as_ref());
        if let Some(ssid) = item.ssid.as_ref().filter(|ssid| Some(*ssid) != in_use) {
            parts.push(format!("on {ssid}"));
        }
        parts.join(" ")
    }

    /// A local time, with its date unless that is today.
    fn moment(&self, at: Timestamp) -> String {
        let today = self.timezone.to_datetime(self.report.observed_at).date();
        let at = self.timezone.to_datetime(at);
        let format = if at.date() == today {
            "%H:%M"
        } else {
            "%m-%d %H:%M"
        };
        at.strftime(format).to_string()
    }

    /// The section heading over the timeline, as in "Last 7 days".
    pub(super) fn window_heading(&self) -> String {
        let mut heading = self.window.clone();
        if let Some(first) = heading.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        heading
    }
}

/// One line of the timeline.
struct Entry {
    at: Timestamp,
    glyph: &'static str,
    color: Color,
    text: Color,
    name: String,
    place: String,
    signal: Option<i32>,
}

/// The device a client hangs off, and its port on a switch.
fn place(link: &Link) -> Option<String> {
    let device = link.uplink.as_ref()?;
    Some(match link.switch_port {
        Some(port) if link.wireless.is_none() => format!("{device} port {port}"),
        _ => device.clone(),
    })
}

/// Leave out each event that a roam record tells too: the controller can
/// keep one happening in both logs, and the roam record says more. One
/// record answers for one event, taken in time order, because a client can
/// drop twice within the seconds the two logs may differ by.
pub(super) fn merge_logs(report: &mut Diagnosis) {
    let mac = report.mac.clone();
    let mut roams: Vec<_> = report
        .timeline
        .iter()
        .filter(|item| item.source == "roams")
        .filter_map(|item| Some((connection_change(&item.event_type)?, item.timestamp)))
        .collect();
    report.timeline.retain(|item| {
        if item.source == "roams" || item.client_mac.as_ref() != Some(&mac) {
            return true;
        }
        let change = connection_change(&item.event_type);
        let same = roams.iter().position(|(other, at)| {
            let apart = at.duration_since(item.timestamp).as_secs().abs();
            Some(*other) == change && apart <= SAME_MOMENT_SECS
        });
        same.map(|at| roams.remove(at)).is_none()
    });
}

fn width_of(text: &str) -> usize {
    Span::raw(text).width()
}
