//! A list screen's table, described a column at a time.
//!
//! Each column names its header, how to draw a row's cell, and how it
//! behaves when the width is short or plentiful. The sheet decides which
//! columns show, sizes them to their contents, lines numbers up on the
//! right, and closes a cut cell with an ellipsis, so every table settles
//! those the same way.

use std::cell::RefCell;
use std::ops::{Deref, Range};

use ratatui::Frame;
use ratatui::layout::{Constraint, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Row, Table, TableState};

use super::columns::{Column, plan_columns};
use super::{TableScroll, header_row};
use crate::tui::theme;
use crate::tui::widgets::detail_grid::NONE;
use crate::tui::widgets::wrap::truncate;

/// Cells an optional column needs beyond its own width and the gap before
/// it, so a table that adds columns never packs them edge to edge.
const BREATHING_ROOM: u16 = 1;

type DrawCell<'a> = Box<dyn Fn(usize) -> Line<'a> + 'a>;

/// One column of a [`Sheet`], configured by chaining on what
/// [`Sheet::column`] returns.
pub struct SheetColumn<'a> {
    header: String,
    cell: DrawCell<'a>,
    max: u16,
    floor: Option<u16>,
    at_least: u16,
    tight: bool,
    number: bool,
    rank: u8,
}

impl SheetColumn<'_> {
    /// Never wider than `cells`; a longer value is cut.
    pub fn max(&mut self, cells: u16) -> &mut Self {
        self.max = cells;
        self
    }

    /// Let the column give width back, down to `cells`, on a table too
    /// narrow for all of them.
    pub fn shrink_to(&mut self, cells: u16) -> &mut Self {
        self.floor = Some(cells);
        self
    }

    /// Hold at least `cells`, so values that change every refresh do not
    /// move the columns after them.
    pub fn at_least(&mut self, cells: u16) -> &mut Self {
        self.at_least = cells;
        self
    }

    /// Keep the next column one cell away, for a mark that belongs to it.
    pub fn tight(&mut self) -> &mut Self {
        self.tight = true;
        self
    }

    /// Align the header and the values on the right, so digits of the same
    /// weight stand under each other.
    pub fn number(&mut self) -> &mut Self {
        self.number = true;
        self
    }

    /// Show the column only where the table has room for it once every
    /// column of a lower rank is in. Columns that share a rank belong
    /// together and show all at once or not at all. Columns without a rank
    /// always show.
    pub fn rank(&mut self, rank: u8) -> &mut Self {
        self.rank = rank;
        self
    }
}

/// The rows of a long table, in the order they are drawn, with how wide
/// the values of each column turned out to be, so [`Sheet::draw`] measures
/// them once and not every frame.
///
/// The rows cannot be changed in place, so a width never outlives the rows
/// it was measured on. A cell that also reads something else, such as the
/// name of a device a row points at, needs a new list when that changes.
#[derive(Debug)]
pub struct Rows<T> {
    rows: Vec<T>,
    widths: Widths,
}

/// The widest value of each column, once the column has been drawn.
type Widths = RefCell<Vec<Option<u16>>>;

impl<T> From<Vec<T>> for Rows<T> {
    fn from(rows: Vec<T>) -> Self {
        Self {
            rows,
            widths: Widths::default(),
        }
    }
}

impl<T> Default for Rows<T> {
    fn default() -> Self {
        Vec::new().into()
    }
}

impl<T> Deref for Rows<T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        &self.rows
    }
}

/// A table being described.
pub struct Sheet<'a> {
    rows: usize,
    selected: Option<usize>,
    columns: Vec<SheetColumn<'a>>,
}

/// A [`Sheet`] fitted to a width, ready to draw whole or a row at a time.
pub struct Laid<'a> {
    pub header: Row<'a>,
    pub rows: Vec<Row<'a>>,
    pub widths: Vec<Constraint>,
}

impl<'a> Laid<'a> {
    pub fn into_table(self) -> Table<'a> {
        Table::new(self.rows, self.widths).header(self.header)
    }
}

impl<'a> Sheet<'a> {
    /// A table of `rows` rows with the cursor on `selected`.
    pub fn new(rows: usize, selected: Option<usize>) -> Self {
        Self {
            rows,
            selected,
            columns: Vec::new(),
        }
    }

    /// Add a column. `cell` draws the row it is given, and is not called
    /// at all for a column that has no room.
    pub fn column<T: Into<Line<'a>>>(
        &mut self,
        header: impl Into<String>,
        cell: impl Fn(usize) -> T + 'a,
    ) -> &mut SheetColumn<'a> {
        let at = self.columns.len();
        self.columns.push(SheetColumn {
            header: header.into(),
            cell: Box::new(move |row| cell(row).into()),
            max: u16::MAX,
            floor: None,
            at_least: 0,
            tight: false,
            number: false,
            rank: 0,
        });
        &mut self.columns[at]
    }

    /// Draw the table over `rows`, building only the ones on screen and
    /// starting from where the last frame scrolled to. The columns are
    /// sized to every row, so they hold still while the list scrolls. A
    /// table drawn this way describes the same columns in every frame.
    /// Returns the state as drawn, whose offset is the first row on screen.
    pub fn draw<T>(
        self,
        frame: &mut Frame,
        area: Rect,
        scroll: &TableScroll,
        rows: &Rows<T>,
    ) -> TableState {
        debug_assert_eq!(self.rows, rows.len(), "the sheet describes these rows");
        let body = usize::from(area.height.saturating_sub(1));
        let shown = scroll.window(body, self.selected, self.rows);
        let drawn = TableState::new()
            .with_offset(shown.start)
            .with_selected(self.selected);
        let table = self
            .lay_out_rows(area.width, shown, &rows.widths)
            .into_table();
        frame.render_widget(table, area);
        drawn
    }

    /// Pick the columns that fit `width`, and size and draw them.
    pub fn lay_out(self, width: u16) -> Laid<'a> {
        let every_row = 0..self.rows;
        self.lay_out_rows(width, every_row, &Widths::default())
    }

    fn lay_out_rows(self, width: u16, shown: Range<usize>, widths: &Widths) -> Laid<'a> {
        let Self {
            rows,
            selected,
            columns,
        } = self;
        let mut measured = widths.borrow_mut();
        if measured.len() != columns.len() {
            *measured = vec![None; columns.len()];
        }
        let mut drawn: Vec<Option<Drawn<'a>>> = columns.iter().map(|_| None).collect();
        let mut used = 0_u16;
        let mut order: Vec<usize> = (0..columns.len()).collect();
        order.sort_by_key(|index| columns[*index].rank);
        for group in order.chunk_by(|a, b| columns[*a].rank == columns[*b].rank) {
            let optional = columns[group[0]].rank > 0;
            let used_with = |wants: &mut dyn Iterator<Item = u16>| {
                wants.fold(used, |used, want| {
                    used.saturating_add(want).saturating_add(1 + BREATHING_ROOM)
                })
            };
            // Not even the headers fit: spare the cells.
            let headers = used_with(&mut group.iter().map(|at| text_width(&columns[*at].header)));
            if optional && headers > width {
                break;
            }
            let cells: Vec<Drawn<'a>> = group
                .iter()
                .map(|at| Drawn::new(&columns[*at], rows, &shown, &mut measured[*at]))
                .collect();
            let needs = used_with(&mut cells.iter().map(|cells| cells.plan.want()));
            if optional && needs > width {
                break;
            }
            used = needs;
            for (at, cells) in group.iter().zip(cells) {
                drawn[*at] = Some(cells);
            }
        }

        let drawn: Vec<Drawn<'a>> = drawn.into_iter().flatten().collect();
        let plan: Vec<Column> = drawn.iter().map(|column| column.plan).collect();
        // The cursor keeps the first column off the left border; a table
        // with a cell to spare keeps the last one off the right.
        let wanted = plan.iter().map(|column| column.want().saturating_add(1));
        let margin = u16::from(wanted.fold(0, u16::saturating_add) <= width);
        let widths = plan_columns(&plan, width - margin);
        let mut body: Vec<Vec<Cell<'a>>> = shown.clone().map(|_| Vec::new()).collect();
        let mut headers = Vec::new();
        for (column, room) in drawn.into_iter().zip(&widths) {
            let want = column.plan.want();
            let room = match room {
                Constraint::Length(room) => (*room).min(want),
                _ => want,
            };
            let place = |line: Line<'a>| {
                let line = clip(line, room);
                if column.number {
                    indent(line, room)
                } else {
                    line
                }
            };
            headers.push(place(Line::from(column.header)));
            for (row, cell) in body.iter_mut().zip(column.cells) {
                row.push(Cell::from(place(cell)));
            }
        }

        let rows = body
            .into_iter()
            .zip(shown)
            .map(|(cells, index)| Row::new(cells).style(theme::row_style(selected == Some(index))))
            .collect();
        Laid {
            header: header_row(headers),
            rows,
            widths,
        }
    }
}

/// A column with the cells that show drawn and its width request known.
struct Drawn<'a> {
    header: String,
    number: bool,
    plan: Column,
    cells: Vec<Line<'a>>,
}

impl<'a> Drawn<'a> {
    /// Draw the rows in `shown`. The first time, when `measured` has no
    /// width yet, it takes drawing all `rows` to find the widest.
    fn new(
        column: &SheetColumn<'a>,
        rows: usize,
        shown: &Range<usize>,
        measured: &mut Option<u16>,
    ) -> Self {
        let draw = |rows: Range<usize>| rows.map(|row| (column.cell)(row)).collect();
        let (cells, values): (Vec<Line<'a>>, u16) = if let Some(values) = *measured {
            (draw(shown.clone()), values)
        } else {
            let mut every: Vec<Line<'a>> = draw(0..rows);
            let values = every.iter().map(line_width).max().unwrap_or(0);
            every.truncate(shown.end);
            (every.split_off(shown.start.min(every.len())), values)
        };
        *measured = Some(values);
        let widest = values.max(text_width(&column.header));
        let mut plan = Column::fixed(widest.min(column.max).max(column.at_least));
        if let Some(floor) = column.floor {
            plan = plan.shrink_to(floor);
        }
        if column.tight {
            plan = plan.tight();
        }
        Self {
            header: column.header.clone(),
            number: column.number,
            plan,
            cells,
        }
    }
}

fn text_width(text: &str) -> u16 {
    u16::try_from(Span::raw(text).width()).unwrap_or(u16::MAX)
}

fn line_width(line: &Line<'_>) -> u16 {
    u16::try_from(line.width()).unwrap_or(u16::MAX)
}

/// `line` pushed to the right edge of `width` cells.
fn indent(mut line: Line<'_>, width: u16) -> Line<'_> {
    let pad = width.saturating_sub(line_width(&line));
    if pad > 0 {
        line.spans
            .insert(0, Span::raw(" ".repeat(usize::from(pad))));
    }
    line
}

/// `line` cut to `width` cells. Its widest span gives way, so a mark
/// drawn beside a long name stays whole.
fn clip(mut line: Line<'_>, width: u16) -> Line<'_> {
    let over = usize::from(line_width(&line).saturating_sub(width));
    if over > 0
        && let Some(widest) = line.spans.iter_mut().max_by_key(|span| span.width())
    {
        let room = widest.width().saturating_sub(over);
        widest.content = truncate(&widest.content, room).into();
    }
    line
}

/// A value the controller may not have reported, drawn as a quiet dash
/// when it did not.
pub fn known<T: Into<Line<'static>>>(value: Option<T>) -> Line<'static> {
    value.map_or_else(
        || Line::styled(NONE, Style::default().fg(theme::text_muted())),
        Into::into,
    )
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use pretty_assertions::assert_eq;
    use ratatui::text::Line;
    use ratatui::widgets::TableState;

    use super::{Rows, Sheet};
    use crate::tui::table::{TableScroll, marker, render_lines};
    use crate::tui::widgets::click::{Click, HitMap, left_click};

    const NAMES: [&str; 2] = ["ap-atrium", "a-long-name-for-a-switch"];
    const CLIENTS: [&str; 2] = ["7", "142"];

    fn draw(width: u16, describe: impl FnOnce(&mut Sheet<'static>)) -> Vec<String> {
        let mut sheet = Sheet::new(2, None);
        describe(&mut sheet);
        render_lines(width, 3, |frame, area| {
            frame.render_widget(sheet.lay_out(area.width).into_table(), area);
        })
    }

    #[test]
    fn numbers_and_their_header_end_in_the_same_column() {
        let rows = draw(60, |sheet| {
            sheet.column("Name", |row| NAMES[row]);
            sheet.column("Clients", |row| CLIENTS[row]).number();
            sheet.column("Note", |_| "x");
        });
        let end = |row: &str, text: &str| row.find(text).map(|at| at + text.len());
        assert_eq!(end(&rows[0], "Clients"), end(&rows[1], "7"), "{rows:#?}");
        assert_eq!(end(&rows[0], "Clients"), end(&rows[2], "142"), "{rows:#?}");
        assert_eq!(rows[0].find("Note"), rows[1].find('x'), "{rows:#?}");
    }

    #[test]
    fn a_cut_cell_ends_in_an_ellipsis_and_numbers_stay_whole() {
        let rows = draw(20, |sheet| {
            sheet.column("Name", |row| NAMES[row]).shrink_to(6);
            sheet.column("Clients", |row| CLIENTS[row]).number();
        });
        assert_eq!(rows[2], "a-long-name\u{2026}     142", "{rows:#?}");
    }

    #[test]
    fn a_cut_name_keeps_the_marks_beside_it() {
        let rows = draw(13, |sheet| {
            sheet
                .column(" Name", |row| {
                    Line::from(vec![
                        "\u{25B8}".into(),
                        NAMES[row].into(),
                        " \u{2191}".into(),
                    ])
                })
                .shrink_to(6);
        });
        assert_eq!(rows[1], "\u{25B8}ap-atrium \u{2191} ", "{rows:#?}");
        assert_eq!(rows[2], "\u{25B8}a-long-na\u{2026} \u{2191}", "{rows:#?}");
    }

    #[test]
    fn optional_columns_come_in_by_rank_and_undrawn_when_there_is_no_room() {
        thread_local!(static DRAWN: Cell<u32> = const { Cell::new(0) });
        let describe = |sheet: &mut Sheet<'static>| {
            sheet.column("Serial", |_| "D5AB233C3E6A").rank(2);
            sheet.column("Name", |row| NAMES[row]);
            sheet
                .column("Address", |_| {
                    DRAWN.set(DRAWN.get() + 1);
                    "10.40.0.15"
                })
                .rank(1);
        };
        let header = |width| draw(width, describe).remove(0);

        let narrow = header(30);
        assert!(!narrow.contains("Address"), "{narrow}");
        assert_eq!(DRAWN.get(), 0, "a column with no room was drawn");

        let middle = header(44);
        assert!(middle.contains("Address"), "{middle}");
        assert!(!middle.contains("Serial"), "{middle}");

        // They keep the place they were given, not their rank's.
        let wide = header(80);
        assert!(wide.starts_with("Serial"), "{wide}");
        assert!(wide.contains("Address"), "{wide}");
    }

    #[test]
    fn columns_of_one_rank_come_in_together() {
        let header = |width| {
            draw(width, |sheet| {
                sheet.column("Name", |row| NAMES[row]);
                sheet.column("TX", |_| "1.2G").rank(1).number();
                sheet.column("RX", |_| "3.4G").rank(1).number();
            })
            .remove(0)
        };
        let one_fits = header(34);
        assert!(!one_fits.contains("TX"), "{one_fits}");
        let both = header(38);
        assert!(both.contains("TX") && both.contains("RX"), "{both}");
    }

    /// A list of names with the cursor on `selected`.
    fn listing(names: &Rows<String>, selected: usize) -> Sheet<'_> {
        let mut sheet = Sheet::new(names.len(), Some(selected));
        sheet.column(" Name", move |row| {
            Line::from(vec![
                marker(row == selected),
                names[row].as_str().to_owned().into(),
            ])
        });
        sheet.column("Row", |row| row.to_string()).number();
        sheet
    }

    fn numbered(count: usize) -> Rows<String> {
        let names: Vec<String> = (0..count).map(|row| format!("client-{row}")).collect();
        names.into()
    }

    #[test]
    fn drawing_the_rows_on_screen_looks_like_drawing_them_all() {
        for count in [0, 1, 2, 3, 12] {
            let rows = numbered(count);
            let (by_window, whole) = (TableScroll::default(), TableScroll::default());
            // Down the list and back up at every height, short ones too.
            let walk: Vec<usize> = (0..count).chain((0..count).rev()).collect();
            for height in (0..=6).chain([14, 2, 0, 5]) {
                for selected in &walk {
                    let mut offsets = (0, 0);
                    let drawn = render_lines(30, height, |frame, area| {
                        let sheet = listing(&rows, *selected);
                        offsets.0 = sheet.draw(frame, area, &by_window, &rows).offset();
                    });
                    let expected = render_lines(30, height, |frame, area| {
                        let table = listing(&rows, *selected).lay_out(area.width).into_table();
                        let state = TableState::new().with_selected(Some(*selected));
                        offsets.1 = whole.render(frame, table, area, &state, count).offset();
                    });
                    assert_eq!(drawn, expected, "row {selected} of {count} in {height}");
                    if height > 1 {
                        assert_eq!(offsets.0, offsets.1, "row {selected} of {count}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_selected_row_is_on_screen_and_takes_its_click_at_every_height() {
        let rows = numbered(40);
        let scroll = TableScroll::default();
        for selected in [0, 39, 20, 21, 5, 38] {
            // Two rows hold the header and the selected one. With fewer
            // there is no row to show, and the scroll waits for more.
            for height in [0, 1, 2, 3, 4, 10, 1, 0, 3, 2] {
                let hits = RefCell::new(HitMap::default());
                let drawn = render_lines(30, height, |frame, area| {
                    let state = listing(&rows, selected).draw(frame, area, &scroll, &rows);
                    hits.borrow_mut().push_table_rows(area, &state, rows.len());
                });
                let marked = drawn.iter().position(|row| row.starts_with('\u{25B8}'));
                if height < 2 {
                    assert_eq!(marked, None, "{drawn:#?}");
                    continue;
                }
                let at = marked.unwrap_or_else(|| panic!("row {selected} in {height}: {drawn:#?}"));
                assert!(
                    drawn[at].contains(&format!("client-{selected} ")),
                    "{drawn:#?}"
                );
                let click = left_click(3, u16::try_from(at).expect("a row on screen"));
                let hit = hits.borrow().clicked(click);
                assert!(
                    matches!(hit, Some(Click::Row(row)) if row == selected),
                    "row {selected} in {height}: {hit:?}"
                );
            }
        }
    }

    #[test]
    fn a_long_list_is_measured_once_and_its_columns_hold_still() {
        let mut names: Vec<String> = (0..500).map(|row| format!("c{row}")).collect();
        names[400] = "the-widest-name-of-them-all".to_owned();
        let rows = Rows::from(names);
        let scroll = TableScroll::default();
        let drawn = Cell::new(0);
        let frame = |selected: usize| {
            drawn.set(0);
            let lines = render_lines(60, 11, |frame, area| {
                let mut sheet = Sheet::new(rows.len(), Some(selected));
                sheet.column("Name", |row| {
                    drawn.set(drawn.get() + 1);
                    rows[row].clone()
                });
                sheet.column("Row", |row| row.to_string());
                sheet.draw(frame, area, &scroll, &rows);
            });
            lines[0].find("Row").expect("the second column")
        };
        let place = frame(0);
        assert!(place > 27, "sized to a name that is off screen: {place}");
        for selected in [1, 40, 400, 499] {
            assert_eq!(frame(selected), place, "row {selected}");
            assert_eq!(drawn.get(), 10, "only the rows on screen are drawn");
        }
    }

    #[test]
    fn rows_that_change_are_measured_again() {
        let scroll = TableScroll::default();
        let frame = |rows: &Rows<String>| {
            render_lines(60, 4, |frame, area| {
                listing(rows, 0).draw(frame, area, &scroll, rows);
            })
        };
        let place = |lines: &[String]| lines[0].find("Row").expect("the second column");
        let named =
            |names: &[&str]| Rows::from(names.iter().map(|&n| n.to_owned()).collect::<Vec<_>>());

        let all = named(&["ap", "an-access-point-with-a-long-name"]);
        let wide = place(&frame(&all));
        // A filter that leaves the short one gives the width back, and one
        // that lets a longer name in makes room for all of it.
        let short = named(&["ap"]);
        assert!(place(&frame(&short)) < wide);
        let longest = "an-access-point-with-a-very-long-name-indeed";
        let longer = frame(&named(&["ap", longest]));
        assert!(place(&longer) > wide, "{longer:#?}");
        assert!(longer[2].contains(longest), "{longer:#?}");
        assert_eq!(place(&frame(&all)), wide);
    }
}
