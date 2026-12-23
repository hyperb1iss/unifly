//! Where each panel sits at a given size, and who gets the spare rows.
//!
//! A wide terminal puts measurements on the left (traffic, status, lists)
//! and what they mean on the right (attention, events). A middling one
//! keeps the chart and attention side by side over full-width bands, and a
//! narrow one stacks them. Rows go first to what every panel must have,
//! then to content still cut off, and only then to the panels that can use
//! any number of them.

use ratatui::layout::{Constraint, Layout, Rect};

use super::focus::Panel;

/// Columns from which attention and events get a side of their own.
const RAIL_FROM: u16 = 150;
/// Columns from which attention fits beside the chart.
const PAIRED_FROM: u16 = 110;
/// Rows under which the events panel becomes one unframed line.
const COMPACT_BELOW: u16 = 26;
/// Rows a panel's frame takes.
const FRAME: u16 = 2;
/// Fewest rows a list is drawn in: a header, two entries, and a frame.
const LIST_MIN: u16 = 5;
/// Most client rows that claim space other panels could fill. The ranking
/// has no natural end, so past this it takes only rows left over.
const CLIENT_ROWS: u16 = 12;
/// How the chart and attention share a row, and the two sides of a wide
/// terminal the screen.
const CHART_AND_ATTENTION: [u16; 2] = [3, 2];
/// Fewest rows in which networks and access points share a column. Under
/// it the access points keep the column.
const SHARED_COLUMN_FROM: u16 = 2 * LIST_MIN + 1;

/// How many lines each panel could fill, without its frame.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Content {
    /// Attention rows with their second lines.
    pub(super) attention: u16,
    pub(super) status: u16,
    pub(super) networks: u16,
    pub(super) access_points: u16,
    pub(super) clients: u16,
}

/// One claim on the rows of a column.
#[derive(Debug, Clone, Copy)]
struct Band {
    /// Rows it is drawn in at the least, frame included.
    min: u16,
    /// Rows its content fills.
    full: u16,
    /// Whether it takes rows no content fills.
    grows: bool,
}

const fn band(min: u16, full: u16) -> Band {
    Band {
        min,
        full,
        grows: false,
    }
}

impl Band {
    const fn growing(mut self) -> Self {
        self.grows = true;
        self
    }
}

/// Split `rows` between `bands`: each one's minimum, then one row at a time
/// to every band whose content is still cut, then what is left to the
/// bands that grow.
fn allot(rows: u16, bands: &[Band]) -> Vec<u16> {
    let mut rest = rows;
    let mut heights: Vec<u16> = bands
        .iter()
        .map(|band| {
            let height = band.min.min(rest);
            rest -= height;
            height
        })
        .collect();
    for wants in [
        |band: &Band, height: u16| height < band.full,
        |band: &Band, _| band.grows,
    ] {
        loop {
            let before = rest;
            for (band, height) in bands.iter().zip(&mut heights) {
                if rest > 0 && wants(band, *height) {
                    *height += 1;
                    rest -= 1;
                }
            }
            if rest == before {
                break;
            }
        }
    }
    heights
}

fn stack(area: Rect, bands: &[Band]) -> Vec<Rect> {
    let mut y = area.y;
    allot(area.height, bands)
        .into_iter()
        .map(|height| {
            let row = Rect { y, height, ..area };
            y += height;
            row
        })
        .collect()
}

fn columns<const N: usize>(area: Rect, shares: [u16; N]) -> [Rect; N] {
    Layout::horizontal(shares.map(Constraint::Fill)).areas(area)
}

/// Columns inside the attention panel's frame on a screen `width` wide.
pub(super) fn attention_width(width: u16) -> u16 {
    let area = Rect::new(0, 0, width, 1);
    let panel = if width >= PAIRED_FROM {
        columns(area, CHART_AND_ATTENTION)[1]
    } else {
        area
    };
    panel.width.saturating_sub(FRAME)
}

/// Place every panel this size has room for, in reading order. One left
/// without a row or a column is not placed, so nothing can focus it.
pub(super) fn place(area: Rect, content: &Content) -> Vec<(Panel, Rect)> {
    let mut placed = if area.width >= RAIL_FROM {
        rail(area, content)
    } else {
        bands(area, content)
    };
    placed.retain(|(_, area)| !area.is_empty());
    placed
}

/// So many tenths of `rows`, for up to ten.
const fn tenths(rows: u16, tenths: u16) -> u16 {
    rows / 10 * tenths + rows % 10 * tenths / 10
}

/// Access points over networks in one column, and top clients beside them.
fn lists(area: Rect, content: &Content, placed: &mut Vec<(Panel, Rect)>, with_networks: bool) {
    let [left, right] = columns(area, [1, 1]);
    if with_networks && area.height >= SHARED_COLUMN_FROM {
        let rows = stack(
            left,
            &[
                band(LIST_MIN, content.access_points + FRAME).growing(),
                band(LIST_MIN, content.networks + FRAME),
            ],
        );
        placed.push((Panel::Wifi, rows[0]));
        placed.push((Panel::Networks, rows[1]));
    } else {
        placed.push((Panel::Wifi, left));
    }
    placed.push((Panel::TopClients, right));
}

/// Rows the lists could fill with networks under the access points.
fn list_rows(content: &Content, with_networks: bool) -> u16 {
    let clients = content.clients.min(CLIENT_ROWS) + FRAME;
    let access_points = (content.access_points + FRAME).max(LIST_MIN);
    if with_networks {
        let column = access_points + (content.networks + FRAME).max(LIST_MIN);
        column.max(clients).max(SHARED_COLUMN_FROM)
    } else {
        access_points.max(clients)
    }
}

fn rail(area: Rect, content: &Content) -> Vec<(Panel, Rect)> {
    let [main, side] = columns(area, CHART_AND_ATTENTION);
    let status = content.status + FRAME;
    let lists_full = list_rows(content, true);
    // The chart is the focal point, but not at the price of a list's rows.
    let chart = main
        .height
        .saturating_sub(status + lists_full)
        .clamp(tenths(main.height, 3), tenths(main.height, 4));
    let main = stack(
        main,
        &[
            band(6, chart).growing(),
            band(6, status),
            band(LIST_MIN, lists_full).growing(),
        ],
    );
    let side = stack(
        side,
        &[
            band(3, (content.attention + FRAME).min(tenths(side.height, 6))),
            band(4, side.height).growing(),
        ],
    );
    let [gateway, health] = columns(main[1], [1, 1]);
    let mut placed = vec![
        (Panel::Traffic, main[0]),
        (Panel::Attention, side[0]),
        (Panel::Gateway, gateway),
        (Panel::Health, health),
    ];
    lists(main[2], content, &mut placed, true);
    placed.push((Panel::Events, side[1]));
    placed
}

fn bands(area: Rect, content: &Content) -> Vec<(Panel, Rect)> {
    let paired = area.width >= PAIRED_FROM;
    let attention = content.attention + FRAME;
    let events = if area.height < COMPACT_BELOW {
        band(1, 1)
    } else {
        band(4, 6).growing()
    };
    let chart = tenths(area.height, 3);
    let list = band(LIST_MIN, list_rows(content, !paired));
    let mut placed = Vec::new();
    if paired {
        let rows = stack(
            area,
            &[
                band(7, chart.max(attention.min(area.height / 3))).growing(),
                band(6, content.status.max(content.networks) + FRAME),
                list,
                events,
            ],
        );
        let [traffic, attention] = columns(rows[0], CHART_AND_ATTENTION);
        let [gateway, health, networks] = columns(rows[1], [1, 1, 1]);
        placed.extend([
            (Panel::Traffic, traffic),
            (Panel::Attention, attention),
            (Panel::Gateway, gateway),
            (Panel::Health, health),
            (Panel::Networks, networks),
        ]);
        lists(rows[2], content, &mut placed, false);
        placed.push((Panel::Events, rows[3]));
    } else {
        let rows = stack(
            area,
            &[
                band(5, chart).growing(),
                band(attention.min(5), attention.min(area.height / 3)),
                band(6, content.status + FRAME),
                list,
                events,
            ],
        );
        let [gateway, health] = columns(rows[2], [1, 1]);
        placed.extend([
            (Panel::Traffic, rows[0]),
            (Panel::Attention, rows[1]),
            (Panel::Gateway, gateway),
            (Panel::Health, health),
        ]);
        lists(rows[3], content, &mut placed, true);
        placed.push((Panel::Events, rows[4]));
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUSY: Content = Content {
        attention: 10,
        status: 8,
        networks: 7,
        access_points: 10,
        clients: 140,
    };

    fn at(placed: &[(Panel, Rect)], panel: Panel) -> Rect {
        placed
            .iter()
            .find(|(placed, _)| *placed == panel)
            .map(|(_, area)| *area)
            .unwrap_or_default()
    }

    #[test]
    fn panels_tile_every_size_without_gaps_or_overlap() {
        for content in [BUSY, Content::default()] {
            for width in [40, 80, 109, 110, 149, 150, 185, 300] {
                for height in [22, 25, 26, 34, 50, 90] {
                    let area = Rect::new(0, 1, width, height);
                    let placed = place(area, &content);
                    let covered: u32 = placed.iter().map(|(_, area)| area.area()).sum();
                    assert_eq!(covered, area.area(), "{width}x{height}: {placed:?}");
                    for (index, (panel, one)) in placed.iter().enumerate() {
                        assert!(!one.is_empty(), "{width}x{height}: {panel:?} has no room");
                        for (other, two) in &placed[index + 1..] {
                            assert!(
                                !one.intersects(*two),
                                "{width}x{height}: {panel:?} over {other:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_smallest_terminal_shows_three_problems_and_the_newest_event() {
        let placed = place(Rect::new(0, 0, 80, 22), &BUSY);
        assert_eq!(at(&placed, Panel::Attention).height, 5);
        assert_eq!(at(&placed, Panel::Events).height, 1);
        assert_eq!(at(&placed, Panel::Networks), Rect::default(), "no room");
    }

    #[test]
    fn a_small_site_still_gets_its_networks_panel_where_there_are_rows_for_it() {
        let small = Content {
            networks: 2,
            access_points: 2,
            clients: 1,
            ..BUSY
        };
        for (width, height) in [(80, 50), (120, 34), (185, 50)] {
            let placed = place(Rect::new(0, 0, width, height), &small);
            assert!(at(&placed, Panel::Networks).height >= 5, "{width}x{height}");
        }
    }

    #[test]
    fn a_quiet_site_hands_attentions_rows_to_the_other_panels() {
        let area = Rect::new(0, 0, 80, 22);
        let quiet = Content {
            attention: 1,
            ..BUSY
        };
        let (busy, quiet) = (place(area, &BUSY), place(area, &quiet));
        assert_eq!(at(&quiet, Panel::Attention).height, 3);
        let status = |placed: &[(Panel, Rect)]| at(placed, Panel::Health).height;
        assert!(status(&quiet) > status(&busy));
    }

    #[test]
    fn a_wide_terminal_lists_every_access_point_and_network() {
        let placed = place(Rect::new(0, 0, 185, 50), &BUSY);
        assert_eq!(at(&placed, Panel::Wifi).height, BUSY.access_points + FRAME);
        assert_eq!(at(&placed, Panel::Networks).height, BUSY.networks + FRAME);
    }

    #[test]
    fn extra_rows_on_a_wide_terminal_go_to_events_and_the_client_ranking() {
        let short = place(Rect::new(0, 0, 185, 40), &BUSY);
        let tall = place(Rect::new(0, 0, 185, 60), &BUSY);
        for panel in [Panel::Events, Panel::TopClients, Panel::Traffic] {
            assert!(
                at(&tall, panel).height > at(&short, panel).height,
                "{panel:?}"
            );
        }
        for panel in [Panel::Gateway, Panel::Attention] {
            assert_eq!(
                at(&tall, panel).height,
                at(&short, panel).height,
                "{panel:?} has nothing to put in them"
            );
        }
    }
}
