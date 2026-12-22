//! Where every device and every link lands, in whole terminal cells.
//!
//! A tidy tree: a parent sits over its children, and children too many for
//! one row wrap into several, joined by a lane down their left side. No
//! box is squeezed and no two overlap; a tree too tall for the screen
//! scrolls. Boxed levels center a parent over its children. Names line up
//! on their state glyphs, as in a file tree.

use ratatui::text::Span;

use super::face::{FaceRow, Level, face};
use super::site::{LinkKind, Site};

/// Columns between neighboring subtrees.
const SIBLING_GAP: i32 = 2;
/// Columns wrapped rows give up on their left for the lane joining them.
const LANE: i32 = 2;
/// Columns of padding and border around a face in its box.
const BOX_EDGES: i32 = 4;
/// Narrowest box, which leaves room for a port and a speed on either side
/// of the link into it.
const BOX_MIN: i32 = 14;

pub(super) fn cells(count: usize) -> i32 {
    i32::try_from(count).unwrap_or(i32::MAX)
}

/// A cell position on the map: columns across, then rows down.
pub(super) type Cell = (i32, i32);

/// One device on the map.
pub(super) struct Node {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub rows: Vec<FaceRow>,
}

impl Node {
    /// The first row under the node.
    pub(super) fn bottom(&self) -> i32 {
        self.y + self.height
    }

    /// The first column right of the node.
    pub(super) fn right(&self) -> i32 {
        self.x + self.width
    }
}

/// The link into one device: corner to corner from its parent's bottom
/// row to its own top one. The last stretch is the device's own; the ones
/// before it are shared with its siblings.
pub(super) struct Wire {
    pub parent: usize,
    pub child: usize,
    pub kind: LinkKind,
    pub points: Vec<Cell>,
}

/// The whole map at one level.
pub(super) struct Map {
    pub level: Level,
    /// Nodes by position in the device list.
    pub nodes: Vec<Node>,
    pub wires: Vec<Wire>,
    /// The row that heads the devices whose uplink is unknown.
    pub strays_at: Option<i32>,
    pub width: i32,
    pub height: i32,
}

impl Map {
    /// The column a node's links meet it at.
    pub(super) fn anchor(&self, index: usize) -> i32 {
        self.nodes[index].x + anchor_in(self.level, self.nodes[index].width)
    }

    /// Node indices in reading order: top to bottom, then left to right.
    pub(super) fn reading_order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.nodes.len()).collect();
        order.sort_by_key(|index| (self.nodes[*index].y, self.nodes[*index].x));
        order
    }
}

/// Where in a node `width` wide its links meet it: the middle of a box, or
/// the glyph a bare name starts with.
fn anchor_in(level: Level, width: i32) -> i32 {
    if level.boxed() { width / 2 } else { 0 }
}

/// Rows between a parent and its children: the row links run along, and at
/// the boxed levels one more that says what each link is.
fn level_gap(level: Level) -> i32 {
    if level.boxed() { 2 } else { 1 }
}

/// Lay the site out at `level` in at most `columns` columns.
pub(super) fn lay_out(site: &Site, level: Level, selected: Option<usize>, columns: i32) -> Map {
    let nodes = (0..site.devices.len())
        .map(|index| {
            let rows = face(site, index, level, selected == Some(index));
            let text = rows.iter().map(FaceRow::width).max().map_or(0, cells);
            let (width, border) = if level.boxed() {
                ((text + BOX_EDGES).max(BOX_MIN), 2)
            } else {
                (text, 0)
            };
            Node {
                x: 0,
                y: 0,
                width,
                height: cells(rows.len()) + border,
                rows,
            }
        })
        .collect::<Vec<_>>();
    let mut placer = Placer {
        site,
        level,
        blocks: nodes.iter().map(|_| Block::default()).collect(),
        nodes,
        wires: Vec::new(),
    };

    let gateways = placer.measure_siblings(&site.gateways, columns);
    let strays = placer.measure_siblings(&site.strays, columns);
    let width = gateways
        .iter()
        .chain(&strays)
        .map(|row| placer.row_width(row))
        .max()
        .unwrap_or(0);
    let mut bottom = placer.place_forest(&gateways, width, 0);
    let mut strays_at = None;
    if !strays.is_empty() {
        let heading = if bottom == 0 { 0 } else { bottom + 1 };
        strays_at = Some(heading);
        bottom = placer.place_forest(&strays, width, heading + 1);
    }
    Map {
        level,
        wires: placer.wires,
        nodes: placer.nodes,
        strays_at,
        width: if strays_at.is_some() {
            width.max(cells(Span::raw(STRAYS_HEADING).width()))
        } else {
            width
        },
        height: bottom,
    }
}

/// What heads the devices nothing links to the rest.
pub(super) const STRAYS_HEADING: &str = "uplink unknown";

/// A subtree's size, and where its parts sit from its top-left corner.
#[derive(Default)]
struct Block {
    width: i32,
    height: i32,
    /// The parent's column.
    node_x: i32,
    /// The column its rows of children start at, lane included.
    children_x: i32,
    rows: Vec<Vec<usize>>,
}

struct Placer<'a> {
    site: &'a Site,
    level: Level,
    nodes: Vec<Node>,
    blocks: Vec<Block>,
    wires: Vec<Wire>,
}

impl Placer<'_> {
    /// Size `siblings` and their subtrees and split them into rows at most
    /// `limit` wide, keeping their order. Siblings of one kind share a
    /// width, and once they wrap all of them do, so their columns line up
    /// from row to row.
    fn measure_siblings(&mut self, siblings: &[usize], limit: i32) -> Vec<Vec<usize>> {
        let site = self.site;
        for group in siblings.chunk_by(|left, right| {
            site.devices[*left].device_type == site.devices[*right].device_type
        }) {
            self.share_width(group);
        }
        for each in siblings {
            let inner = if site.children(*each).len() > 1 {
                (limit - LANE).max(1)
            } else {
                limit
            };
            let rows = self.measure_siblings(site.children(*each), inner);
            self.blocks[*each].rows = rows;
            self.size_block(*each);
        }
        if self.row_width(siblings) <= limit {
            return if siblings.is_empty() {
                Vec::new()
            } else {
                vec![siblings.to_vec()]
            };
        }
        self.share_width(siblings);
        for each in siblings {
            self.size_block(*each);
        }
        self.pack(siblings, limit)
    }

    fn share_width(&mut self, siblings: &[usize]) {
        let widest = siblings.iter().map(|each| self.nodes[*each].width).max();
        for each in siblings {
            self.nodes[*each].width = widest.unwrap_or(0);
        }
    }

    /// Rows at most `limit` wide. A subtree wider than that gets a row to
    /// itself.
    fn pack(&self, siblings: &[usize], limit: i32) -> Vec<Vec<usize>> {
        let mut rows: Vec<Vec<usize>> = Vec::new();
        let mut used = 0;
        for each in siblings {
            let width = self.blocks[*each].width;
            match rows.last_mut() {
                Some(row) if used + SIBLING_GAP + width <= limit => {
                    used += SIBLING_GAP + width;
                    row.push(*each);
                }
                _ => {
                    used = width;
                    rows.push(vec![*each]);
                }
            }
        }
        rows
    }

    fn row_width(&self, row: &[usize]) -> i32 {
        let widths: i32 = row.iter().map(|each| self.blocks[*each].width).sum();
        widths + SIBLING_GAP * (cells(row.len()) - 1).max(0)
    }

    fn row_height(&self, row: &[usize]) -> i32 {
        row.iter()
            .map(|each| self.blocks[*each].height)
            .max()
            .unwrap_or(0)
    }

    /// Size the block of `index` from its children's, already sized.
    fn size_block(&mut self, index: usize) {
        let own = self.nodes[index].width;
        let rows = std::mem::take(&mut self.blocks[index].rows);
        let lane = if rows.len() > 1 { LANE } else { 0 };
        let (mut node_x, mut children_x) = (0, lane);
        if let Some(first) = rows.first()
            && self.level.boxed()
        {
            // Center the parent over its first row, and where it is the
            // wider of the two, move the row instead.
            let left = self.anchor_in_block(first[0]);
            let last = first[first.len() - 1];
            let right =
                self.row_width(first) - self.blocks[last].width + self.anchor_in_block(last);
            let over = lane + i32::midpoint(left, right) - anchor_in(self.level, own);
            node_x = over.max(0);
            children_x = lane + (-over).max(0);
        }
        let widest = rows.iter().map(|row| self.row_width(row)).max();
        let below: i32 = rows
            .iter()
            .map(|row| level_gap(self.level) + self.row_height(row))
            .sum();
        self.blocks[index] = Block {
            width: (node_x + own).max(widest.map_or(0, |widest| children_x + widest)),
            height: self.nodes[index].height + below,
            node_x,
            children_x,
            rows,
        };
    }

    /// Where the links meet `index`, from the left edge of its block.
    fn anchor_in_block(&self, index: usize) -> i32 {
        self.blocks[index].node_x + anchor_in(self.level, self.nodes[index].width)
    }

    /// Place rows of whole trees from row `top` down, centered in `width`
    /// at the boxed levels. Returns the row under the last one.
    fn place_forest(&mut self, rows: &[Vec<usize>], width: i32, mut top: i32) -> i32 {
        for (index, row) in rows.iter().enumerate() {
            // Rows of bare names need air between them to read as trees.
            if index > 0 && !self.level.boxed() {
                top += 1;
            }
            // Wrapped rows keep one left edge, so their columns line up.
            let widest = rows.iter().map(|row| self.row_width(row)).max();
            let mut x = if self.level.boxed() {
                (width - widest.unwrap_or(0)) / 2
            } else {
                0
            };
            for each in row {
                self.place(*each, x, top);
                x += self.blocks[*each].width + SIBLING_GAP;
            }
            top += self.row_height(row);
        }
        top
    }

    /// Place the subtree of `index` with its block's corner at `(x, y)`.
    fn place(&mut self, index: usize, x: i32, y: i32) {
        self.nodes[index].x = x + self.blocks[index].node_x;
        self.nodes[index].y = y;
        let stem = x + self.anchor_in_block(index);
        let bottom = self.nodes[index].bottom();
        let children_x = x + self.blocks[index].children_x;
        let rows = std::mem::take(&mut self.blocks[index].rows);
        let mut run = bottom;
        for (at, row) in rows.iter().enumerate() {
            let mut left = children_x;
            let top = run + level_gap(self.level);
            for child in row {
                self.place(*child, left, top);
                let drop = left + self.anchor_in_block(*child);
                let mut points = vec![(stem, bottom - 1), (stem, bottom)];
                if at > 0 {
                    let lane = children_x - LANE;
                    points.extend([(lane, bottom), (lane, run)]);
                }
                points.extend([(drop, run), (drop, top)]);
                if let Some((_, kind)) = self.site.uplink(*child) {
                    self.wires.push(Wire {
                        parent: index,
                        child: *child,
                        kind,
                        points,
                    });
                }
                left += self.blocks[*child].width + SIBLING_GAP;
            }
            run = top + self.row_height(row);
        }
    }
}
