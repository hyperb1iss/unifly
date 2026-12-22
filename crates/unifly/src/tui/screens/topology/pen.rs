//! Drawing on the map: everything is placed at map cells and clipped to
//! the canvas, and links join into one line drawing.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Span;

use super::face::cell_width;
use super::layout::Cell;

/// Writes to the part of the map that shows on the canvas.
pub(super) struct Pen<'a> {
    pub buffer: &'a mut Buffer,
    pub canvas: Rect,
    /// The map cell in the canvas's top-left corner.
    pub origin: Cell,
}

impl Pen<'_> {
    /// Where a map cell is on the terminal, while it is on the canvas.
    fn on_canvas(&self, (x, y): Cell) -> Option<(u16, u16)> {
        let column = u16::try_from(x - self.origin.0).ok()?;
        let row = u16::try_from(y - self.origin.1).ok()?;
        (column < self.canvas.width && row < self.canvas.height)
            .then(|| (self.canvas.x + column, self.canvas.y + row))
    }

    /// The part of a map rectangle on the canvas, in terminal cells.
    pub(super) fn clip(&self, x: i32, y: i32, width: i32, height: i32) -> Rect {
        clip(self.canvas, self.origin, (x, y), (width, height))
    }

    pub(super) fn put(&mut self, at: Cell, symbol: char, style: Style) {
        if let Some(at) = self.on_canvas(at) {
            self.buffer[at].set_char(symbol).set_style(style);
        }
    }

    /// Write `spans` from `at` rightward. A wide character cut by the edge
    /// of the canvas is left out whole.
    pub(super) fn text(&mut self, (mut x, y): Cell, spans: &[Span<'_>]) {
        for span in spans {
            for grapheme in span.styled_graphemes(Style::default()) {
                let width = i32::try_from(cell_width(grapheme.symbol)).unwrap_or(0);
                let (first, last) = (self.on_canvas((x, y)), self.on_canvas((x + width - 1, y)));
                if let (Some(first), Some(last)) = (first, last)
                    && width > 0
                {
                    self.buffer[last].set_char(' ').set_style(grapheme.style);
                    self.buffer[first]
                        .set_symbol(grapheme.symbol)
                        .set_style(grapheme.style);
                }
                x += width;
            }
        }
    }

    /// Whether nothing is drawn from column `from` up to `to` on row `y`.
    pub(super) fn is_blank(&self, from: i32, to: i32, y: i32) -> bool {
        (from..to).all(|x| {
            self.on_canvas((x, y))
                .is_none_or(|at| self.buffer[at].symbol() == " ")
        })
    }
}

/// The part of the map rectangle `size` big at `corner` that shows on
/// `canvas`, in terminal cells.
pub(super) fn clip(canvas: Rect, origin: Cell, corner: Cell, size: (i32, i32)) -> Rect {
    let span = |low: i32, length: i32, limit: u16| {
        let limit = i32::from(limit);
        let (from, to) = (low.clamp(0, limit), (low + length).clamp(0, limit));
        let narrow = |cells: i32| u16::try_from(cells).unwrap_or(0);
        (narrow(from), narrow(to - from))
    };
    let (x, width) = span(corner.0 - origin.0, size.0, canvas.width);
    let (y, height) = span(corner.1 - origin.1, size.1, canvas.height);
    Rect::new(canvas.x + x, canvas.y + y, width, height)
}

/// How heavy the line leaving a cell is each way: up, right, down, and
/// left. 0 is no line, 1 a light one, 2 a heavy one.
pub(super) type Arms = [u8; 4];

/// Every way light and heavy lines join, with [`Arms`] as base 3 digits:
/// the row is `left`, and along it `up` counts ones, `right` threes, and
/// `down` nines. Light corners are round.
const JOINTS: [&str; 3] = [
    " ╵╹╶╰┖╺┕┗╷│╿╭├┞┍┝┡╻╽┃┎┟┠┏┢┣",
    "╴╯┚─┴┸╼┶┺╮┤┦┬┼╀┮┾╄┒┧┨┰╁╂┲╆╊",
    "╸┙┛╾┵┹━┷┻┑┥┩┭┽╃┯┿╇┓┪┫┱╅╉┳╈╋",
];

/// The character that draws `arms`. Only a straight line can be dashed.
pub(super) fn joint(arms: Arms, dashed: bool) -> char {
    if dashed {
        match arms {
            [1, 0, 1, 0] => return '╎',
            [0, 1, 0, 1] => return '╌',
            [2, 0, 2, 0] => return '╏',
            [0, 2, 0, 2] => return '╍',
            _ => {}
        }
    }
    let [up, right, down, left] = arms.map(usize::from);
    JOINTS
        .get(left)
        .and_then(|row| row.chars().nth(up + 3 * right + 9 * down))
        .unwrap_or(' ')
}

/// How a stretch of link is drawn. Where links share a cell the higher
/// rank gives it its color.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Stroke {
    pub style: Style,
    pub dashed: bool,
    pub heavy: bool,
    pub rank: u8,
}

/// The lines through one cell.
#[derive(Debug, Clone, Copy, Default)]
struct Joint {
    arms: Arms,
    solid: bool,
    rank: u8,
    style: Style,
}

/// Links gathered cell by cell, so lines that meet draw one junction
/// instead of the last one drawn.
pub(super) struct Wiring {
    canvas: Rect,
    origin: Cell,
    joints: Vec<Joint>,
}

impl Wiring {
    pub(super) fn new(pen: &Pen<'_>) -> Self {
        let cells = usize::from(pen.canvas.width) * usize::from(pen.canvas.height);
        Self {
            canvas: pen.canvas,
            origin: pen.origin,
            joints: vec![Joint::default(); cells],
        }
    }

    /// Add a straight run between two map cells, both included.
    pub(super) fn run(&mut self, from: Cell, to: Cell, stroke: Stroke) {
        let level = from.1 == to.1;
        let (low, high, before, after, start, length) = if level {
            let (low, high) = (from.0.min(to.0), from.0.max(to.0));
            (low, high, 3, 1, self.origin.0, self.canvas.width)
        } else {
            let (low, high) = (from.1.min(to.1), from.1.max(to.1));
            (low, high, 0, 2, self.origin.1, self.canvas.height)
        };
        let weight = if stroke.heavy { 2 } else { 1 };
        // Only the cells on the canvas: a lane down a large network is far
        // longer than the part that shows.
        for at in low.max(start)..=high.min(start + i32::from(length) - 1) {
            let mut arms = Arms::default();
            if at > low {
                arms[before] = weight;
            }
            if at < high {
                arms[after] = weight;
            }
            let cell = if level { (at, from.1) } else { (from.0, at) };
            self.join(cell, arms, stroke);
        }
    }

    fn join(&mut self, (x, y): Cell, arms: Arms, stroke: Stroke) {
        let (Ok(column), Ok(row)) = (
            u16::try_from(x - self.origin.0),
            u16::try_from(y - self.origin.1),
        ) else {
            return;
        };
        if column >= self.canvas.width || row >= self.canvas.height {
            return;
        }
        let at = usize::from(row) * usize::from(self.canvas.width) + usize::from(column);
        let joint = &mut self.joints[at];
        if joint.arms == Arms::default() || stroke.rank >= joint.rank {
            joint.rank = stroke.rank;
            joint.style = stroke.style;
        }
        for (arm, weight) in joint.arms.iter_mut().zip(arms) {
            *arm = weight.max(*arm);
        }
        joint.solid |= !stroke.dashed;
    }

    /// Draw every cell a link crosses.
    pub(super) fn draw(&self, pen: &mut Pen<'_>) {
        let width = usize::from(self.canvas.width).max(1);
        let cells = |count: usize| u16::try_from(count).unwrap_or(0);
        for (at, each) in self.joints.iter().enumerate() {
            if each.arms != Arms::default() {
                let place = (
                    self.canvas.x + cells(at % width),
                    self.canvas.y + cells(at / width),
                );
                pen.buffer[place]
                    .set_char(joint(each.arms, !each.solid))
                    .set_style(each.style);
            }
        }
    }
}
