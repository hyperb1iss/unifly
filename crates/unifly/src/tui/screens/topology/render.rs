use std::fmt::Write as _;

use crossterm::event::KeyCode;
use ratatui::Frame;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::Style;
use ratatui::text::Span;
use ratatui::widgets::{Block, BorderType, Borders, Paragraph};

use super::face::{Level, cell_width, face, speed_label, state_style};
use super::layout::{Map, STRAYS_HEADING, Wire, cells};
use super::pen::{Arms, Pen, Stroke, Wiring, joint};
use super::site::{LinkKind, trouble};
use super::state::Scene;
use super::{Target, TopologyScreen};
use crate::tui::theme;
use crate::tui::widgets::click::{self, Hint};

/// How the cursor changes a device's drawing.
#[derive(Debug, Clone, Copy)]
struct Look {
    selected: bool,
    /// Whether the way from the selected device to the gateway passes here.
    on_path: bool,
}

impl TopologyScreen {
    pub(super) fn render_screen(&self, frame: &mut Frame, area: Rect) {
        self.hits.borrow_mut().clear();
        let border_style = if self.focused {
            theme::border_focused()
        } else {
            theme::border_default()
        };
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(border_style)
            .title_style(theme::title_style());
        let inner = block.inner(area);
        self.area.set(inner);
        if self.site.devices.is_empty() {
            frame.render_widget(block.title(" Topology (0) "), area);
            let message = self.link.waiting().unwrap_or("No devices on this site yet");
            let row = Rect {
                y: inner.y + inner.height / 2,
                height: inner.height.min(1),
                ..inner
            };
            let message = Span::styled(message, Style::default().fg(theme::text_muted()));
            frame.render_widget(Paragraph::new(message).alignment(Alignment::Center), row);
            return;
        }

        let scene = self.scene(inner);
        frame.render_widget(block.title(self.title(&scene)), area);
        let mut pen = Pen {
            buffer: frame.buffer_mut(),
            canvas: scene.canvas,
            origin: scene.origin,
        };
        self.draw_map(&mut pen, &scene.map);
        for (device, node) in self.site.devices.iter().zip(&scene.map.nodes) {
            let shown = pen.clip(node.x, node.y, node.width, node.height);
            if !shown.is_empty() {
                let target = Target::Device(device.id.clone());
                self.hits.borrow_mut().push(shown, target);
            }
        }
        self.render_panel(frame, scene.panel, border_style);
    }

    /// The title: how many devices, how close the map is and whether it
    /// chose that itself, and how many devices lie off the canvas each way.
    fn title(&self, scene: &Scene) -> String {
        let map = &scene.map;
        let mut title = format!(
            " Topology ({})  \u{00B7}  {}",
            map.nodes.len(),
            map.level.label()
        );
        if self.level.is_none() {
            title.push_str(", fit");
        }
        if let Some(found) = &self.found {
            let _ = write!(title, "  \u{00B7}  \"{}\" ", self.query);
            title.push_str(&found.summary());
        }
        let (left, top) = scene.origin;
        let bottom = top + i32::from(scene.canvas.height);
        let right = left + i32::from(scene.canvas.width);
        let mut beyond = [
            ('\u{2191}', 0),
            ('\u{2193}', 0),
            ('\u{2190}', 0),
            ('\u{2192}', 0),
        ];
        for node in &map.nodes {
            let sides = [
                node.y < top,
                node.bottom() > bottom,
                node.x < left,
                node.right() > right,
            ];
            if let Some(side) = sides.iter().position(|past| *past) {
                beyond[side].1 += 1;
            }
        }
        if beyond.iter().any(|(_, count)| *count > 0) {
            title.push_str("  \u{00B7}  more");
            for (arrow, count) in beyond.iter().filter(|(_, count)| *count > 0) {
                let _ = write!(title, " {arrow}{count}");
            }
        }
        title.push(' ');
        title
    }

    fn draw_map(&self, pen: &mut Pen<'_>, map: &Map) {
        let selected = self.selected_index();
        let path = selected.map_or_else(Vec::new, |index| self.site.path_up(index));

        let found = self.found.as_ref().map(|found| &found.devices);
        let mut wiring = Wiring::new(pen);
        for wire in &map.wires {
            self.add_wire(&mut wiring, wire, path.contains(&wire.child));
        }
        wiring.draw(pen);

        for (index, node) in map.nodes.iter().enumerate() {
            let shown = pen.clip(node.x, node.y, node.width, node.height);
            if shown.is_empty() {
                continue;
            }
            let look = Look {
                selected: selected == Some(index),
                on_path: path.contains(&index),
            };
            self.draw_node(pen, map, index, look);
            if found.is_some_and(|found| !found.contains(&index)) {
                pen.buffer
                    .set_style(shown, Style::default().fg(theme::border_unfocused()));
            }
        }
        // Labels go last, into the gaps the drawing leaves.
        if map.level.boxed() {
            for wire in &map.wires {
                self.label_wire(pen, map, wire);
            }
        }
        if let Some(y) = map.strays_at {
            let quiet = Style::default().fg(theme::text_muted());
            for x in 0..map.width {
                pen.put((x, y), '\u{2508}', quiet);
            }
            let heading = Span::styled(
                format!(" {STRAYS_HEADING} "),
                Style::default().fg(theme::text_secondary()),
            );
            pen.text((2, y), &[heading]);
        }
    }

    /// Add the link into one device. The last stretch shows how that device
    /// is doing; the rest is shared, so it is dashed only when every link
    /// on it is a mesh one and never takes a single device's color. The way
    /// from the selected device up to the gateway is heavy.
    fn add_wire(&self, wiring: &mut Wiring, wire: &Wire, on_path: bool) {
        let mesh = |child: usize| matches!(self.site.uplink(child), Some((_, LinkKind::Mesh)));
        let stroke = |dashed: bool, rank: u8| Stroke {
            style: Style::default().fg(if on_path {
                theme::accent_primary()
            } else if dashed {
                theme::info()
            } else {
                theme::border_unfocused()
            }),
            dashed,
            heavy: on_path,
            rank: if on_path { 2 } else { rank },
        };
        let siblings = self.site.children(wire.parent);
        let shared = stroke(siblings.iter().all(|each| mesh(*each)), 1);
        let mut own = stroke(wire.kind == LinkKind::Mesh, 0);
        let state = state_style(self.site.devices[wire.child].state);
        if !on_path && state.fg == Some(theme::error()) {
            own.style = state;
        }
        let stretches = wire.points.len().saturating_sub(1);
        for (at, ends) in wire.points.windows(2).enumerate() {
            if ends[0] != ends[1] {
                let stroke = if at + 1 == stretches { own } else { shared };
                wiring.run(ends[0], ends[1], stroke);
            }
        }
    }

    fn draw_node(&self, pen: &mut Pen<'_>, map: &Map, index: usize, look: Look) {
        let node = &map.nodes[index];
        let boxed = map.level.boxed();
        // A bare name has no border to turn heavy, so its row lights up.
        let fill = if look.selected && !boxed {
            theme::table_selected()
        } else {
            Style::default()
        };
        for y in node.y..node.bottom() {
            for x in node.x..node.right() {
                pen.put((x, y), ' ', fill);
            }
        }
        let inset = if boxed {
            self.draw_box(pen, map, index, look);
            (2, 1)
        } else {
            (0, 0)
        };
        let rows = face(&self.site, index, map.level, look.selected);
        for (y, row) in (node.y + inset.1..).zip(&rows) {
            pen.text((node.x + inset.0, y), &row.left);
            if let Some(right) = &row.right {
                let x = node.right() - inset.0 - cells(right.width());
                pen.text((x, y), std::slice::from_ref(right));
            }
        }
    }

    fn draw_box(&self, pen: &mut Pen<'_>, map: &Map, index: usize, look: Look) {
        let node = &map.nodes[index];
        let state = self.site.devices[index].state;
        let (weight, style) = if look.selected {
            (2, theme::border_focused())
        } else if trouble(state).is_some() {
            (1, state_style(state))
        } else {
            (1, theme::border_default())
        };
        let link = if look.on_path { 2 } else { 1 };
        // The way down from here is the path when the cursor is below.
        let below = if look.on_path && !look.selected { 2 } else { 1 };
        let mut put = |at, arms: Arms| pen.put(at, joint(arms, false), style);

        let (left, right) = (node.x, node.right() - 1);
        let (top, bottom) = (node.y, node.bottom() - 1);
        for x in left + 1..right {
            put((x, top), [0, weight, 0, weight]);
            put((x, bottom), [0, weight, 0, weight]);
        }
        for y in top + 1..bottom {
            put((left, y), [weight, 0, weight, 0]);
            put((right, y), [weight, 0, weight, 0]);
        }
        put((left, top), [0, weight, weight, 0]);
        put((right, top), [0, 0, weight, weight]);
        put((right, bottom), [weight, 0, 0, weight]);
        put((left, bottom), [weight, weight, 0, 0]);
        let anchor = map.anchor(index);
        // Where the path meets the border it keeps its own color.
        let socket = if look.on_path {
            theme::border_focused()
        } else {
            style
        };
        if self.site.uplink(index).is_some() {
            pen.put(
                (anchor, top),
                joint([link, weight, 0, weight], false),
                socket,
            );
        }
        if !self.site.children(index).is_empty() {
            pen.put(
                (anchor, bottom),
                joint([0, weight, below, weight], false),
                socket,
            );
        }
    }

    /// Say what the link into a device is, on the row above it: the port
    /// it is plugged into on the left, and on the right its speed, that it
    /// is a mesh link, or what is wrong. A label that would touch something
    /// is left out.
    fn label_wire(&self, pen: &mut Pen<'_>, map: &Map, wire: &Wire) {
        let anchor = map.anchor(wire.child);
        let y = map.nodes[wire.child].y - 1;
        let quiet = Style::default().fg(theme::text_muted());
        let state = self.site.devices[wire.child].state;
        let mesh = Span::styled("mesh", Style::default().fg(theme::info()));
        // The compact box has no row to say that its device is in trouble.
        let right = match trouble(state).filter(|_| map.level == Level::Compact) {
            Some(word) => Some(Span::styled(word, state_style(state))),
            None if wire.kind == LinkKind::Mesh => Some(mesh),
            None => self
                .site
                .link_speed(wire.child)
                .map(|mbps| Span::styled(speed_label(mbps), quiet)),
        };
        if let Some(right) = right
            && pen.is_blank(anchor + 1, anchor + 3 + cells(right.width()), y)
        {
            pen.text((anchor + 2, y), &[right]);
        }
        let Some(port) = self.site.uplink_port(wire.child) else {
            return;
        };
        for label in [format!("port {port}"), port.to_string()] {
            let start = anchor - 1 - cells(cell_width(&label));
            if pen.is_blank(start - 1, anchor, y) {
                pen.text((start, y), &[Span::styled(label, quiet)]);
                return;
            }
        }
    }

    /// What the status bar offers: what `Enter` does, the zoom steps there
    /// are, and the panel. Moving the cursor and panning live in the help
    /// overlay.
    pub(super) fn status_hints(&self) -> Vec<(u8, Hint)> {
        if self.site.devices.is_empty() {
            return Vec::new();
        }
        let key = click::char_key;
        // With no cursor yet, `Enter` puts it on the map.
        let enter = if self.selected.is_some() {
            "open"
        } else {
            "select"
        };
        let mut hints = vec![(0, Hint::button("Enter", enter, KeyCode::Enter))];
        let clients = if self.lists_clients() {
            "hide clients"
        } else {
            "clients"
        };
        hints.push((1, Hint::button("c", clients, key('c'))));
        let level = self.last_scene().map.level;
        if level.closer().is_some() {
            hints.push((2, Hint::button("+", "zoom in", key('+'))));
        }
        if level.further().is_some() {
            hints.push((2, Hint::button("-", "zoom out", key('-'))));
        }
        // A map that chose its own zoom has nothing to fit.
        if self.level.is_some() {
            hints.push((3, Hint::button("f", "fit", key('f'))));
        }
        let found = self.found.as_ref();
        if found.is_some_and(|found| found.devices.len() > 1) {
            hints.push((1, Hint::button("]", "next match", key(']'))));
        }
        if self.next_trouble().is_some() {
            hints.push((4, Hint::button("!", "next problem", key('!'))));
        }
        hints
    }
}
