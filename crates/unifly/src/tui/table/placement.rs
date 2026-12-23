//! Where a detail opens: beside its list on a terminal wide enough for
//! both, and right under it otherwise. Every list screen asks here, so a
//! detail is in the same place on all of them.

use ratatui::layout::Rect;

/// Narrowest area that holds a list and a detail side by side.
const BESIDE_FROM: u16 = 140;

/// Fewest and most columns a detail beside its list takes. Between them it
/// has two fifths of the area.
const BESIDE_COLUMNS: (u16, u16) = (56, 84);

/// Height below which a detail under its list takes the whole area: it
/// needs a few rows more than the list needs two.
const SHARE_FROM: u16 = 11;

/// Rows of a frame with nothing in it.
const EMPTY_FRAME: u16 = 2;

/// Where a list and the detail open on it are drawn. The two never
/// overlap, and either is empty when the area is too short for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DetailPlace {
    pub list: Rect,
    pub detail: Rect,
}

/// Split `area` between a list that has `list_rows` rows to draw, header
/// included, and the detail open on it.
///
/// `wanted` says how many rows the detail wants, frame included, when it
/// is given a width and may take up to so many rows. The detail gets that
/// and no more, so its frame closes under its last line. A list keeps a
/// third of the rows above a detail that would take all of them.
pub fn place_detail(area: Rect, list_rows: u16, wanted: impl Fn(u16, u16) -> u16) -> DetailPlace {
    if area.width >= BESIDE_FROM {
        let (least, most) = BESIDE_COLUMNS;
        let width = (area.width / 5 * 2).clamp(least, most);
        return DetailPlace {
            // A column of air stands in for the frame the list lacks.
            list: Rect {
                width: area.width - width - 1,
                ..area
            },
            detail: Rect {
                x: area.right() - width,
                width,
                height: framed(wanted(width, area.height).min(area.height)),
                ..area
            },
        };
    }

    let share = if area.height < SHARE_FROM {
        0
    } else {
        (area.height / 3).clamp(4, 12).min(list_rows)
    };
    let room = area.height - share;
    let height = framed(wanted(area.width, room).min(room));
    let list = (area.height - height).min(list_rows);
    // A header with no row under it says nothing.
    let list = if list < 2 { 0 } else { list };
    DetailPlace {
        list: Rect {
            height: list,
            ..area
        },
        detail: Rect {
            y: area.y + list,
            height,
            ..area
        },
    }
}

/// `height`, or nothing where the frame would close on nothing.
fn framed(height: u16) -> u16 {
    if height <= EMPTY_FRAME { 0 } else { height }
}

#[cfg(test)]
mod tests {
    use ratatui::layout::Rect;

    use super::{DetailPlace, place_detail};

    fn place(width: u16, height: u16, list_rows: u16, detail: u16) -> DetailPlace {
        let place = place_detail(Rect::new(1, 2, width, height), list_rows, |_, _| detail);
        assert!(
            !place.list.intersects(place.detail),
            "the detail covers the list: {place:?}"
        );
        place
    }

    #[test]
    fn a_wide_terminal_puts_the_detail_beside_a_list_that_keeps_its_rows() {
        for width in [140, 183, 300] {
            let place = place(width, 40, 60, 18);
            assert_eq!(place.list.height, 40, "{width}");
            assert_eq!(place.detail.y, place.list.y, "{width}");
            assert_eq!(place.detail.right(), 1 + width, "{width}");
            assert_eq!(place.detail.height, 18, "{width}");
            // The list keeps what an 80-column terminal gives it.
            assert!(place.list.width >= 78, "{width}: {place:?}");
        }
    }

    #[test]
    fn a_narrower_one_puts_it_right_under_the_last_row() {
        let short_list = place(118, 40, 14, 18);
        assert_eq!(short_list.list.height, 14);
        assert_eq!(short_list.detail.y, short_list.list.bottom());
        assert_eq!(short_list.detail.width, 118);

        // A list longer than the screen gives up the rows the detail needs.
        let long_list = place(118, 40, 200, 18);
        assert_eq!(long_list.list.height, 22);
        assert_eq!(long_list.detail.height, 18);
    }

    #[test]
    fn a_detail_too_tall_for_the_screen_leaves_the_list_its_share() {
        let shared = place(78, 20, 200, 90);
        assert_eq!((shared.list.height, shared.detail.height), (6, 14));
        // Too short to share: the detail has it all.
        let short = place(78, 8, 200, 90);
        assert_eq!((short.list.height, short.detail.height), (0, 8));
    }

    #[test]
    fn the_detail_is_told_the_width_and_the_rows_it_may_have() {
        let asked = std::cell::Cell::new((0, 0));
        let ask = |width, height| {
            place_detail(Rect::new(0, 0, width, height), 100, |width, room| {
                asked.set((width, room));
                10
            });
            asked.get()
        };
        assert_eq!(ask(183, 40), (72, 40));
        assert_eq!(ask(118, 30), (118, 20));
    }
}
