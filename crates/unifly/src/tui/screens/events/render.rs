use jiff::civil::Date;
use jiff::{Timestamp, tz::TimeZone};
use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph};

use unifly_api::Event;
use unifly_api::model::{EventCategory, EventSeverity};

use super::punchcard::{PUNCHCARD_HEIGHT, render_punchcard};
use super::{EventsScreen, View};
use crate::tui::table::{day_label, group_row, marker, place_detail};
use crate::tui::theme;
use crate::tui::widgets::click::{self, Click};
pub(in crate::tui::screens) use crate::tui::widgets::wrap::truncate as clip;

/// List rows the heatmap must leave for it to show unasked.
const ROOMY_LIST_ROWS: u16 = 12;
/// List rows the heatmap must leave for it to show at all.
const MIN_LIST_ROWS: u16 = 4;
/// Columns of the time cell ("16:03:33"), with a gap.
const TIME_COLUMNS: usize = 10;
/// Columns of the category cell, sized to "Firewall" and a gap.
const CATEGORY_COLUMNS: usize = 10;
/// Columns before the time: the cursor, the severity mark, and a gap.
const LEAD_COLUMNS: usize = 3;

/// A category as the filter strip and the rows name it.
pub(super) fn category_label(category: EventCategory) -> &'static str {
    match category {
        EventCategory::Device => "Device",
        EventCategory::Client => "Client",
        EventCategory::Network => "Network",
        EventCategory::System => "System",
        EventCategory::Admin => "Admin",
        EventCategory::Firewall => "Firewall",
        EventCategory::Vpn => "VPN",
        _ => "Other",
    }
}

pub(super) fn severity_label(severity: EventSeverity) -> &'static str {
    match severity {
        EventSeverity::Info => "Info",
        EventSeverity::Warning => "Warning",
        EventSeverity::Error => "Error",
        EventSeverity::Critical => "Critical",
        _ => "Unknown",
    }
}

pub(super) fn severity_color(severity: EventSeverity) -> Color {
    match severity {
        EventSeverity::Error | EventSeverity::Critical => theme::error(),
        EventSeverity::Warning => theme::warning(),
        EventSeverity::Info => theme::accent_secondary(),
        _ => theme::text_secondary(),
    }
}

/// The mark that makes a row stand out by shape as well as color. An
/// event that only informs has none.
pub(super) fn severity_mark(severity: EventSeverity) -> &'static str {
    match severity {
        EventSeverity::Error | EventSeverity::Critical => "\u{25A0}",
        EventSeverity::Warning => "\u{25B2}",
        _ => " ",
    }
}

/// How a message of `severity` is written: in color only where the event
/// asks for attention.
pub(super) fn message_style(severity: EventSeverity) -> Style {
    let color = match severity {
        EventSeverity::Warning | EventSeverity::Error | EventSeverity::Critical => {
            severity_color(severity)
        }
        _ => theme::text_primary(),
    };
    Style::default().fg(color)
}

/// The days the rows of a list fall on, when they fall on more than today.
struct Days<'a> {
    of: &'a dyn Fn(usize) -> Option<Date>,
    /// Whether each day gets a line above its events.
    named: bool,
}

impl Days<'_> {
    /// Whether `row` is the first of its day in a list that starts at
    /// `first`.
    fn starts_at(&self, row: usize, first: usize) -> bool {
        self.named && (row == first || (self.of)(row) != (self.of)(row - 1))
    }

    /// The earliest row a list `lines` lines high can start at and still
    /// show the row `last`, day lines included.
    fn earliest_first(&self, last: usize, lines: usize) -> usize {
        let mut first = last;
        // The last row, and the line naming its day.
        let mut used = 1 + usize::from(self.named);
        while let Some(above) = first.checked_sub(1) {
            used += 1 + usize::from(self.starts_at(first, 0));
            if used > lines {
                break;
            }
            first = above;
        }
        first
    }

    /// Whether a list from `first` to the last row `last` leaves one of its
    /// `lines` over: too few for the event above and the line naming its
    /// day.
    fn leaves_a_line(&self, first: usize, last: usize, lines: usize) -> bool {
        self.named && first > 0 && last - first < lines && {
            let named = (first..=last).filter(|row| self.starts_at(*row, first));
            last - first + 1 + named.count() + 1 == lines
        }
    }
}

impl EventsScreen {
    pub(super) fn render_screen(&self, frame: &mut Frame, area: Rect) {
        self.hits.borrow_mut().clear();
        let block = Block::default()
            .title_style(theme::title_style())
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(if self.focused {
                theme::border_focused()
            } else {
                theme::border_default()
            });
        let inner = block.inner(area);
        // Room on a border between its corners, for what rides it.
        let border = usize::from(inner.width);

        if self.view == View::Alarms {
            let title = Line::from(self.alarm_title());
            let status = self.alarm_status_line(border.saturating_sub(title.width() + 2));
            frame.render_widget(block.title(title).title(status), area);
            self.render_alarm_list(frame, inner);
            return;
        }

        let view = self.view();
        self.place_chips(inner.width);
        let title = self.feed_title(view.len());
        let history = self.history_line(border.saturating_sub(title.width() + 2));
        let block = block
            .title(title)
            .title(history)
            .title_bottom(self.position_line(&view));
        frame.render_widget(block, area);

        let [toolbar, body] =
            Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(inner);
        self.render_toolbar(frame, toolbar);

        let detail = self.detail_open && self.selected().is_some();
        let list_rows = self.list_rows(&view, usize::from(body.height));
        let place = |area: Rect| {
            place_detail(area, list_rows, |width, _| {
                let lines = self.detail_lines(width).map_or(0, |lines| lines.len() + 2);
                u16::try_from(lines).unwrap_or(u16::MAX)
            })
        };
        // The heatmap takes rows from the list, and from a detail that is
        // under the list rather than beside it.
        let under = place(body).detail;
        let taken = if detail && under.x == body.x {
            under.height
        } else {
            0
        };
        let heatmap_height = self.heatmap_height(body.height, taken, inner.width);
        self.heatmap_shown.set(heatmap_height > 0);
        let [heatmap, body] =
            Layout::vertical([Constraint::Length(heatmap_height), Constraint::Min(0)]).areas(body);
        if heatmap_height > 0 {
            render_punchcard(self.feed.events(), frame, heatmap);
        }

        if !detail {
            self.render_event_list(frame, body, &view);
            return;
        }
        let place = place(body);
        self.render_event_list(frame, place.list, &view);
        if let Some((event, lines)) = self.selected().zip(self.detail_lines(place.detail.width)) {
            Self::render_detail(frame, place.detail, event, lines);
        }
    }

    /// Rows the heatmap takes: all of them when it is wanted and the list
    /// keeps enough room beside it, else none.
    fn heatmap_height(&self, free: u16, detail_height: u16, width: u16) -> u16 {
        let left = free.saturating_sub(detail_height);
        let list_rows = left.saturating_sub(PUNCHCARD_HEIGHT);
        let fits = left > PUNCHCARD_HEIGHT && list_rows >= MIN_LIST_ROWS && width >= 48;
        self.heatmap_fits.set(fits);
        let wanted = self
            .heatmap
            .unwrap_or(list_rows >= ROOMY_LIST_ROWS && detail_height == 0);
        if fits && wanted { PUNCHCARD_HEIGHT } else { 0 }
    }

    /// Whether every event in the feed happened today, so the time of day
    /// alone places it.
    fn all_today(&self, timezone: &TimeZone) -> bool {
        let local_date = |timestamp| timezone.to_datetime(timestamp).date();
        let today = local_date(Timestamp::now());
        let events = self.feed.events();
        events
            .front()
            .zip(events.back())
            .is_none_or(|(first, last)| {
                local_date(first.timestamp) == today && local_date(last.timestamp) == today
            })
    }

    fn render_event_list(&self, frame: &mut Frame, area: Rect, view: &[usize]) {
        if area.is_empty() {
            return;
        }
        if view.is_empty() {
            self.render_empty(frame, area);
            return;
        }
        let timezone = TimeZone::system();
        let today = timezone.to_datetime(Timestamp::now()).date();
        let day_of = |row: usize| self.day_of(view, row, &timezone);
        // A header row above shares the area.
        let rows = usize::from(area.height.saturating_sub(1)).max(1);
        let days = Days {
            of: &day_of,
            // A sliver of a list spends its rows on events.
            named: rows > 2 && !self.all_today(&timezone),
        };
        let mut first = self.first_row(view, &days, rows);
        // The event fills it alone. The day line under it says it is older.
        let bare_top = days.leaves_a_line(first, view.len() - 1, rows);
        first -= usize::from(bare_top);
        let cursor_row = self.paused.then(|| self.cursor_row(view));
        let width = usize::from(area.width);
        let message_columns = width.saturating_sub(LEAD_COLUMNS + TIME_COLUMNS + CATEGORY_COLUMNS);

        let mut lines = vec![Line::from(vec![
            Span::styled(
                format!("{:LEAD_COLUMNS$}{:<TIME_COLUMNS$}", "", "Time"),
                theme::table_header(),
            ),
            Span::styled(
                format!("{:<CATEGORY_COLUMNS$}", "Category"),
                theme::table_header(),
            ),
            Span::styled(
                format!("{:<message_columns$}", "Message"),
                theme::table_header(),
            ),
        ])];

        let mut hits = self.hits.borrow_mut();
        let mut shown = 0;
        for (row, index) in view.iter().enumerate().skip(first) {
            let Some(event) = self.feed.get(*index) else {
                continue;
            };
            let named = days.starts_at(row, first) && !(bare_top && row == first);
            if let Some(day) = day_of(row).filter(|_| named && lines.len() <= rows) {
                lines.push(group_row(&day_label(day, today), area.width));
            }
            if lines.len() > rows {
                break;
            }
            let selected = cursor_row == Some(row);
            lines.push(event_row(event, &timezone, selected, message_columns));
            hits.push(click::paragraph_row(area, lines.len() - 1), Click::Row(row));
            shown += 1;
        }
        drop(hits);
        self.page.set(shown);
        frame.render_widget(Paragraph::new(lines), area);
    }

    /// The local day row `row` of `view` happened on.
    fn day_of(&self, view: &[usize], row: usize, timezone: &TimeZone) -> Option<Date> {
        let event = self.feed.get(*view.get(row)?)?;
        Some(timezone.to_datetime(event.timestamp).date())
    }

    /// Rows the whole list wants, its header and day lines included,
    /// counted no further than the `room` there is.
    fn list_rows(&self, view: &[usize], room: usize) -> u16 {
        let timezone = TimeZone::system();
        let days = if self.all_today(&timezone) {
            0
        } else {
            let day = |row| self.day_of(view, row, &timezone);
            (0..view.len().min(room))
                .filter(|row| *row == 0 || day(*row) != day(*row - 1))
                .count()
        };
        u16::try_from(1 + view.len() + days).unwrap_or(u16::MAX)
    }

    /// The first row of `view` to draw. A live feed ends on its newest
    /// event; a paused one keeps its place and only scrolls to keep the
    /// cursor on screen, never past either end.
    fn first_row(&self, view: &[usize], days: &Days<'_>, rows: usize) -> usize {
        let last_first = days.earliest_first(view.len().saturating_sub(1), rows);
        let first = if self.paused {
            // The row the anchored event is on now, wherever arrivals and
            // evictions have moved it.
            let cursor = self.cursor_row(view);
            view.partition_point(|index| *index < self.anchor.get())
                .clamp(days.earliest_first(cursor, rows), cursor)
                .min(last_first)
        } else {
            last_first
        };
        self.top.set(first);
        self.anchor.set(view.get(first).copied().unwrap_or(0));
        first
    }

    /// One centered line saying why the list is empty.
    fn render_empty(&self, frame: &mut Frame, area: Rect) {
        let message = if !self.feed.is_empty() {
            "No events match the filter"
        } else if let Some(waiting) = self.link.waiting() {
            waiting
        } else if self.access.is_none() {
            "Connecting\u{2026}"
        } else if !self.access.is_some_and(|access| access.session) {
            "Events need a direct controller session; cloud profiles cannot read them"
        } else {
            "No events yet. New ones appear here as they happen."
        };
        let row = Rect {
            y: area.y + area.height / 2,
            height: area.height.min(1),
            ..area
        };
        frame.render_widget(
            Paragraph::new(Span::styled(
                message,
                Style::default().fg(theme::text_muted()),
            ))
            .alignment(Alignment::Center),
            row,
        );
    }
}

fn event_row(
    event: &Event,
    timezone: &TimeZone,
    selected: bool,
    message_columns: usize,
) -> Line<'static> {
    let time = timezone
        .to_datetime(event.timestamp)
        .strftime("%H:%M:%S")
        .to_string();
    let message = clip(&event.message, message_columns);
    let line = Line::from(vec![
        marker(selected),
        Span::styled(
            severity_mark(event.severity),
            Style::default().fg(severity_color(event.severity)),
        ),
        Span::styled(
            format!(" {time:<TIME_COLUMNS$}"),
            Style::default().fg(theme::text_secondary()),
        ),
        Span::styled(
            format!("{:<CATEGORY_COLUMNS$}", category_label(event.category)),
            Style::default().fg(theme::text_secondary()),
        ),
        Span::styled(
            format!("{message:<message_columns$}"),
            message_style(event.severity),
        ),
    ]);
    if selected {
        line.style(theme::table_selected())
    } else {
        line
    }
}
