//! A list screen's table, described a column at a time.
//!
//! Each column names its header, how to draw a row's cell, and how it
//! behaves when the width is short or plentiful. The sheet decides which
//! columns show, sizes them to their contents, lines numbers up on the
//! right, and closes a cut cell with an ellipsis, so every table settles
//! those the same way.

use ratatui::layout::Constraint;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Row, Table};

use super::columns::{Column, plan_columns};
use super::header_row;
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

    /// Pick the columns that fit `width`, and size and draw them.
    pub fn lay_out(self, width: u16) -> Laid<'a> {
        let Self {
            rows,
            selected,
            columns,
        } = self;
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
                .map(|at| Drawn::new(&columns[*at], rows))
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

        let shown: Vec<Drawn<'a>> = drawn.into_iter().flatten().collect();
        let plan: Vec<Column> = shown.iter().map(|column| column.plan).collect();
        // The cursor keeps the first column off the left border; a table
        // with a cell to spare keeps the last one off the right.
        let wanted = plan.iter().map(|column| column.want().saturating_add(1));
        let margin = u16::from(wanted.fold(0, u16::saturating_add) <= width);
        let widths = plan_columns(&plan, width - margin);
        let mut body: Vec<Vec<Cell<'a>>> = (0..rows).map(|_| Vec::new()).collect();
        let mut headers = Vec::new();
        for (column, room) in shown.into_iter().zip(&widths) {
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
            .enumerate()
            .map(|(index, cells)| Row::new(cells).style(theme::row_style(selected == Some(index))))
            .collect();
        Laid {
            header: header_row(headers),
            rows,
            widths,
        }
    }
}

/// A column with its cells drawn and its width request known.
struct Drawn<'a> {
    header: String,
    number: bool,
    plan: Column,
    cells: Vec<Line<'a>>,
}

impl<'a> Drawn<'a> {
    fn new(column: &SheetColumn<'a>, rows: usize) -> Self {
        let cells: Vec<Line<'a>> = (0..rows).map(|row| (column.cell)(row)).collect();
        let widest = cells
            .iter()
            .map(line_width)
            .fold(text_width(&column.header), u16::max);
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
    use std::cell::Cell;

    use ratatui::text::Line;

    use super::Sheet;
    use crate::tui::table::render_lines;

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
}
