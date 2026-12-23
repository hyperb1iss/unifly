//! Shared plumbing for the list screens' tables: column widths planned from
//! the cell contents, selection that follows an entity across refreshes, and
//! a scroll position that lasts from frame to frame.

mod columns;
mod groups;
mod placement;
mod selection;
mod sheet;

use std::cell::Cell;
use std::ops::Range;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Row, Table, TableState};

pub use columns::{Column, plan_columns};
pub use groups::{day_label, group_row};
pub use placement::place_detail;
pub use selection::reselect;
pub use sheet::{Laid, Rows, Sheet, known};

use crate::tui::theme;

/// A table's header. The style is set on the row, not its cells, so the
/// rule under it runs unbroken across the gaps between columns.
pub fn header_row<'a, T: Into<Line<'a>>>(labels: impl IntoIterator<Item = T>) -> Row<'a> {
    Row::new(labels.into_iter().map(Into::into)).style(theme::table_header())
}

/// The cursor column of a list row, in the cursor's own color.
pub fn marker(is_selected: bool) -> Span<'static> {
    Span::styled(
        if is_selected { "\u{25B8}" } else { " " },
        theme::row_name(is_selected),
    )
}

/// Where a table scrolled to on the last frame.
///
/// Screens render from `&self`, so each frame draws a copy of the table's
/// state. Ratatui scrolls only as far as the selection needs from the
/// offset it is handed, so a copy that always starts at offset 0 pins the
/// selected row to the bottom of the view once the list scrolls, and
/// moving back up never shows the rows below the cursor. The offset each
/// frame scrolled to is kept here and handed to the next frame.
#[derive(Debug, Default)]
pub struct TableScroll(Cell<usize>);

impl TableScroll {
    /// The rows of `len` that a view of `body` rows shows: from where the
    /// last frame was, scrolled only as far as `selected` needs, the way
    /// [`Self::render`] does it.
    fn window(&self, body: usize, selected: Option<usize>, len: usize) -> Range<usize> {
        let mut first = self.0.get().min(len.saturating_sub(body));
        if body == 0 {
            return first..first;
        }
        if let Some(selected) = selected.map(|at| at.min(len.saturating_sub(1))) {
            first = first.min(selected).max((selected + 1).saturating_sub(body));
        }
        self.0.set(first);
        first..len.min(first + body)
    }

    /// Draw `table`, holding `len` one-line rows under a one-line header,
    /// with the selection in `state`, starting from where the last frame
    /// scrolled to, and keep this frame's scroll position. Returns the
    /// state as drawn, whose offset is the first row on screen.
    ///
    /// The kept offset never passes the last full page, so a list that
    /// shrinks fills the view from the bottom instead of hiding rows above
    /// blank space. Ratatui then scrolls the selected row into view.
    pub fn render(
        &self,
        frame: &mut Frame,
        table: Table<'_>,
        area: Rect,
        state: &TableState,
        len: usize,
    ) -> TableState {
        let body = usize::from(area.height.saturating_sub(1));
        let last_page = len.saturating_sub(body);
        let mut drawn = state.with_offset(self.0.get().min(last_page));
        frame.render_stateful_widget(table, area, &mut drawn);
        self.0.set(drawn.offset());
        drawn
    }
}

/// Draw with `draw` into a `width` x `height` test terminal and return the
/// rendered rows as text, for render assertions in screen tests.
#[cfg(test)]
pub(crate) fn render_lines(
    width: u16,
    height: u16,
    draw: impl FnOnce(&mut ratatui::Frame, ratatui::layout::Rect),
) -> Vec<String> {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("test terminal");
    terminal
        .draw(|frame| draw(frame, frame.area()))
        .expect("draw");
    let buffer = terminal.backend().buffer();
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect()
        })
        .collect()
}

/// Press `keys` at every height a terminal has and a few widths, drawing
/// as it goes. A release build aborts on a panic, so no size may cause one.
/// What a key asks for goes back to the screen, as the App would send it.
#[cfg(test)]
pub(crate) fn press_at_every_size(
    screen: &mut impl crate::tui::component::Component,
    keys: &[crossterm::event::KeyCode],
) {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    for width in [1, 2, 20, 80, 185] {
        for height in 0..=60 {
            let backend = TestBackend::new(width, height);
            let mut terminal = Terminal::new(backend).expect("test terminal");
            for run in keys.chunks(keys.len().div_ceil(3)) {
                for key in run {
                    let action = screen.handle_key_event((*key).into());
                    if let Some(action) = action.expect("key") {
                        screen.update(&action).expect("update");
                    }
                    let _ = (screen.hints(), screen.copyable());
                }
                // Nothing reads the frame, so it is not flushed: comparing it
                // with the last would take most of the time.
                let mut frame = terminal.get_frame();
                let area = frame.area();
                screen.render(&mut frame, area);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use ratatui::layout::Constraint;
    use ratatui::widgets::{Row, Table, TableState};

    use super::{TableScroll, render_lines};

    /// Draw `len` numbered rows under a header in a 10-row area (9 body
    /// rows) with `selected` selected, returning the body rows on screen
    /// and the state as drawn.
    fn draw(scroll: &TableScroll, len: usize, selected: usize) -> (Vec<String>, TableState) {
        let state = TableState::default().with_selected(Some(selected));
        let mut drawn = TableState::default();
        let rows = render_lines(20, 10, |frame, area| {
            let rows = (0..len).map(|index| Row::new([format!("row-{index:02}")]));
            let table = Table::new(rows, [Constraint::Length(10)]).header(Row::new(["Name"]));
            drawn = scroll.render(frame, table, area, &state, len);
        });
        let body = rows.into_iter().skip(1).map(|row| row.trim().to_owned());
        (body.collect(), drawn)
    }

    #[test]
    fn the_view_stays_scrolled_while_the_cursor_moves_back_up() {
        let scroll = TableScroll::default();
        let (_, drawn) = draw(&scroll, 40, 39);
        assert_eq!(drawn.offset(), 31);

        let (rows, drawn) = draw(&scroll, 40, 33);
        assert_eq!(drawn.offset(), 31, "moving up inside the view keeps it");
        assert_eq!(rows.first().map(String::as_str), Some("row-31"));
        assert_eq!(rows.last().map(String::as_str), Some("row-39"));

        let (_, drawn) = draw(&scroll, 40, 25);
        assert_eq!(drawn.offset(), 25, "moving above the view scrolls up");
    }

    #[test]
    fn a_shrinking_list_fills_the_view_from_the_bottom() {
        let scroll = TableScroll::default();
        draw(&scroll, 40, 39);

        let (rows, drawn) = draw(&scroll, 35, 34);
        assert_eq!(drawn.offset(), 26, "{rows:?}");
        assert_eq!(rows.first().map(String::as_str), Some("row-26"));
        assert_eq!(rows.last().map(String::as_str), Some("row-34"));

        // Still scrolled, a cursor above the clamped view pulls it up.
        draw(&scroll, 40, 39);
        let (_, drawn) = draw(&scroll, 35, 20);
        assert_eq!(drawn.offset(), 20);
    }

    #[test]
    fn a_list_shorter_than_the_view_starts_at_the_top() {
        let scroll = TableScroll::default();
        draw(&scroll, 40, 39);

        let (rows, drawn) = draw(&scroll, 3, 2);
        assert_eq!(drawn.offset(), 0);
        assert_eq!(rows.first().map(String::as_str), Some("row-00"));
    }
}
