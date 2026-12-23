//! Semantic theme adapter for unifly-tui.
//!
//! Bridges Opaline's token-based theme engine to unifly-specific UI concepts.
//! All colors resolve at runtime from the active theme — swap themes and every
//! widget follows.

use std::sync::{Arc, OnceLock};

use opaline::names::tokens;
use ratatui::style::{Color, Modifier, Style};

// ── Token derivation ─────────────────────────────────────────────────

/// Register unifly-specific derived tokens on a theme.
///
/// Called automatically during [`initialize`]. Tokens are registered with
/// `register_default_token`, so TOML overrides take priority.
pub fn derive_tokens(theme: &mut opaline::Theme) {
    let accent_primary = theme.color(tokens::ACCENT_PRIMARY);
    let accent_secondary = theme.color(tokens::ACCENT_SECONDARY);
    let accent_tertiary = theme.color(tokens::ACCENT_TERTIARY);

    // Area fills for traffic charts: accents most of the way to the
    // background, whichever way that is.
    let base = theme.color(tokens::BG_BASE);
    theme.register_default_token("unifly.tx_fill", accent_secondary.lerp(base, 0.85));
    theme.register_default_token("unifly.rx_fill", accent_tertiary.lerp(base, 0.85));
    theme.register_default_token(
        "unifly.tx_gradient.start",
        accent_secondary.lerp(base, 0.93),
    );
    theme.register_default_token("unifly.tx_gradient.end", accent_secondary.lerp(base, 0.45));
    theme.register_default_token("unifly.rx_gradient.start", accent_tertiary.lerp(base, 0.93));
    theme.register_default_token("unifly.rx_gradient.end", accent_tertiary.lerp(base, 0.45));
    theme.register_default_token(
        "unifly.client_gradient.start",
        accent_primary.lerp(base, 0.93),
    );
    theme.register_default_token(
        "unifly.client_gradient.end",
        accent_primary.lerp(base, 0.45),
    );

    theme.register_default_token("unifly.wifi.your_ap", theme.color(tokens::ACCENT_PRIMARY));
    theme.register_default_token("unifly.wifi.neighbor", theme.color(tokens::TEXT_MUTED));
    theme.register_default_token("unifly.wifi.conflict", theme.color(tokens::WARNING));
    // One hue: the cells are drawn in ever denser shades, and a busy hour
    // is not a warning.
    theme.register_default_token("unifly.events.density.low", accent_secondary);
    theme.register_default_token("unifly.events.density.mid", accent_secondary);
    theme.register_default_token("unifly.events.density.high", accent_secondary);
}

const DEFAULT_THEME: &str = "silkcircuit-neon";

/// Initialize the theme subsystem. Call early in `main()`, before any rendering.
///
/// Resolution priority: explicit name > default (`silkcircuit-neon`).
/// A name that does not load leaves the default in place, and the error says
/// so for the reader.
pub fn initialize(theme_name: Option<&str>) -> Result<(), String> {
    let name = theme_name.unwrap_or(DEFAULT_THEME);
    opaline::load_theme_by_name_with(name, derive_tokens).map_err(|error| {
        tracing::warn!("failed to load theme '{name}': {error}, falling back to default");
        let _ = opaline::load_theme_by_name_with(DEFAULT_THEME, derive_tokens);
        format!("No theme is called '{name}', so this is {DEFAULT_THEME}. Press Ctrl+k and pick Change the theme to see them all")
    })
}

// ── Helpers ──────────────────────────────────────────────────────────

/// Snapshot of the active theme. Cheap (`Arc` clone).
#[inline]
fn t() -> Arc<opaline::Theme> {
    opaline::current()
}

// ── Semantic color accessors ─────────────────────────────────────────

pub fn accent_primary() -> Color {
    t().color(tokens::ACCENT_PRIMARY).into()
}
pub fn accent_secondary() -> Color {
    t().color(tokens::ACCENT_SECONDARY).into()
}
pub fn accent_tertiary() -> Color {
    t().color(tokens::ACCENT_TERTIARY).into()
}
pub fn text_primary() -> Color {
    t().color(tokens::TEXT_PRIMARY).into()
}
pub fn text_secondary() -> Color {
    t().color(tokens::TEXT_SECONDARY).into()
}
pub fn text_muted() -> Color {
    t().color(tokens::TEXT_MUTED).into()
}
pub fn success() -> Color {
    t().color(tokens::SUCCESS).into()
}
pub fn error() -> Color {
    t().color(tokens::ERROR).into()
}
pub fn warning() -> Color {
    t().color(tokens::WARNING).into()
}
pub fn info() -> Color {
    t().color(tokens::INFO).into()
}
pub fn bg_base() -> Color {
    t().color(tokens::BG_BASE).into()
}
pub fn bg_highlight() -> Color {
    t().color(tokens::BG_HIGHLIGHT).into()
}
pub fn border_focused_color() -> Color {
    t().color(tokens::BORDER_FOCUSED).into()
}
pub fn border_unfocused() -> Color {
    t().color(tokens::BORDER_UNFOCUSED).into()
}

/// The color the terminal says its own background is.
static TERMINAL_BACKGROUND: OnceLock<Color> = OnceLock::new();

#[cfg(feature = "tui-graphics")]
pub fn set_terminal_background((red, green, blue): (u8, u8, u8)) {
    let _ = TERMINAL_BACKGROUND.set(Color::Rgb(red, green, blue));
}

/// What a frame is drawn over: the terminal's own background where the
/// theme can be read on it, so a transparent terminal stays transparent,
/// and the theme's anywhere else.
pub fn base_style() -> Style {
    if readable_on(bg_base(), TERMINAL_BACKGROUND.get().copied()) {
        Style::default()
    } else {
        Style::default().fg(text_primary()).bg(bg_base())
    }
}

/// Whether a theme made for `base` can be read on `terminal`: both dark or
/// both light. A terminal that has not said is taken not to match.
fn readable_on(base: Color, terminal: Option<Color>) -> bool {
    is_light(base).is_some_and(|light| terminal.and_then(is_light) == Some(light))
}

fn is_light(color: Color) -> Option<bool> {
    let Color::Rgb(red, green, blue) = color else {
        return None;
    };
    let luma = u32::from(red) * 299 + u32::from(green) * 587 + u32::from(blue) * 114;
    Some(luma > 127_500)
}

// ── unifly-derived color accessors ───────────────────────────────────

pub fn tx_fill() -> Color {
    t().color("unifly.tx_fill").into()
}
pub fn rx_fill() -> Color {
    t().color("unifly.rx_fill").into()
}

pub fn tx_gradient_endpoints() -> (Color, Color) {
    let th = t();
    (
        th.color("unifly.tx_gradient.start").into(),
        th.color("unifly.tx_gradient.end").into(),
    )
}

pub fn rx_gradient_endpoints() -> (Color, Color) {
    let th = t();
    (
        th.color("unifly.rx_gradient.start").into(),
        th.color("unifly.rx_gradient.end").into(),
    )
}

pub fn client_gradient_endpoints() -> (Color, Color) {
    let th = t();
    (
        th.color("unifly.client_gradient.start").into(),
        th.color("unifly.client_gradient.end").into(),
    )
}

pub fn wifi_your_ap() -> Color {
    t().color("unifly.wifi.your_ap").into()
}

pub fn wifi_neighbor() -> Color {
    t().color("unifly.wifi.neighbor").into()
}

pub fn wifi_conflict() -> Color {
    t().color("unifly.wifi.conflict").into()
}

pub fn event_density_colors() -> [Color; 3] {
    let th = t();
    [
        th.color("unifly.events.density.low").into(),
        th.color("unifly.events.density.mid").into(),
        th.color("unifly.events.density.high").into(),
    ]
}

// ── Semantic style accessors ─────────────────────────────────────────

/// Title text for blocks/panels.
pub fn title_style() -> Style {
    Style::default()
        .fg(accent_secondary())
        .add_modifier(Modifier::BOLD)
}

/// Border for a focused panel.
pub fn border_focused() -> Style {
    Style::default().fg(accent_primary())
}

/// Border for an unfocused panel.
pub fn border_default() -> Style {
    Style::default().fg(border_unfocused())
}

/// Table header row: bright labels over a quiet rule.
pub fn table_header() -> Style {
    Style::default()
        .fg(accent_secondary())
        .underline_color(border_unfocused())
        .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
}

/// Normal table row text.
pub fn table_row() -> Style {
    Style::default().fg(text_secondary())
}

/// The base style of a selected row. Cells that carry meaning in their
/// color (a state, a signal, an action) keep it on top of this, so
/// selecting a row never hides what it says.
pub fn table_selected() -> Style {
    Style::default()
        .fg(text_primary())
        .bg(bg_highlight())
        .add_modifier(Modifier::BOLD)
}

/// The name an entity's row leads with, in the cursor's color when the
/// row is selected.
pub fn row_name(is_selected: bool) -> Style {
    if is_selected {
        Style::default()
            .fg(accent_primary())
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(accent_secondary())
    }
}

/// A list row's base style.
pub fn row_style(is_selected: bool) -> Style {
    if is_selected {
        table_selected()
    } else {
        table_row()
    }
}

/// Active tab in the tab bar.
pub fn tab_active() -> Style {
    Style::default()
        .fg(accent_primary())
        .add_modifier(Modifier::UNDERLINED)
}

/// Inactive tab in the tab bar.
pub fn tab_inactive() -> Style {
    Style::default().fg(text_secondary())
}

/// Status bar text.
#[allow(dead_code)]
pub fn status_bar() -> Style {
    Style::default().fg(text_secondary())
}

/// Key hint text (e.g., "q quit  ? help").
pub fn key_hint() -> Style {
    Style::default().fg(text_muted())
}

/// Key hint key character.
pub fn key_hint_key() -> Style {
    Style::default()
        .fg(accent_secondary())
        .add_modifier(Modifier::BOLD)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DARK: Color = Color::Rgb(18, 16, 26);
    const LIGHT: Color = Color::Rgb(239, 241, 245);

    #[test]
    fn a_theme_is_read_on_a_terminal_of_its_own_kind() {
        assert!(readable_on(DARK, Some(Color::Rgb(0, 0, 0))));
        assert!(readable_on(LIGHT, Some(Color::Rgb(255, 255, 255))));

        assert!(!readable_on(LIGHT, Some(DARK)));
        assert!(!readable_on(DARK, Some(LIGHT)));
        assert!(!readable_on(DARK, None), "the terminal has not said");
    }

    #[test]
    fn chart_fills_fade_to_the_background_of_a_light_theme() {
        let mut theme = opaline::load_by_name("catppuccin-latte").expect("built-in theme");
        derive_tokens(&mut theme);

        for fill in ["unifly.tx_gradient.start", "unifly.rx_gradient.start"] {
            assert_eq!(is_light(theme.color(fill).into()), Some(true), "{fill}");
        }
    }
}
