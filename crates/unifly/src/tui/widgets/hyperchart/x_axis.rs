//! The X axis of a hero chart: which ticks it names and where they fit.

use std::ops::Range;

use jiff::{Timestamp, tz::TimeZone};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;

use super::geometry::{fraction, render_text, x_to_col};
use super::model::XAxis;
use super::scene::PlotBounds;
use crate::tui::theme;

const X_AXIS_TICK_COUNT: usize = 4;

pub(super) fn render_x_axis(
    x_axis: XAxis,
    axis_area: Rect,
    plot_area: Rect,
    bounds: PlotBounds,
    buf: &mut Buffer,
) {
    let axis_style = Style::default().fg(theme::border_unfocused());
    let labels = x_labels(x_axis, bounds);
    let last = labels.len().saturating_sub(1);
    let placed: Vec<(Range<u16>, &str)> = labels
        .iter()
        .enumerate()
        .map(|(index, (x, label))| {
            let column = x_to_col(plot_area, bounds, *x);
            let width = u16::try_from(label.chars().count()).unwrap_or(u16::MAX);
            let start = if index == last {
                column.saturating_sub(width.saturating_sub(1))
            } else {
                column.saturating_sub(width / 2)
            }
            .max(plot_area.x);
            let end = start.saturating_add(width).min(plot_area.right());
            (start..end, label.as_str())
        })
        .collect();
    // The ends say what the axis covers, so they go first and the ticks
    // between them give way.
    let mut taken: Vec<Range<u16>> = Vec::new();
    let ends_first = [0, last].into_iter().chain(1..last);
    for (columns, label) in ends_first.filter_map(|index| placed.get(index)) {
        let clear = taken
            .iter()
            .all(|held| columns.end < held.start || held.end < columns.start);
        if columns.is_empty() || !clear {
            continue;
        }
        render_text(
            buf,
            Rect {
                x: columns.start,
                y: axis_area.y,
                width: columns.end - columns.start,
                height: 1,
            },
            label,
            axis_style,
        );
        taken.push(columns.clone());
    }
}

fn x_labels(x_axis: XAxis, bounds: PlotBounds) -> Vec<(f64, String)> {
    let divisions = X_AXIS_TICK_COUNT.saturating_sub(1).max(1);
    (0..X_AXIS_TICK_COUNT)
        .map(|idx| {
            let t = fraction(idx, divisions);
            let x = bounds.x_min + (bounds.x_max - bounds.x_min) * t;
            (
                x,
                format_x_label(x_axis, x, bounds, idx + 1 == X_AXIS_TICK_COUNT),
            )
        })
        .collect()
}

/// The longest window whose axis reads as clock times. Past it one time of
/// day comes round more than once, so the ticks name dates.
const CLOCK_AXIS_SECONDS: f64 = 36.0 * 3_600.0;

/// A tick on an axis spanning `span` seconds, in the reader's own time.
fn clock_label(time: Timestamp, span: f64, timezone: &TimeZone) -> String {
    let format = if span > CLOCK_AXIS_SECONDS {
        "%b %-d"
    } else {
        "%H:%M"
    };
    timezone.to_datetime(time).strftime(format).to_string()
}

fn format_x_label(x_axis: XAxis, x: f64, bounds: PlotBounds, is_last: bool) -> String {
    match x_axis {
        XAxis::Hidden => String::new(),
        XAxis::Relative { sample_interval } => {
            if is_last {
                return "now".into();
            }
            let seconds = ((bounds.x_max - x) * sample_interval.as_secs_f64()).round();
            format_relative_offset(seconds)
        }
        XAxis::Epoch => {
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                clippy::as_conversions
            )]
            let epoch = x.round() as i64;
            Timestamp::from_second(epoch).map_or_else(
                |_| format!("{x:.0}"),
                |time| clock_label(time, bounds.x_max - bounds.x_min, &TimeZone::system()),
            )
        }
    }
}

fn format_relative_offset(seconds: f64) -> String {
    let seconds = seconds.max(0.0).round();
    if seconds < 60.0 {
        format!("-{seconds:.0}s")
    } else if seconds < 3_600.0 {
        format!("-{:.0}m", seconds / 60.0)
    } else {
        format!("-{:.0}h", seconds / 3_600.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two weeks, long enough for the axis to name dates.
    const TWO_WEEKS: PlotBounds = PlotBounds {
        x_min: 1_764_590_400.0,
        x_max: 1_765_800_000.0,
        y_min: 0.0,
        y_max: 1.0,
    };

    fn axis_text(width: u16) -> String {
        let plot = Rect::new(0, 0, width, 4);
        let axis = Rect::new(0, 4, width, 1);
        let mut buf = Buffer::empty(Rect::new(0, 0, width, 5));
        render_x_axis(XAxis::Epoch, axis, plot, TWO_WEEKS, &mut buf);
        let text: String = (0..width).map(|x| buf[(x, 4)].symbol()).collect();
        text.trim().to_owned()
    }

    #[test]
    fn a_narrow_axis_drops_middle_dates_whole_and_keeps_both_ends() {
        let labels: Vec<String> = x_labels(XAxis::Epoch, TWO_WEEKS)
            .into_iter()
            .map(|(_, label)| label)
            .collect();
        for width in 14..80 {
            let axis = axis_text(width);
            assert!(axis.starts_with(&labels[0]), "{width}: {axis:?}");
            assert!(axis.ends_with(&labels[3]), "{width}: {axis:?}");
            let mut rest = axis.as_str();
            for label in &labels {
                if let Some(after) = rest.strip_prefix(label.as_str()) {
                    assert!(
                        after.is_empty() || after.starts_with(' '),
                        "{width}: {axis:?}"
                    );
                    rest = after.trim_start();
                }
            }
            assert_eq!(rest, "", "{width}: {axis:?}");
        }
        for label in &labels {
            assert!(axis_text(80).contains(label.as_str()), "{label}");
        }
    }
}
