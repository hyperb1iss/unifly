use std::cell::{Cell, RefCell};

use ratatui::layout::Rect;

use super::TopologyScreen;
use super::face::Level;
use super::layout::{self, Map, lay_out};
use super::site::{Found, Site};
use crate::tui::action::Action;
use crate::tui::screens::link::Link;

/// Columns kept clear on each side of the map.
const MARGIN: i32 = 1;

/// The map laid out and scrolled for one frame.
pub(super) struct Scene {
    pub map: Map,
    /// Where the map is drawn.
    pub canvas: Rect,
    /// Where the panel under it is; empty where there is no room for one.
    pub panel: Rect,
    /// The map cell in the canvas's top-left corner.
    pub origin: layout::Cell,
}

impl Scene {
    /// Whether node `index` is wholly on the canvas.
    pub(super) fn shows(&self, index: usize) -> bool {
        let node = &self.map.nodes[index];
        let (left, top) = self.origin;
        node.x >= left
            && node.right() <= left + i32::from(self.canvas.width)
            && node.y >= top
            && node.bottom() <= top + i32::from(self.canvas.height)
    }
}

/// The map cell at the start of a view `view` cells long. A map that fits
/// is centered; one that does not scrolls, a cell past either end at most.
fn axis_origin(size: i32, view: u16, scroll: i32) -> i32 {
    let view = i32::from(view);
    if size <= view {
        (size - view) / 2
    } else {
        scroll.clamp(-MARGIN, size - view + MARGIN)
    }
}

/// The scroll nearest `scroll` that shows `low..high`, with what is around
/// it in view where there is room.
fn reveal(low: i32, high: i32, view: u16, scroll: i32) -> i32 {
    let view = i32::from(view);
    let around = ((view - (high - low)) / 2).clamp(0, 3);
    scroll.max(high + around - view).min(low - around)
}

impl TopologyScreen {
    pub fn new() -> Self {
        Self {
            focused: false,
            site: Site::default(),
            level: None,
            scroll: (0, 0),
            selected: None,
            clients_open: false,
            query: String::new(),
            link: Link::default(),
            area: Cell::new(Rect::new(0, 0, 80, 20)),
            hits: RefCell::default(),
            press: None,
        }
    }

    /// The map as it would be drawn inside `area`.
    pub(super) fn scene(&self, area: Rect) -> Scene {
        let (canvas, panel) = self.split(area);
        let columns = i32::from(canvas.width) - 2 * MARGIN;
        let selected = self.selected_index();
        let at = |level| lay_out(&self.site, level, selected, columns);
        let map = if let Some(level) = self.level {
            at(level)
        } else {
            // Judged with the panel at rest, so opening the client list
            // never changes the level under the cursor.
            let rows = i32::from(area.height - self.panel_rows(area, false));
            let [closer @ .., furthest] = Level::CLOSEST_FIRST;
            closer
                .into_iter()
                .map(at)
                .find(|map| map.width <= columns && map.height <= rows)
                .unwrap_or_else(|| at(furthest))
        };
        let origin = (
            axis_origin(map.width, canvas.width, self.scroll.0),
            axis_origin(map.height, canvas.height, self.scroll.1),
        );
        Scene {
            map,
            canvas,
            panel,
            origin,
        }
    }

    /// The canvas and the panel under it.
    fn split(&self, area: Rect) -> (Rect, Rect) {
        let rows = self.panel_rows(area, self.lists_clients());
        let canvas = Rect {
            height: area.height - rows,
            ..area
        };
        let panel = Rect {
            y: canvas.bottom(),
            height: rows,
            ..area
        };
        (canvas, panel)
    }

    /// The scene as the last frame drew it, with any change since.
    pub(super) fn last_scene(&self) -> Scene {
        self.scene(self.area.get())
    }

    /// Scroll no further than it takes to show the selected device.
    pub(super) fn show_selected(&mut self) {
        let Some(index) = self.selected_index() else {
            return;
        };
        let scene = self.last_scene();
        let node = &scene.map.nodes[index];
        let (left, top) = scene.origin;
        self.scroll = (
            reveal(node.x, node.right(), scene.canvas.width, left),
            reveal(node.y, node.bottom(), scene.canvas.height, top),
        );
    }

    /// Put the cursor on device `index` and bring it into view.
    pub(super) fn select(&mut self, index: usize) {
        self.selected = self.site.devices.get(index).map(|device| device.id.clone());
        self.show_selected();
    }

    /// Whether the panel lists the selected device's clients: on request,
    /// or to show the client a search found on it.
    pub(super) fn lists_clients(&self) -> bool {
        self.selected.is_some()
            && (self.clients_open || self.found().is_some_and(|found| found.by_client))
    }

    /// The search in the form matches are made in.
    pub(super) fn needle(&self) -> Option<String> {
        let query = self.query.trim().to_lowercase();
        (!query.is_empty()).then_some(query)
    }

    /// What the search finds, while there is one.
    pub(super) fn found(&self) -> Option<Found> {
        self.needle().map(|query| self.site.find(&query))
    }

    /// Put the cursor on the first device found, unless it is on one.
    fn select_match(&mut self) {
        let Some(found) = self.found() else {
            return;
        };
        if self
            .selected_index()
            .is_some_and(|index| found.devices.contains(&index))
        {
            self.show_selected();
            return;
        }
        let order = self.last_scene().map.reading_order();
        if let Some(index) = order.iter().find(|index| found.devices.contains(index)) {
            self.select(*index);
        }
    }

    /// Position of the selected device, while it is on the site.
    pub(super) fn selected_index(&self) -> Option<usize> {
        let selected = self.selected.as_ref()?;
        self.site
            .devices
            .iter()
            .position(|device| &device.id == selected)
    }

    pub(super) fn apply_action(&mut self, action: &Action) {
        match action {
            Action::DevicesUpdated(devices) => {
                self.site.set_devices(devices);
                if self.selected_index().is_none() {
                    self.selected = None;
                }
            }
            Action::ClientsUpdated(clients) => self.site.set_clients(clients),
            Action::SearchInput(query) => {
                self.query.clone_from(query);
                self.select_match();
            }
            Action::CloseSearch => self.query.clear(),
            Action::Connecting
            | Action::Connected
            | Action::Reconnecting { .. }
            | Action::Disconnected(_) => self.link.follow(action),
            Action::ControllerChanged => {
                *self = Self {
                    focused: self.focused,
                    area: self.area.clone(),
                    ..Self::new()
                };
            }
            _ => {}
        }
    }
}
