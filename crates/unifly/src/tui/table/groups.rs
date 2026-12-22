//! Rows that name the group of rows under them.

use jiff::civil::Date;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::tui::theme;

/// A group's name, ruled out to `width` columns so the rows under it read
/// as one group.
pub fn group_row(label: &str, width: u16) -> Line<'static> {
    let lead = format!("\u{2500}\u{2500} {label} ");
    let rule = usize::from(width).saturating_sub(Span::raw(lead.as_str()).width());
    Line::from(vec![
        Span::styled(
            lead,
            Style::default()
                .fg(theme::text_secondary())
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            "\u{2500}".repeat(rule),
            Style::default().fg(theme::border_unfocused()),
        ),
    ])
}

/// A day as a group of events names it, seen from `today`.
pub fn day_label(day: Date, today: Date) -> String {
    if day == today {
        "Today".into()
    } else if today.yesterday().is_ok_and(|yesterday| day == yesterday) {
        "Yesterday".into()
    } else if day.year() == today.year() {
        day.strftime("%A %m-%d").to_string()
    } else {
        day.strftime("%A %Y-%m-%d").to_string()
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::{day_label, group_row};

    #[test]
    fn a_group_row_fills_its_width_and_never_wraps_a_long_name() {
        assert_eq!(group_row("Today", 14).to_string(), "── Today ─────");
        assert_eq!(group_row("Yesterday", 5).to_string(), "── Yesterday ");
    }

    #[test]
    fn days_are_named_from_today() {
        let today = date(2027, 1, 1);
        assert_eq!(day_label(today, today), "Today");
        assert_eq!(day_label(date(2026, 12, 31), today), "Yesterday");
        assert_eq!(day_label(date(2026, 12, 29), today), "Tuesday 2026-12-29");
        assert_eq!(
            day_label(date(2027, 1, 1), date(2027, 1, 9)),
            "Friday 01-01"
        );
    }
}
