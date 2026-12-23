//! The box every overlay and dialog is drawn in, so that they line up,
//! close the same way, and stand clear of the screen behind them.

use crossterm::event::KeyCode;
use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::widgets::{Block, BorderType, Borders, Clear};

use crate::tui::theme;
use crate::tui::widgets::click::{Click, ClickLine, Hint, HitMap};

/// How far the screen behind a box fades toward the background, in
/// percent.
const FADE: u16 = 55;

/// The character that stands in for an image cell. Its colors name the
/// image, so they cannot be changed.
const IMAGE_CELL: char = '\u{10EEEE}';

/// A titled box over the screen.
pub struct Modal<'a> {
    title: &'a str,
    border: Style,
    footer: ClickLine<'static, Click>,
    outside: Click,
}

impl<'a> Modal<'a> {
    pub fn new(title: &'a str) -> Self {
        Self {
            title,
            border: theme::border_focused(),
            footer: ClickLine::default(),
            outside: Click::Key(KeyCode::Esc.into()),
        }
    }

    /// Keep the box open when a tap misses it, for one that holds a draft
    /// a stray tap must not throw away.
    pub fn keep_open(mut self) -> Self {
        self.outside = Click::Absorb;
        self
    }

    /// Draw the border in `color`, for a box that says more than "I have
    /// the keyboard".
    pub fn border(mut self, color: Color) -> Self {
        self.border = Style::default().fg(color);
        self
    }

    /// The keys the box takes, on its bottom border.
    pub fn footer(mut self, hints: &[Hint]) -> Self {
        self.footer
            .push_hints(hints, theme::key_hint_key(), theme::key_hint());
        self
    }

    /// Draw the box centered in `within`, `size` columns and rows or what
    /// fits, over the faded frame. Returns the room for its text, which
    /// starts under the title's first letter.
    ///
    /// A tap outside the box presses `Esc`, which closes it or answers no,
    /// unless it is to [stay open](Self::keep_open), and a tap inside that misses its buttons does nothing.
    pub fn draw(
        self,
        frame: &mut Frame,
        within: Rect,
        size: (u16, u16),
        hits: &mut HitMap<Click>,
    ) -> Rect {
        let screen = frame.area();
        let modal = centered(within, size);
        hits.push(screen, self.outside);
        hits.push(modal, Click::Absorb);

        fade(frame.buffer_mut(), screen);
        frame.render_widget(Clear, modal);
        let block = Block::default()
            .title(format!(" {} ", self.title))
            .title_style(theme::title_style())
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(self.border)
            .style(Style::default().bg(theme::bg_base()));
        frame.render_widget(block, modal);

        let footer_width = u16::try_from(self.footer.width()).unwrap_or(u16::MAX);
        if footer_width > 0 {
            let row = Rect {
                x: modal.x.saturating_add(1),
                y: modal.bottom().saturating_sub(1),
                width: footer_width.saturating_add(2),
                height: 1,
            }
            .intersection(Rect {
                width: modal.width.saturating_sub(1),
                ..modal
            });
            frame.render_widget(Clear, row);
            frame.render_widget(
                Block::default().style(Style::default().bg(theme::bg_base())),
                row,
            );
            let keys = Rect {
                x: row.x.saturating_add(1),
                width: row.width.saturating_sub(2),
                ..row
            };
            let line = self.footer.draw(keys, hits);
            frame.render_widget(line, keys);
        }

        Rect {
            x: modal.x.saturating_add(2),
            y: modal.y.saturating_add(1),
            width: modal.width.saturating_sub(4),
            height: modal.height.saturating_sub(2),
        }
    }
}

/// The middle of `area`: `size` columns and rows, or what leaves a cell
/// clear on every side.
pub fn centered(area: Rect, size: (u16, u16)) -> Rect {
    let width = size.0.min(area.width.saturating_sub(2));
    let height = size.1.min(area.height.saturating_sub(2));
    Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    )
}

/// Fade what is drawn in `area` toward the background, so the box over it
/// is the one thing in focus while its surroundings can still be read.
fn fade(buffer: &mut Buffer, area: Rect) {
    let base = theme::bg_base();
    for position in area.intersection(buffer.area).positions() {
        let Some(cell) = buffer.cell_mut(position) else {
            continue;
        };
        if cell.symbol().starts_with(IMAGE_CELL) {
            continue;
        }
        cell.fg = mix(cell.fg, base);
        cell.bg = mix(cell.bg, base);
        cell.underline_color = mix(cell.underline_color, base);
    }
}

/// `color` moved [`FADE`] percent of the way to `base`. The terminal's own
/// colors have no value to move.
fn mix(color: Color, base: Color) -> Color {
    let (Color::Rgb(r, g, b), Color::Rgb(to_r, to_g, to_b)) = (color, base) else {
        return color;
    };
    let channel = |from: u8, to: u8| {
        let mixed = (u16::from(from) * (100 - FADE) + u16::from(to) * FADE) / 100;
        u8::try_from(mixed).unwrap_or(u8::MAX)
    };
    Color::Rgb(channel(r, to_r), channel(g, to_g), channel(b, to_b))
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::layout::Position;

    use super::*;

    #[test]
    fn the_box_takes_every_tap_and_the_one_outside_it_is_esc() {
        let mut hits = HitMap::default();
        let mut inner = Rect::default();
        Terminal::new(TestBackend::new(60, 20))
            .expect("terminal")
            .draw(|frame| {
                inner = Modal::new("Box")
                    .footer(&[Hint::button("Enter", "open", KeyCode::Enter)])
                    .draw(frame, frame.area(), (40, 10), &mut hits);
            })
            .expect("draw");

        let presses = |x, y, code: KeyCode| matches!(hits.at(x, y), Some(Click::Key(key)) if key.code == code);
        assert!(presses(0, 0, KeyCode::Esc));
        assert!(matches!(hits.at(inner.x, inner.y), Some(Click::Absorb)));
        assert!(presses(inner.x, inner.bottom(), KeyCode::Enter));
    }

    #[test]
    fn a_box_with_a_draft_in_it_ignores_a_tap_outside() {
        let mut hits = HitMap::default();
        Terminal::new(TestBackend::new(60, 20))
            .expect("terminal")
            .draw(|frame| {
                let form = Modal::new("Form").keep_open();
                form.draw(frame, frame.area(), (40, 10), &mut hits);
            })
            .expect("draw");
        assert!(matches!(hits.at(0, 0), Some(Click::Absorb)));
    }

    #[test]
    fn the_screen_behind_fades_except_where_an_image_is() {
        let shown = Color::Rgb(200, 100, 0);
        let mut buffer = Buffer::empty(Rect::new(0, 0, 2, 1));
        buffer[(0, 0)].set_symbol("a").set_fg(shown);
        buffer[(1, 0)].set_char(IMAGE_CELL).set_fg(shown);
        fade(&mut buffer, Rect::new(0, 0, 2, 1));
        assert_ne!(buffer[Position::new(0, 0)].fg, shown);
        assert_eq!(buffer[Position::new(1, 0)].fg, shown);
    }
}
