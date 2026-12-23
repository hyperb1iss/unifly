//! Topology screen: the uplink tree as a map. It picks the closest zoom
//! level that shows the whole site, the cursor walks from device to device,
//! and a panel under the map tells the selected one's story.

mod face;
mod input;
mod layout;
mod nav;
mod panel;
mod pen;
mod render;
mod site;
mod state;
#[cfg(test)]
mod tests;

use std::cell::{Cell, RefCell};

use color_eyre::eyre::Result;
use crossterm::event::{KeyEvent, MouseEvent};
use ratatui::Frame;
use ratatui::layout::Rect;

use unifly_api::EntityId;

use crate::tui::action::Action;
use crate::tui::component::Component;
use crate::tui::copy::Copyable;
use crate::tui::screens::link::Link;
use crate::tui::widgets::click::{Hint, HitMap};

/// What is under the pointer. By ID, so a refresh that reorders the lists
/// cannot turn a tap into one on something else.
#[derive(Debug, Clone)]
enum Target {
    Device(EntityId),
    Client(EntityId),
}

/// A left press that has not been released yet.
#[derive(Debug)]
struct Press {
    /// The cell the pointer last reached.
    at: (u16, u16),
    /// The device the press landed on.
    device: Option<EntityId>,
    /// Whether the pointer moved since, making it a drag and not a tap.
    dragged: bool,
}

/// Whether the panel lists the selected device's clients.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClientList {
    Closed,
    Open,
    /// Opened by a search, to show the client it found.
    ForSearch,
}

pub struct TopologyScreen {
    focused: bool,
    site: site::Site,
    /// The zoom level asked for, or `None` for the closest one that shows
    /// the whole site, which follows the terminal size and the device list.
    level: Option<face::Level>,
    /// The map cell wanted in the canvas's corner. Each frame holds it to
    /// what the map and the canvas allow.
    scroll: layout::Cell,
    /// The device under the cursor.
    selected: Option<EntityId>,
    clients: ClientList,
    /// What to find on the map.
    query: String,
    /// What the query finds, while there is one.
    found: Option<site::Found>,
    link: Link,
    /// The inside of the frame as last drawn, so input works in its cells.
    area: Cell<Rect>,
    /// What the last frame drew where, for clicks.
    hits: RefCell<HitMap<Target>>,
    /// The left press under way, when there is one.
    press: Option<Press>,
}

impl Default for TopologyScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl Component for TopologyScreen {
    fn handle_key_event(&mut self, key: KeyEvent) -> Result<Option<Action>> {
        Ok(self.handle_key_input(key))
    }

    fn handle_mouse_event(&mut self, mouse: MouseEvent) -> Result<Option<Action>> {
        Ok(self.handle_mouse_input(mouse))
    }

    fn update(&mut self, action: &Action) -> Result<Option<Action>> {
        self.apply_action(action);
        Ok(None)
    }

    fn render(&self, frame: &mut Frame, area: Rect) {
        self.render_screen(frame, area);
    }

    fn search_query(&self) -> Option<&str> {
        Some(&self.query)
    }

    fn hints(&self) -> Vec<(u8, Hint)> {
        self.status_hints()
    }

    fn copyable(&self) -> Vec<Copyable> {
        self.selected_index()
            .and_then(|index| self.site.devices.get(index))
            .map(|device| Copyable::device(device))
            .unwrap_or_default()
    }

    fn help(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            (
                "hjkl \u{2190}\u{2193}\u{2191}\u{2192}",
                "Move to that device",
            ),
            ("g/G", "First / last device"),
            ("[ / ]", "Previous / next device"),
            ("!", "Next device in trouble"),
            ("Enter", "Open the device"),
            ("c", "Show its clients"),
            ("+/-", "Zoom in / out"),
            ("f", "Fit the whole map"),
            ("PgUp/PgDn", "Scroll the map"),
            ("HJKL drag", "Pan the map"),
            ("Esc", "Clear the selection"),
        ]
    }

    fn focused(&self) -> bool {
        self.focused
    }

    fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    fn id(&self) -> &'static str {
        "Topo"
    }
}
