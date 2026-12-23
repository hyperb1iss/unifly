//! tachyonfx scene transition effects for unifly.
//!
//! Wraps [`tachyonfx::EffectManager`] to provide a unifly-flavoured effect
//! stack keyed by [`EffectKind`]. Ported from chromacat's `src/renderer/effects.rs`
//! which is the in-house reference implementation of this pattern.
//!
//! The stack is applied as buffer post-processing inside the App's draw
//! closure: after screens, tabs, and the status bar render normally, any
//! active effects are applied to the frame buffer before overlay chrome
//! (notifications, dialogs, help/about) lands on top. This ordering means
//! effects animate the primary content without obscuring transient UI.

use std::time::{Duration, Instant};

use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;
use ratatui::style::Color;
use tachyonfx::{
    CellFilter, Duration as FxDuration, Effect, EffectManager, EffectTimer, Interpolation, fx,
    pattern::RadialPattern,
};

use crate::tui::theme;

/// One frame at the pace the loop keeps while an effect runs.
const FRAME: Duration = Duration::from_micros(16_667);

/// Most an effect moves in one frame. After a stall it carries on from
/// where it was instead of jumping to the end.
const LONGEST_STEP: Duration = Duration::from_millis(50);

/// Rows of the launch reveal that still glow behind its edge.
const GLOW: f32 = 16.0;

/// Kitty's Unicode image placeholder character.
const KITTY_PLACEHOLDER: char = '\u{10EEEE}';

/// Select every cell except kitty image placeholders.
///
/// A placeholder cell's foreground color encodes its image id, so an effect
/// that recolors it points the cell at an image the terminal never received
/// and the image blanks for as long as the effect runs. Leaf effects carry
/// this filter themselves because wrappers such as `ping_pong` do not pass a
/// filter down to the effect they wrap.
fn outside_images() -> CellFilter {
    CellFilter::eval_cell(|cell| !is_image(cell))
}

fn is_image(cell: &Cell) -> bool {
    cell.symbol().contains(KITTY_PLACEHOLDER)
}

/// `from` moved `amount` of the way to `to`. The terminal's own colors have
/// no value to move.
fn blend(from: Color, to: Color, amount: f32) -> Color {
    let (Color::Rgb(r, g, b), Color::Rgb(to_r, to_g, to_b)) = (from, to) else {
        return from;
    };
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::as_conversions
    )]
    let channel = |from: u8, to: u8| {
        (f32::from(from) + (f32::from(to) - f32::from(from)) * amount).round() as u8
    };
    Color::Rgb(channel(r, to_r), channel(g, to_g), channel(b, to_b))
}

/// Draw `buf` as far as an edge moving down `area` has come, `progress` of
/// the way. Rows ahead of it are dark, images included, and rows behind it
/// cool from the edge's color, `left` to `right`, to their own.
fn reveal(progress: f32, (left, right): (Color, Color), area: Rect, buf: &mut Buffer) {
    let edge = progress * (f32::from(area.height) + GLOW);
    for row in 0..area.height {
        let behind = edge - f32::from(row);
        let heat = (1.0 - behind / GLOW).clamp(0.0, 1.0).powi(2);
        for column in 0..area.width {
            let Some(cell) = buf.cell_mut((area.x + column, area.y + row)) else {
                continue;
            };
            if behind <= 0.0 {
                cell.reset();
            } else if !is_image(cell) {
                let hue = blend(left, right, f32::from(column) / f32::from(area.width));
                cell.fg = blend(cell.fg, hue, heat);
            }
        }
    }
}

/// The role of a running effect — used to cancel in-progress effects of the
/// same kind when a new one of the same role is registered.
///
/// `EffectManager<K>` requires `K: Clone + Ord + Debug + Default`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EffectKind {
    /// One-shot reveal played on TUI launch.
    #[default]
    Intro,
    /// Screen-switch transition (dissolve → coalesce).
    ScreenTransition,
    /// Notification toast fade-out.
    NotificationFade,
    /// Theme swap fade.
    ThemeSwap,
    /// Chart peak / threshold pulse.
    ChartPulse,
    /// Topology node state-change ripple.
    TopologyPulse,
}

/// Manages active tachyonfx effects on the TUI frame buffer.
pub struct EffectStack {
    manager: EffectManager<EffectKind>,
    /// When the effects last moved. `None` while none runs, so the time the
    /// screen stood still before one starts does not count as part of it.
    moved: Option<Instant>,
}

impl Default for EffectStack {
    fn default() -> Self {
        Self::new()
    }
}

impl EffectStack {
    pub fn new() -> Self {
        Self {
            manager: EffectManager::default(),
            moved: None,
        }
    }

    /// Play the one-shot launch reveal: a glowing edge runs down the screen
    /// and leaves it drawn. Subsequent calls cancel any prior intro that is
    /// still running.
    pub fn start_intro(&mut self) {
        let hues = (theme::accent_primary(), theme::accent_secondary());
        let effect = fx::effect_fn_buf(
            (),
            EffectTimer::from_ms(700, Interpolation::QuadOut),
            move |(), context, buf| reveal(context.alpha(), hues, context.area, buf),
        );
        self.manager.add_unique_effect(EffectKind::Intro, effect);
    }

    /// Play a subtle foreground fade when the active screen changes. It is
    /// mostly there after a frame or two, so it never holds up reading.
    pub fn start_screen_transition(&mut self) {
        let effect = fx::fade_from_fg(
            theme::bg_base(),
            EffectTimer::from_ms(140, Interpolation::QuadOut),
        )
        .with_filter(outside_images());
        self.manager
            .add_unique_effect(EffectKind::ScreenTransition, effect);
    }

    /// Play a restrained pulse when chart data establishes a new peak.
    pub fn start_chart_pulse(&mut self) {
        let effect = fx::ping_pong(
            fx::lighten_fg(0.18, EffectTimer::from_ms(180, Interpolation::SineOut))
                .with_pattern(RadialPattern::center().with_transition_width(10.0))
                .with_filter(outside_images()),
        );
        self.manager
            .add_unique_effect(EffectKind::ChartPulse, effect);
    }

    /// Register a custom effect under the given kind, cancelling any prior
    /// effect of the same kind. An effect without its own filter skips image
    /// cells; a wrapper effect must filter the effect it wraps itself.
    pub fn add_unique(&mut self, kind: EffectKind, effect: Effect) {
        self.manager
            .add_unique_effect(kind, effect.with_filter(outside_images()));
    }

    /// Apply all running effects to the frame drawn at `now`.
    pub fn process(&mut self, now: Instant, buf: &mut Buffer, area: Rect) {
        let step = self.moved.map_or(FRAME, |last| {
            now.saturating_duration_since(last).min(LONGEST_STEP)
        });
        let step = FxDuration::from_secs_f32(step.as_secs_f32());
        self.manager.process_effects(step, buf, area);
        self.moved = self.is_active().then_some(now);
    }

    /// Whether any effect is currently running.
    pub fn is_active(&self) -> bool {
        self.manager.is_running()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effect_stack_starts_inactive() {
        let stack = EffectStack::new();
        assert!(!stack.is_active());
    }

    #[test]
    fn intro_activates_stack() {
        let mut stack = EffectStack::new();
        stack.start_intro();
        assert!(stack.is_active());
    }

    #[test]
    fn screen_transition_activates_stack() {
        let mut stack = EffectStack::new();
        stack.start_screen_transition();
        assert!(stack.is_active());
    }

    #[test]
    fn a_screen_fades_in_from_the_theme_s_own_background() {
        let area = Rect::new(0, 0, 4, 1);
        let mut buf = Buffer::empty(area);
        buf.set_string(0, 0, "text", theme::text_primary());
        // The first of its 140 ms is all but the starting color.
        let mut fade = fx::fade_from_fg(
            theme::bg_base(),
            EffectTimer::from_ms(140, Interpolation::QuadOut),
        );
        fade.process(FxDuration::from_millis(1), &mut buf, area);
        let expected = buf[(0, 0)].fg;

        let mut drawn = Buffer::empty(area);
        drawn.set_string(0, 0, "text", theme::text_primary());
        let mut stack = EffectStack::new();
        stack.start_screen_transition();
        let start = Instant::now();
        stack.moved = Some(start);
        stack.process(start + Duration::from_millis(1), &mut drawn, area);
        assert_ne!(theme::bg_base(), Color::Black);
        assert_eq!(drawn[(0, 0)].fg, expected);
    }

    #[test]
    fn chart_pulse_activates_stack() {
        let mut stack = EffectStack::new();
        stack.start_chart_pulse();
        assert!(stack.is_active());
    }

    #[test]
    fn effect_kind_default_is_intro() {
        assert_eq!(EffectKind::default(), EffectKind::Intro);
    }

    #[test]
    fn effect_kind_ordering_is_stable() {
        assert!(EffectKind::Intro < EffectKind::ScreenTransition);
        assert!(EffectKind::ScreenTransition < EffectKind::NotificationFade);
        assert!(EffectKind::ChartPulse < EffectKind::TopologyPulse);
    }

    /// A buffer whose left half holds kitty placeholders and right half text.
    fn image_and_text_buffer(area: Rect) -> Buffer {
        let mut buf = Buffer::empty(area);
        let placeholder = KITTY_PLACEHOLDER.to_string();
        for y in area.top()..area.bottom() {
            for x in area.left()..area.right() {
                let cell = &mut buf[(x, y)];
                if x < area.width / 2 {
                    cell.set_symbol(&placeholder).set_fg(Color::Rgb(10, 20, 30));
                } else {
                    cell.set_symbol("x").set_fg(Color::Rgb(120, 120, 120));
                }
            }
        }
        buf
    }

    #[test]
    fn effects_never_recolor_image_placeholders() {
        let area = Rect::new(0, 0, 40, 10);
        let starts: [fn(&mut EffectStack); 2] = [
            EffectStack::start_screen_transition,
            EffectStack::start_chart_pulse,
        ];
        for start in starts {
            let mut stack = EffectStack::new();
            start(&mut stack);
            let mut buf = image_and_text_buffer(area);
            stack.process(Instant::now(), &mut buf, area);

            let text_changed = (area.width / 2..area.width)
                .any(|x| buf[(x, area.height / 2)].fg != Color::Rgb(120, 120, 120));
            assert!(text_changed, "the effect should still animate text");
            for y in area.top()..area.bottom() {
                for x in 0..area.width / 2 {
                    assert_eq!(buf[(x, y)].fg, Color::Rgb(10, 20, 30), "cell {x},{y}");
                }
            }
        }
    }

    #[test]
    fn process_with_no_effects_is_safe() {
        let mut stack = EffectStack::new();
        let area = Rect::new(0, 0, 20, 10);
        let mut buf = Buffer::empty(area);
        stack.process(Instant::now(), &mut buf, area);
        // No panic, no state change.
        assert!(!stack.is_active());
    }

    #[test]
    fn the_time_before_an_effect_is_not_part_of_it() {
        let area = Rect::new(0, 0, 40, 10);
        let start = Instant::now();
        let mut stack = EffectStack::new();
        stack.process(start, &mut image_and_text_buffer(area), area);

        // The screen stood still for a minute before the key.
        let pressed = start + Duration::from_mins(1);
        stack.start_screen_transition();
        stack.process(pressed, &mut image_and_text_buffer(area), area);
        assert!(stack.is_active(), "the first frame is not the last");

        // Nor does one stalled frame use the effect up.
        stack.process(
            pressed + Duration::from_secs(1),
            &mut image_and_text_buffer(area),
            area,
        );
        assert!(stack.is_active(), "it carries on after a stall");
    }

    #[test]
    fn the_reveal_holds_images_back_until_its_edge_passes() {
        let area = Rect::new(0, 0, 40, 10);
        let hues = (Color::Rgb(225, 53, 255), Color::Rgb(128, 255, 234));
        let whole = image_and_text_buffer(area);
        let mut buf = whole.clone();
        // The edge has come five rows down.
        reveal(5.0 / (10.0 + GLOW), hues, area, &mut buf);
        for row in 0..10 {
            let (image, text) = (&buf[(3, row)], &buf[(30, row)]);
            if row < 5 {
                assert_eq!(*image, whole[(3, row)], "image row {row}");
                assert_eq!(text.symbol(), "x", "text row {row}");
                assert_ne!(text.fg, whole[(30, row)].fg, "row {row} glows");
            } else {
                assert_eq!(image.symbol(), " ", "image row {row}");
                assert_eq!(text.symbol(), " ", "text row {row}");
            }
        }

        let mut buf = whole.clone();
        reveal(1.0, hues, area, &mut buf);
        assert_eq!(buf, whole, "it ends on the screen as drawn");
    }

    #[test]
    fn the_reveal_leaves_the_terminals_own_colors_alone() {
        let area = Rect::new(0, 0, 4, 1);
        let mut buf = Buffer::empty(area);
        buf[(0, 0)].set_symbol("x").set_fg(Color::Indexed(4));
        reveal(
            0.5,
            (Color::Rgb(225, 53, 255), Color::Rgb(128, 255, 234)),
            area,
            &mut buf,
        );
        assert_eq!(buf[(0, 0)].fg, Color::Indexed(4));
    }
}
