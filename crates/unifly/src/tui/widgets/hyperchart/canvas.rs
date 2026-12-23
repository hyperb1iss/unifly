//! Canvas renderer for hero HyperChart panels.

use std::ops::Range;

use jiff::{Timestamp, tz::TimeZone};
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::widgets::canvas::{Canvas, Line as CanvasLine};
use ratatui::widgets::{Paragraph, Widget};

use super::annotations;
use super::axis;
use super::geometry::{fraction, render_text, x_to_col, y_to_row};
use super::model::{Baseline, SeriesDirection, XAxis};
use super::scene::{ChartScene, PlotBounds, transform_y};
use super::time_series::HyperChart;
use crate::tui::theme;

const X_AXIS_TICK_COUNT: usize = 4;
const MIN_HEIGHT_FOR_X_AXIS: u16 = 7;

pub(super) fn render(chart: &HyperChart<'_>, area: Rect, buf: &mut Buffer, gutter_width: u16) {
    let has_x_axis =
        !matches!(chart.x_axis_kind(), XAxis::Hidden) && area.height >= MIN_HEIGHT_FOR_X_AXIS;
    let rows = if has_x_axis {
        Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).split(area)
    } else {
        Layout::vertical([Constraint::Min(1)]).split(area)
    };
    let chart_area = rows[0];
    let x_axis_area = has_x_axis.then(|| rows[1]);
    let layout = Layout::horizontal([Constraint::Length(gutter_width), Constraint::Min(1)])
        .split(chart_area);
    let gutter_area = layout[0];
    let scene = chart.scene();
    let bounds = scene.bounds;
    let caps = chart.caps();

    render_y_gutter(chart, gutter_area, layout[1], &scene, buf);

    // A graphics-protocol image owns every cell it covers: text written into
    // one of them breaks the terminal's placement of the rest of that row.
    // Pixel charts therefore leave markers to the raster and move value
    // labels into a rail beside the image.
    let pixels = cfg!(feature = "tui-graphics") && caps.graphics_protocol.is_pixels();
    let (plot_area, overlay) = if pixels {
        annotations::split_value_rail(layout[1])
    } else {
        (layout[1], annotations::Overlay::Inline)
    };

    if !render_plot(&scene, plot_area, buf, caps, pixels) {
        render_canvas_fallback(&scene, plot_area, buf, caps);
    }
    annotations::render(chart, &scene, plot_area, overlay, buf);
    if let Some(axis_area) = x_axis_area {
        render_x_axis(chart.x_axis_kind(), axis_area, plot_area, bounds, buf);
    }
}

/// Draw the plot with the richest renderer the terminal supports, returning
/// false when the caller should fall back to the cell canvas.
#[cfg_attr(not(feature = "tui-graphics"), allow(unused_variables))]
fn render_plot(
    scene: &ChartScene<'_>,
    plot_area: Rect,
    buf: &mut Buffer,
    caps: crate::tui::render_caps::RenderCaps,
    pixels: bool,
) -> bool {
    #[cfg(feature = "tui-graphics")]
    if pixels && super::pixel::render_scene(scene, plot_area, buf) {
        return true;
    }

    super::subcell::render(scene, plot_area, buf, caps)
}

fn render_canvas_fallback(
    scene: &ChartScene<'_>,
    plot_area: Rect,
    buf: &mut Buffer,
    caps: crate::tui::render_caps::RenderCaps,
) {
    let bounds = scene.bounds;
    let plot_density = (usize::from(plot_area.width.max(1)) * 4).max(160);
    let paths: Vec<Vec<Vec<(f64, f64)>>> = scene
        .series
        .iter()
        .map(|series| {
            series
                .data
                .visible_segments()
                .into_iter()
                .map(|segment| axis::interpolate_fill(&segment, plot_density))
                .collect()
        })
        .collect();

    let canvas = Canvas::default()
        .background_color(theme::bg_base())
        .marker(caps.glyph_tier.marker())
        .x_bounds([bounds.x_min, bounds.x_max])
        .y_bounds([bounds.y_min, bounds.y_max])
        .paint(|ctx| {
            draw_grid(ctx, scene);

            for (series, series_paths) in scene.series.iter().zip(paths.iter()) {
                let Some(bands) = series.fill.bands(caps, usize::from(plot_area.height)) else {
                    continue;
                };
                for path in series_paths {
                    for &(x, y) in path {
                        let y = scene.transform_y(series, y);
                        draw_gradient_column(ctx, x, y, &bands);
                    }
                }
            }

            ctx.layer();

            for (series, series_paths) in scene.series.iter().zip(paths.iter()) {
                for path in series_paths {
                    for pair in path.windows(2) {
                        let [(x1, y1), (x2, y2)] = pair else {
                            continue;
                        };
                        ctx.draw(&CanvasLine {
                            x1: *x1,
                            y1: scene.transform_y(series, *y1),
                            x2: *x2,
                            y2: scene.transform_y(series, *y2),
                            color: series.line_color,
                        });
                    }
                }
            }
        });

    canvas.render(plot_area, buf);
}

fn draw_grid(ctx: &mut ratatui::widgets::canvas::Context<'_>, scene: &ChartScene<'_>) {
    let grid_color = theme::border_unfocused();
    let baseline_color = theme::border_unfocused();

    for y in scene.gridlines() {
        ctx.draw(&CanvasLine {
            x1: scene.bounds.x_min,
            y1: y,
            x2: scene.bounds.x_max,
            y2: y,
            color: grid_color,
        });
    }

    ctx.draw(&CanvasLine {
        x1: scene.bounds.x_min,
        y1: 0.0,
        x2: scene.bounds.x_max,
        y2: 0.0,
        color: baseline_color,
    });
}

fn render_y_gutter(
    chart: &HyperChart<'_>,
    gutter_area: Rect,
    plot_area: Rect,
    scene: &ChartScene<'_>,
    buf: &mut Buffer,
) {
    match scene.baseline {
        Baseline::Zero { y_max } => {
            let labels = chart.build_y_labels(y_max);
            let divisions = chart.tick_count_value().saturating_sub(1).max(1);
            for (idx, label) in labels.iter().enumerate() {
                let y = y_max * fraction(idx, divisions);
                let row = y_to_row(plot_area, scene.bounds, y);
                Paragraph::new(ratatui::text::Line::from(label.clone())).render(
                    Rect {
                        x: gutter_area.x,
                        y: row,
                        width: gutter_area.width,
                        height: 1,
                    },
                    buf,
                );
            }
        }
        Baseline::Mirror {
            upper_max,
            lower_max,
            upper_label,
            lower_label,
        } => {
            // Lane names hug the baseline and claim their rows first; tick
            // labels then fill the remaining rows from each lane's outer
            // edge inward, so a short lane drops its inner ticks instead of
            // printing two labels on one row.
            let baseline_row = y_to_row(plot_area, scene.bounds, 0.0);
            let label_style = Style::default().fg(theme::border_unfocused());
            let mut occupied = vec![baseline_row];
            if baseline_row > plot_area.y {
                let row = baseline_row - 1;
                render_text(buf, gutter_row(gutter_area, row), upper_label, label_style);
                occupied.push(row);
            }
            if baseline_row + 1 < plot_area.y + plot_area.height {
                let row = baseline_row + 1;
                render_text(buf, gutter_row(gutter_area, row), lower_label, label_style);
                occupied.push(row);
            }

            let divisions = chart.tick_count_value().saturating_sub(1).max(1);
            for (max_value, direction) in [
                (upper_max, SeriesDirection::Up),
                (lower_max, SeriesDirection::Down),
            ] {
                let labels = chart.build_y_labels(max_value);
                for (idx, label) in labels.iter().enumerate().skip(1).rev() {
                    let value = max_value * fraction(idx, divisions);
                    let y = transform_y(scene.baseline, direction, value);
                    let row = y_to_row(plot_area, scene.bounds, y);
                    if occupied.contains(&row) {
                        continue;
                    }
                    occupied.push(row);
                    Paragraph::new(ratatui::text::Line::from(label.clone()))
                        .render(gutter_row(gutter_area, row), buf);
                }
            }
        }
    }
}

fn gutter_row(gutter_area: Rect, row: u16) -> Rect {
    Rect {
        x: gutter_area.x,
        y: row,
        width: gutter_area.width,
        height: 1,
    }
}

fn render_x_axis(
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

fn draw_gradient_column(
    ctx: &mut ratatui::widgets::canvas::Context<'_>,
    x: f64,
    y: f64,
    bands: &[ratatui::style::Color],
) {
    if y.abs() < f64::EPSILON || bands.is_empty() {
        return;
    }

    let divisions = bands.len();
    for (idx, color) in bands.iter().enumerate() {
        let start = fraction(idx, divisions);
        let end = fraction(idx + 1, divisions);
        ctx.draw(&CanvasLine {
            x1: x,
            y1: y * start,
            x2: x,
            y2: y * end,
            color: *color,
        });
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
