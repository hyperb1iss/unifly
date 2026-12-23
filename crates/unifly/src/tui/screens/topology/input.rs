use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

use unifly_api::EntityId;

use super::nav::{Direction, neighbor};
use super::site::trouble;
use super::{ClientList, Press, Target, TopologyScreen};
use crate::tui::action::Action;

/// Cells one pan step moves the map, across and down.
const PAN: (i32, i32) = (8, 3);
/// Rows one turn of the wheel scrolls.
const WHEEL: i32 = 3;

impl TopologyScreen {
    pub(super) fn handle_key_input(&mut self, key: KeyEvent) -> Option<Action> {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if self.site.devices.is_empty() {
            return None;
        }
        if key.modifiers.contains(KeyModifiers::SHIFT) {
            match key.code {
                KeyCode::Left => return Some(self.pan(-PAN.0, 0)),
                KeyCode::Down => return Some(self.pan(0, PAN.1)),
                KeyCode::Up => return Some(self.pan(0, -PAN.1)),
                KeyCode::Right => return Some(self.pan(PAN.0, 0)),
                _ => {}
            }
        }
        let page = i32::from(self.last_scene().canvas.height.saturating_sub(2).max(1));
        match key.code {
            KeyCode::Char('d') if ctrl => return Some(self.pan(0, page)),
            KeyCode::Char('u') if ctrl => return Some(self.pan(0, -page)),
            KeyCode::Left | KeyCode::Char('h') => self.step(Direction::Left),
            KeyCode::Down | KeyCode::Char('j') => self.step(Direction::Down),
            KeyCode::Up | KeyCode::Char('k') => self.step(Direction::Up),
            KeyCode::Right | KeyCode::Char('l') => self.step(Direction::Right),
            KeyCode::Char('H') => return Some(self.pan(-PAN.0, 0)),
            KeyCode::Char('J') => return Some(self.pan(0, PAN.1)),
            KeyCode::Char('K') => return Some(self.pan(0, -PAN.1)),
            KeyCode::Char('L') => return Some(self.pan(PAN.0, 0)),
            KeyCode::Char('g') => self.select_in_order(|order, _| order.first().copied()),
            KeyCode::Char('G') => self.select_in_order(|order, _| order.last().copied()),
            KeyCode::Char(']') => self.select_in_order(|order, at| {
                let next = at.map_or(0, |at| (at + 1) % order.len());
                order.get(next).copied()
            }),
            KeyCode::Char('[') => self.select_in_order(|order, at| {
                let last = order.len() - 1;
                let previous = at.map_or(last, |at| at.checked_sub(1).unwrap_or(last));
                order.get(previous).copied()
            }),
            KeyCode::Char('!') => {
                if let Some(index) = self.next_trouble() {
                    self.select(index);
                }
            }
            KeyCode::Char('+' | '=') => self.zoom(true, None),
            KeyCode::Char('-') => self.zoom(false, None),
            KeyCode::Char('f') => {
                self.level = None;
                self.scroll = (0, 0);
                self.show_selected();
            }
            KeyCode::Char('c') => {
                self.clients = if self.lists_clients() {
                    ClientList::Closed
                } else {
                    ClientList::Open
                };
                if self.selected.is_none() {
                    self.select_first_shown();
                }
                self.show_selected();
            }
            KeyCode::Enter => match &self.selected {
                Some(id) => return Some(Action::ShowDevice(id.clone())),
                None => self.select_first_shown(),
            },
            KeyCode::Esc if !self.query.is_empty() => return Some(Action::CloseSearch),
            KeyCode::Esc if self.lists_clients() => self.clients = ClientList::Closed,
            KeyCode::Esc if self.selected.is_some() => self.selected = None,
            _ => return None,
        }
        Some(Action::Invalidate)
    }

    /// Move the map under the canvas by whole cells.
    fn pan(&mut self, columns: i32, rows: i32) -> Action {
        let (left, top) = self.last_scene().origin;
        self.scroll = (left + columns, top + rows);
        Action::Invalidate
    }

    /// Move the cursor to the next device in `direction`. With no cursor
    /// yet, any direction places it.
    fn step(&mut self, direction: Direction) {
        let Some(from) = self.selected_index() else {
            self.select_first_shown();
            return;
        };
        if let Some(next) = neighbor(&self.site, &self.last_scene().map, from, direction) {
            self.select(next);
        }
    }

    /// Put the cursor on the first device that is wholly on screen.
    fn select_first_shown(&mut self) {
        let scene = self.last_scene();
        let order = scene.map.reading_order();
        let first = order.iter().find(|index| scene.shows(**index));
        if let Some(index) = first.or(order.first()) {
            self.select(*index);
        }
    }

    /// Select what `pick` chooses from the devices in reading order, given
    /// where in it the cursor is. A search narrows them to what it found.
    fn select_in_order(&mut self, pick: impl Fn(&[usize], Option<usize>) -> Option<usize>) {
        let mut order = self.last_scene().map.reading_order();
        if let Some(found) = &self.found
            && !found.devices.is_empty()
        {
            order.retain(|index| found.devices.contains(index));
        }
        let at = self
            .selected_index()
            .and_then(|index| order.iter().position(|each| *each == index));
        if let Some(index) = pick(&order, at) {
            self.select(index);
        }
    }

    /// The next device after the cursor, in reading order and around, that
    /// is not simply online.
    pub(super) fn next_trouble(&self) -> Option<usize> {
        let devices = &self.site.devices;
        if devices.iter().all(|device| trouble(device.state).is_none()) {
            return None;
        }
        let order = self.last_scene().map.reading_order();
        let selected = self.selected_index();
        let after = order
            .iter()
            .position(|index| Some(*index) == selected)
            .map_or(0, |at| at + 1);
        order[after..]
            .iter()
            .chain(&order[..after])
            .copied()
            .find(|index| trouble(devices[*index].state).is_some())
    }

    /// Zoom one level closer or further, holding a device where it is on
    /// screen: the one nearest `pointer`, else the selected one while it
    /// shows, else the one nearest the middle.
    fn zoom(&mut self, closer: bool, pointer: Option<(i32, i32)>) {
        let scene = self.last_scene();
        let level = scene.map.level;
        let next = if closer {
            level.closer()
        } else {
            level.further()
        };
        let Some(next) = next else {
            return;
        };
        let (left, top) = scene.origin;
        let selected = self
            .selected_index()
            .filter(|index| pointer.is_none() && scene.shows(*index));
        let (x, y) = pointer.unwrap_or((
            i32::from(scene.canvas.width) / 2,
            i32::from(scene.canvas.height) / 2,
        ));
        let held = selected.or_else(|| {
            (0..scene.map.nodes.len()).min_by_key(|index| {
                let node = &scene.map.nodes[*index];
                let across = (scene.map.anchor(*index) - left - x).abs();
                across + 2 * (node.y + node.height / 2 - top - y).abs()
            })
        });
        self.level = Some(next);
        let Some(held) = held else {
            return;
        };
        let place = |map: &super::layout::Map| {
            let node = &map.nodes[held];
            (map.anchor(held), node.y + node.height / 2)
        };
        let (was, now) = (place(&scene.map), place(&self.last_scene().map));
        self.scroll = (left + now.0 - was.0, top + now.1 - was.1);
        if selected.is_some() {
            self.show_selected();
        }
    }

    /// A tap selects the device under it, and a tap on the selected device
    /// opens it, like `Enter`.
    fn tap(&mut self, id: EntityId) -> Option<Action> {
        // It may have left the site since it was drawn.
        self.site.devices.iter().find(|device| device.id == id)?;
        if self.selected.as_ref() == Some(&id) {
            return Some(Action::ShowDevice(id));
        }
        self.selected = Some(id);
        Some(Action::Invalidate)
    }

    /// Mouse and touch input: a tap picks a device, a drag moves the map
    /// with the pointer, the wheel scrolls it, and with Ctrl the wheel
    /// zooms on the pointer.
    pub(super) fn handle_mouse_input(&mut self, mouse: MouseEvent) -> Option<Action> {
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let device = match self.hits.borrow().clicked(mouse) {
                    Some(Target::Device(id)) => Some(id),
                    Some(Target::Client(id)) => return Some(Action::ShowClient(id)),
                    None => None,
                };
                self.press = Some(Press {
                    at: (mouse.column, mouse.row),
                    device,
                    dragged: false,
                });
                None
            }
            // Only a press that began on the map pans it.
            MouseEventKind::Drag(MouseButton::Left) => {
                let press = self.press.as_mut()?;
                let (column, row) = press.at;
                if (mouse.column, mouse.row) == (column, row) {
                    return None;
                }
                press.at = (mouse.column, mouse.row);
                press.dragged = true;
                // The map follows the pointer, so the view moves the other
                // way.
                Some(self.pan(
                    i32::from(column) - i32::from(mouse.column),
                    i32::from(row) - i32::from(mouse.row),
                ))
            }
            MouseEventKind::Up(MouseButton::Left) => {
                let press = self.press.take()?;
                if press.dragged {
                    return None;
                }
                self.tap(press.device?)
            }
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let up = mouse.kind == MouseEventKind::ScrollUp;
                if self.site.devices.is_empty() {
                    return None;
                }
                if mouse.modifiers.contains(KeyModifiers::CONTROL) {
                    let canvas = self.last_scene().canvas;
                    let pointer = (
                        i32::from(mouse.column) - i32::from(canvas.x),
                        i32::from(mouse.row) - i32::from(canvas.y),
                    );
                    self.zoom(up, Some(pointer));
                    return Some(Action::Invalidate);
                }
                Some(self.pan(0, if up { -WHEEL } else { WHEEL }))
            }
            _ => None,
        }
    }
}
