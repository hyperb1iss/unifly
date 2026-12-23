use jiff::ZonedDateTime;
use jiff::civil::Date;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use unifly_api::Event;
use unifly_api::model::EventSeverity;

use crate::tui::screens::events::render::clip;
use crate::tui::theme;

use super::super::DashboardScreen;
use super::super::focus::Panel;
use super::muted_line;

/// The day an event happened on, where the user is.
fn day(event: &Event) -> Date {
    jiff::tz::TimeZone::system()
        .to_datetime(event.timestamp)
        .date()
}

/// What `day` is called on `today`.
fn day_name(day: Date, today: Date) -> String {
    if today.yesterday().is_ok_and(|yesterday| yesterday == day) {
        "Yesterday".to_owned()
    } else {
        day.strftime("%A, %B %-d").to_string()
    }
}

/// One event as a row: time, a dot in its severity, and its message cut
/// to `width` columns.
fn event_spans(event: &Event, width: usize) -> Vec<Span<'static>> {
    let time = jiff::tz::TimeZone::system()
        .to_datetime(event.timestamp)
        .strftime("%H:%M")
        .to_string();
    // Most events are routine, so only the others get a color.
    let (dot, text) = match event.severity {
        EventSeverity::Error | EventSeverity::Critical => (theme::error(), theme::error()),
        EventSeverity::Warning => (theme::warning(), theme::warning()),
        _ => (theme::text_muted(), theme::text_secondary()),
    };
    vec![
        Span::styled(time, Style::default().fg(theme::text_muted())),
        Span::styled(" ● ", Style::default().fg(dot)),
        Span::styled(clip(&event.message, width), Style::default().fg(text)),
    ]
}

impl DashboardScreen {
    /// What the events panel says with nothing to list.
    fn no_events(&self) -> &'static str {
        if self.access.is_some_and(|access| !access.session) {
            "Events need a controller session"
        } else {
            self.empty_text("No events yet")
        }
    }

    /// Recent Events: one event per row, newest first.
    pub(super) fn render_recent_events(
        &self,
        frame: &mut ratatui::Frame,
        area: ratatui::layout::Rect,
    ) {
        let block = self.panel_block(Panel::Events, "Recent Events");
        let inner = block.inner(area);
        frame.render_widget(block, area);

        let width = usize::from(inner.width.saturating_sub(10));
        let rows = usize::from(inner.height);
        let today = ZonedDateTime::now().date();
        let mut listed = today;
        let mut lines: Vec<Line> = Vec::new();
        for event in self.events.events().iter().rev() {
            // A row holds only a time, so where the list crosses into an
            // earlier day it says which. A day needs an event under it.
            let on = day(event);
            let heading = on != listed;
            if lines.len() + usize::from(heading) >= rows {
                break;
            }
            if heading {
                lines.push(muted_line(&day_name(on, today)));
                listed = on;
            }
            let mut spans = vec![Span::raw(" ")];
            spans.extend(event_spans(event, width));
            lines.push(Line::from(spans));
        }
        if lines.is_empty() {
            lines.push(muted_line(self.no_events()));
        }

        frame.render_widget(Paragraph::new(lines), inner);
    }

    /// The events panel on a short terminal: the newest event on one
    /// line, with no frame around it.
    pub(super) fn render_latest_event(
        &self,
        frame: &mut ratatui::Frame,
        area: ratatui::layout::Rect,
    ) {
        let label = self.panel_title(Panel::Events, "Latest");
        let width = usize::from(area.width).saturating_sub(label.width() + 9);
        let mut spans = vec![label];
        match self.events.events().back() {
            Some(event) => {
                let today = ZonedDateTime::now().date();
                let on = day(event);
                if on == today {
                    spans.extend(event_spans(event, width));
                } else {
                    let on = format!("{} ", on.strftime("%b %-d"));
                    let width = width.saturating_sub(on.len());
                    spans.push(Span::styled(on, Style::default().fg(theme::text_muted())));
                    spans.extend(event_spans(event, width));
                }
            }
            None => spans.push(Span::styled(
                self.no_events(),
                Style::default().fg(theme::text_muted()),
            )),
        }
        frame.render_widget(Paragraph::new(Line::from(spans)), area);
    }
}
