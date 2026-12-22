//! The theme picker: every theme in a list, each shown live on the whole
//! app as the cursor reaches it. `Esc` puts the old theme back.

use crossterm::event::{KeyCode, KeyEvent};
use opaline::{ThemeSelector, ThemeSelectorAction, ThemeSelectorState};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::widgets::{Block, BorderType, Borders, Clear};

use crate::tui::theme;
use crate::tui::widgets::click::{Click, HitMap};
use crate::tui::widgets::modal::centered;

/// Columns and rows the picker takes where they fit.
const SIZE: (u16, u16) = (80, 28);

/// What a key did to the picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    /// It stays open.
    Open,
    /// It closed with the theme it opened on.
    Cancelled,
    /// It closed on this theme, which is already showing.
    Theme(String),
}

/// An open theme picker.
pub struct ThemePicker(ThemeSelectorState);

impl ThemePicker {
    pub fn open() -> Self {
        Self(ThemeSelectorState::with_current_selected().with_derive(theme::derive_tokens))
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> Pick {
        match self.0.handle_key(key) {
            ThemeSelectorAction::Select(theme_id) => Pick::Theme(theme_id),
            ThemeSelectorAction::Cancel => Pick::Cancelled,
            _ => Pick::Open,
        }
    }

    /// Walk the list one theme down, or one back up.
    pub fn step(&mut self, by: isize) {
        let key = if by < 0 { KeyCode::Up } else { KeyCode::Down };
        self.0.handle_key(key.into());
    }

    /// Draw the picker centered in `area`. The screen behind it stays as
    /// it is: it is what a theme is judged on.
    ///
    /// A tap outside the picker cancels it, as `Esc` does. Taps inside do
    /// nothing: the list keeps its cursor to itself, so a tapped row
    /// cannot be told apart from the highlighted one.
    pub fn render(&mut self, frame: &mut Frame, area: Rect, hits: &mut HitMap<Click>) {
        let picker = centered(area, SIZE);
        hits.push(frame.area(), Click::Key(KeyCode::Esc.into()));
        hits.push(picker, Click::Absorb);
        frame.render_widget(Clear, picker);
        frame.render_widget(
            Block::default().style(Style::default().bg(theme::bg_base())),
            picker,
        );
        frame.render_stateful_widget(ThemeSelector::new(), picker, &mut self.0);
        // The list draws a square border of its own; the app's boxes are
        // rounded.
        frame.render_widget(
            Block::default()
                .title(" Theme ")
                .title_style(theme::title_style())
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(theme::border_focused()),
            picker,
        );
    }
}
