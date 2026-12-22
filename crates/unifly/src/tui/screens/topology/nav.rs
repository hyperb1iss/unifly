//! Which device an arrow key moves the cursor to.

use super::layout::{Map, Node};
use super::site::Site;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Direction {
    Left,
    Down,
    Up,
    Right,
}

/// The device a person would expect in `direction` from device `from`, or
/// `None` at the edge of the map.
///
/// Sideways is whatever sits beside it on screen. Up and down follow the
/// tree first: down into its children, up to the sibling above it in a
/// wrapped row or else to its parent. Only where the tree has nothing that
/// way is it the nearest device of the closest family that does.
pub(super) fn neighbor(site: &Site, map: &Map, from: usize, direction: Direction) -> Option<usize> {
    let here = map.nodes.get(from)?;
    match direction {
        Direction::Left | Direction::Right => {
            let gap = |node: &Node| match direction {
                Direction::Left => here.x - node.right(),
                _ => node.x - here.right(),
            };
            (0..map.nodes.len())
                .filter(|index| {
                    let node = &map.nodes[*index];
                    *index != from
                        && gap(node) >= 0
                        && node.y < here.bottom()
                        && here.y < node.bottom()
                })
                .min_by_key(|index| gap(&map.nodes[*index]))
        }
        Direction::Down => {
            let children = site.children(from);
            let first_row = children.iter().map(|child| map.nodes[*child].y).min();
            let below = |index: &usize| map.nodes[*index].y >= here.bottom();
            nearest(
                map,
                from,
                children
                    .iter()
                    .copied()
                    .filter(|child| Some(map.nodes[*child].y) == first_row),
            )
            .or_else(|| {
                site.path_up(from)
                    .into_iter()
                    .skip(1)
                    .find_map(|elder| nearest(map, from, branch(site, elder).filter(below)))
            })
            .or_else(|| nearest(map, from, (0..map.nodes.len()).filter(below)))
        }
        Direction::Up => {
            let above = |index: &usize| map.nodes[*index].bottom() <= here.y;
            let Some((parent, _)) = site.uplink(from) else {
                return nearest(map, from, (0..map.nodes.len()).filter(above));
            };
            let family = branch(site, parent).filter(|index| *index != parent);
            nearest(map, from, family.filter(above)).or(Some(parent))
        }
    }
}

/// Every device in the subtree of `top`, itself included.
fn branch(site: &Site, top: usize) -> impl Iterator<Item = usize> {
    let mut waiting = vec![top];
    std::iter::from_fn(move || {
        let next = waiting.pop()?;
        waiting.extend(site.children(next));
        Some(next)
    })
}

/// The one of `candidates` nearest to device `from`: how far it is out of
/// line across, and twice as much for a row, which is twice a column tall.
fn nearest(map: &Map, from: usize, candidates: impl Iterator<Item = usize>) -> Option<usize> {
    let here = &map.nodes[from];
    let column = map.anchor(from);
    candidates
        .filter(|index| *index != from)
        .min_by_key(|index| {
            let node = &map.nodes[*index];
            let across = (node.x - column).max(column - node.right() + 1).max(0);
            let down = (node.y - here.bottom()).max(here.y - node.bottom()).max(0);
            (across + 2 * down, (map.anchor(*index) - column).abs())
        })
}
