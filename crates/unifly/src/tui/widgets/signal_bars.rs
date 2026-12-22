//! WiFi signal strength bars — ▂▄▆█ with color thresholds.

use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::tui::theme;

/// Returns a styled `Span` with signal bars based on dBm value.
///
/// | Bars    | dBm Range  | Color         |
/// |---------|-----------|---------------|
/// | `▂▄▆█` | >= -50    | Success Green |
/// | `▂▄▆ ` | -50 to -60| Neon Cyan     |
/// | `▂▄  ` | -60 to -70| Electric Yellow|
/// | `▂   ` | -70 to -80| Coral         |
/// | `·   ` | < -80     | Error Red     |
pub fn signal_span(dbm: Option<i32>) -> Span<'static> {
    let Some(dbm) = dbm else {
        return Span::styled("····", Style::default().fg(theme::border_unfocused()));
    };

    let (bars, color) = if dbm >= -50 {
        ("▂▄▆█", theme::success())
    } else if dbm >= -60 {
        ("▂▄▆ ", theme::accent_secondary())
    } else if dbm >= -70 {
        ("▂▄  ", theme::warning())
    } else if dbm >= -80 {
        ("▂   ", theme::accent_tertiary())
    } else {
        ("·   ", theme::error())
    };

    Span::styled(bars.to_string(), Style::default().fg(color))
}

/// The bars and the dBm behind them, in one width whatever the signal.
pub fn signal_reading(dbm: i32) -> Line<'static> {
    Line::from(vec![signal_span(Some(dbm)), Span::raw(format!("{dbm:>4}"))])
}

/// A signal in a word, at the thresholds the bars change on.
pub fn signal_word(dbm: i32) -> &'static str {
    match dbm {
        -50.. => "strong",
        -60..=-51 => "good",
        -70..=-61 => "fair",
        -80..=-71 => "weak",
        _ => "very weak",
    }
}
