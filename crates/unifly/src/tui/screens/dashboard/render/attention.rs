//! The Needs attention panel: a row per problem, or one calm line.

use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::tui::screens::events::render::clip;
use crate::tui::table::marker;
use crate::tui::theme;
use crate::tui::widgets::click::{self, Click};
use crate::tui::widgets::status_indicator::status_span;
use crate::tui::widgets::wrap::{wrap, wrap_clamped};

use super::super::DashboardScreen;
use super::super::attention::{Concern, Coverage, Level, Mark};
use super::super::focus::Panel;
use super::super::helpers::age_text;
use super::super::subsystems::counted;
use super::{counting_rest, muted_line};

/// Columns before a row's text: the cursor and the dot, a gap after each.
const LEAD: usize = 4;

fn level_color(level: Level) -> Color {
    match level {
        Level::Critical => theme::error(),
        Level::Warning => theme::warning(),
        Level::Notice => theme::info(),
    }
}

fn dot(concern: &Concern) -> Span<'static> {
    match concern.mark {
        Mark::Device(state) => status_span(state),
        Mark::Level => Span::styled("●", Style::default().fg(level_color(concern.level))),
    }
}

/// Text on the left and an age against the right edge, `width` columns in
/// all, on the row's background.
fn row_line(mut spans: Vec<Span<'static>>, age: &str, width: usize, base: Style) -> Line<'static> {
    let used: usize = spans.iter().map(Span::width).sum();
    let gap = width.saturating_sub(used + age.len() + 1);
    spans.push(Span::raw(" ".repeat(gap)));
    spans.push(Span::styled(
        format!("{age} "),
        Style::default().fg(theme::text_muted()),
    ));
    Line::from(spans).style(base)
}

/// One problem laid out for a panel `width` columns wide: its text, broken
/// where it runs past the edge, with the detail after it where all of it
/// fits and on lines of its own where it does not.
struct Entry {
    text: Vec<String>,
    inline: Option<String>,
    below: Vec<String>,
    age: String,
    /// Columns the text has.
    room: usize,
}

impl Entry {
    fn new(concern: &Concern, width: usize, now: Timestamp) -> Self {
        let age = concern.since.map_or_else(String::new, |since| {
            age_text(now.as_second().saturating_sub(since.as_second()))
        });
        let room = width.saturating_sub(LEAD + age.len() + 2);
        let text = wrap(&concern.text, room);
        let mut entry = Self {
            text,
            inline: None,
            below: Vec::new(),
            age,
            room,
        };
        if let Some(detail) = &concern.detail {
            let used = Span::raw(concern.text.as_str()).width() + 2;
            if used + Span::raw(detail.as_str()).width() <= room {
                entry.inline = Some(detail.clone());
            } else {
                entry.below = wrap_clamped(detail, width.saturating_sub(LEAD + 1), 2);
            }
        }
        entry
    }

    /// Lines past the first that the whole of it takes.
    fn extra(&self) -> usize {
        self.text.len() - 1 + self.below.len()
    }

    /// Every line of it when `whole`, else one line with the text cut.
    fn lines(
        &self,
        concern: &Concern,
        width: usize,
        selected: bool,
        whole: bool,
    ) -> Vec<Line<'static>> {
        let muted = Style::default().fg(theme::text_muted());
        let base = if selected {
            theme::table_selected()
        } else {
            Style::default()
        };
        let text_style = match concern.level {
            Level::Critical => Style::default()
                .fg(theme::text_primary())
                .add_modifier(Modifier::BOLD),
            Level::Warning => Style::default().fg(theme::text_primary()),
            Level::Notice => Style::default().fg(theme::text_secondary()),
        };
        let first = if whole {
            self.text.first().cloned().unwrap_or_default()
        } else {
            clip(&concern.text, self.room)
        };
        let mut spans = vec![
            marker(selected),
            Span::raw(" "),
            dot(concern),
            Span::raw(" "),
            Span::styled(first, text_style),
        ];
        if let Some(detail) = &self.inline {
            spans.push(Span::styled(format!("  {detail}"), muted));
        }
        let mut lines = vec![row_line(spans, &self.age, width, base)];
        if whole {
            let rest = self.text.iter().skip(1).map(|line| (line, text_style));
            let below = self.below.iter().map(|line| (line, muted));
            for (line, style) in rest.chain(below) {
                let spans = vec![
                    Span::raw(" ".repeat(LEAD)),
                    Span::styled(line.clone(), style),
                ];
                lines.push(row_line(spans, "", width, base));
            }
        }
        lines
    }
}

impl DashboardScreen {
    fn entries(&self, width: usize) -> Vec<Entry> {
        let now = Timestamp::now();
        self.attention
            .concerns
            .iter()
            .map(|concern| Entry::new(concern, width, now))
            .collect()
    }

    /// Lines the panel could fill at `width` columns, nothing cut.
    pub(super) fn attention_lines(&self, width: usize) -> usize {
        let entries = self.entries(width);
        let lines: usize = entries.iter().map(|entry| 1 + entry.extra()).sum();
        lines.max(1) + self.caveat(width).len()
    }

    /// What was not looked at, for under the list.
    fn caveat(&self, width: usize) -> Vec<Line<'static>> {
        let Coverage::Except(why) = self.coverage() else {
            return Vec::new();
        };
        wrap(why, width.saturating_sub(LEAD + 1))
            .into_iter()
            .map(|line| {
                Line::from(Span::styled(
                    format!("{:LEAD$}{line}", ""),
                    Style::default().fg(theme::text_muted()),
                ))
            })
            .collect()
    }

    /// What the panel says with no problem to list. It claims no more than
    /// was looked at.
    fn calm_line(&self, width: usize) -> Line<'static> {
        let online = self.devices.len();
        let devices = counted(online, "device", "devices");
        let (color, wordings) = match self.coverage() {
            Coverage::Waiting(why) => return muted_line(why),
            _ if online == 0 => return muted_line("No devices on this site yet"),
            Coverage::Except(_) => (
                theme::text_muted(),
                [
                    format!("No device trouble, {devices} online"),
                    "No device trouble".to_owned(),
                ],
            ),
            Coverage::Full => (
                theme::success(),
                [
                    format!("All clear, {devices} online and no active alarms"),
                    "All clear".to_owned(),
                ],
            ),
        };
        let [full, short] = wordings;
        let text = if Span::raw(full.as_str()).width() + LEAD <= width {
            full
        } else {
            short
        };
        Line::from(vec![
            Span::styled("  ● ", Style::default().fg(color)),
            Span::styled(text, Style::default().fg(theme::text_primary())),
        ])
    }

    pub(super) fn render_attention(&self, frame: &mut Frame, area: Rect) {
        let mut title = vec![self.panel_title(Panel::Attention, "Needs attention")];
        if let Some(worst) = self.attention.concerns.first() {
            title.push(Span::styled(
                format!("({}) ", self.attention.concerns.len()),
                Style::default()
                    .fg(level_color(worst.level))
                    .add_modifier(Modifier::BOLD),
            ));
        }
        let block = self.panel_frame(Panel::Attention, Line::from(title));
        let inner = block.inner(area);
        let (rows, width) = (usize::from(inner.height), usize::from(inner.width));

        let caveat = self.caveat(width);
        if self.attention.concerns.is_empty() {
            let mut lines = vec![self.calm_line(width)];
            lines.extend(caveat);
            frame.render_widget(Paragraph::new(lines).block(block), area);
            return;
        }

        let entries = self.entries(width);
        let shown = rows.min(entries.len());
        // Without focus there is no cursor to follow, and the worst problem
        // has to be on screen.
        let focused = self.has_focus(Panel::Attention);
        let cursor = if focused { self.attention.cursor } else { 0 };
        let top = self
            .attention
            .top
            .get()
            .clamp((cursor + 1).saturating_sub(shown), cursor)
            .min(entries.len() - shown);
        self.attention.top.set(top);

        // Every row gets a line before any row gets a second one.
        let mut spare = rows - shown;
        let mut lines = Vec::new();
        let listed = self.attention.concerns.iter().zip(&entries).enumerate();
        for (index, (concern, entry)) in listed.skip(top).take(shown) {
            let selected = focused && index == cursor;
            let whole = entry.extra() <= spare;
            if whole {
                spare -= entry.extra();
            }
            for line in entry.lines(concern, width, selected, whole) {
                self.hits
                    .borrow_mut()
                    .push(click::paragraph_row(inner, lines.len()), Click::Row(index));
                lines.push(line);
            }
        }
        if lines.len() + caveat.len() <= rows {
            lines.extend(caveat);
        }
        let hidden = self.attention.concerns.len() - shown;
        frame.render_widget(
            Paragraph::new(lines).block(counting_rest(block, hidden, "")),
            area,
        );
    }
}
