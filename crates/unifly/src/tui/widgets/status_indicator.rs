//! Status marks: a glyph and a color for a device's state and for what
//! happened to a client's connection.

use ratatui::style::{Color, Style};
use ratatui::text::Span;
use unifly_api::DeviceState;

use crate::cli::event_name::ConnectionChange;
use crate::tui::theme;

/// Returns a styled `Span` with the appropriate status dot and color.
pub fn status_span(state: DeviceState) -> Span<'static> {
    let (symbol, color) = match state {
        DeviceState::Online => ("●", theme::success()),
        DeviceState::Offline | DeviceState::ConnectionInterrupted | DeviceState::Isolated => {
            ("○", theme::error())
        }
        DeviceState::PendingAdoption => ("◉", theme::accent_primary()),
        DeviceState::Updating
        | DeviceState::GettingReady
        | DeviceState::Adopting
        | DeviceState::Deleting => ("◐", theme::warning()),
        _ => ("?", theme::text_secondary()),
    };
    Span::styled(symbol.to_string(), Style::default().fg(color))
}

/// The glyph and color of a change to a client's connection.
pub(crate) fn change_mark(change: ConnectionChange) -> (&'static str, Color) {
    match change {
        ConnectionChange::Connected => ("\u{25CF}", theme::success()),
        ConnectionChange::Disconnected => ("\u{25CB}", theme::error()),
        ConnectionChange::Roamed => ("\u{2192}", theme::accent_secondary()),
        ConnectionChange::Removed => ("\u{2298}", theme::warning()),
    }
}
