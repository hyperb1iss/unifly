//! The boxes the App opens over a screen: the confirm dialog, the
//! one-line prompt, About, and the help overlay.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::App;
use super::focus::{Confirm, Prompt};
use crate::tui::theme;
use crate::tui::widgets::click::{self, Click, Hint, HitMap};
use crate::tui::widgets::modal::{Modal, centered};
use crate::tui::widgets::wrap::wrap;

/// Columns of the dialogs that ask something.
const DIALOG_WIDTH: u16 = 66;
/// Columns a box spends on its borders and the margins inside them.
const FRAME_WIDTH: u16 = 4;
/// Rows a dialog spends around its text: both borders, and a blank row
/// above and below.
const DIALOG_ROWS: usize = 4;

/// Rows of a box holding `text` rows and `around` them.
fn rows(text: usize, around: usize) -> u16 {
    u16::try_from(text + around).unwrap_or(u16::MAX)
}

/// The room for text one row down from the top border.
fn below_the_title(inner: Rect) -> Rect {
    Rect {
        y: inner.y.saturating_add(1),
        height: inner.height.saturating_sub(1),
        ..inner
    }
}

fn styled(lines: Vec<String>, style: Style) -> impl Iterator<Item = Line<'static>> {
    lines
        .into_iter()
        .map(move |line| Line::from(Span::styled(line, style)))
}

/// Where a dialog of `text` rows goes, and how many of them it shows:
/// between the bars where it fits whole, and over the whole frame where it
/// needs the rows.
fn dialog_place((area, content): (Rect, Rect), text: usize) -> (Rect, usize) {
    let height = |within: Rect| centered(within, (DIALOG_WIDTH, rows(text, DIALOG_ROWS))).height;
    let within = if height(content) < rows(text, DIALOG_ROWS) {
        area
    } else {
        content
    };
    let room = usize::from(height(within).saturating_sub(2));
    (within, room.min(text))
}

/// The room for `text` rows of a dialog. The blank row under the title goes
/// when the text needs it.
fn dialog_text(inner: Rect, text: usize) -> Rect {
    if usize::from(inner.height) > text {
        below_the_title(inner)
    } else {
        inner
    }
}

impl Confirm {
    /// The confirm dialog, sized to its text: the question, what saying
    /// yes costs, and the two answers. One that needs more rows than the
    /// frame has scrolls, never past a row it has not shown, and offers yes
    /// once the last one has been on screen.
    pub(super) fn render(
        &mut self,
        frame: &mut Frame,
        place: (Rect, Rect),
        scroll: &mut usize,
        hits: &mut HitMap<Click>,
    ) {
        let width = dialog_width(place.1).saturating_sub(FRAME_WIDTH);
        let question = Style::default()
            .fg(theme::text_primary())
            .add_modifier(Modifier::BOLD);
        let mut text: Vec<Line> =
            styled(wrap(&self.request.prompt, usize::from(width)), question).collect();
        if let Some(detail) = &self.request.detail {
            let cost = Style::default().fg(theme::text_secondary());
            text.extend(styled(wrap(detail, usize::from(width)), cost));
        }
        let (within, mut room) = dialog_place(place, text.len());
        // A box too narrow for a character shows none of it.
        if text.iter().any(|line| line.width() > usize::from(width)) {
            room = 0;
        }

        self.rows = text.len();
        if self.width != width {
            self.width = width;
            self.seen = 0;
        }
        let first = (*scroll).min(self.seen).min(self.rows - room);
        *scroll = first;
        self.seen = self.seen.max(first + room);

        let mut keys = vec![Hint::button("n", "cancel", click::char_key('n'))];
        if self.read() {
            keys.insert(0, Hint::button("y", "confirm", click::char_key('y')));
            if room < self.rows {
                keys.push(Hint::info("\u{2191}/\u{2193}", "scroll"));
            }
        } else if room > 0 {
            keys.insert(0, Hint::button("\u{2193}", "read on", KeyCode::Down));
        }
        let title = if room > 0 {
            "Confirm"
        } else {
            "Enlarge the terminal to confirm"
        };
        let size = (DIALOG_WIDTH, rows(self.rows, DIALOG_ROWS));
        let inner = Modal::new(title)
            .border(theme::warning())
            .footer(&keys)
            .draw(frame, within, size, hits);
        let first = u16::try_from(first).unwrap_or(u16::MAX);
        frame.render_widget(
            Paragraph::new(text).scroll((first, 0)),
            dialog_text(inner, self.rows),
        );
    }
}

impl Prompt {
    /// The one-line prompt: what is asked, the field, guidance, and the
    /// two ways out. Where not all of that fits, the field stays.
    pub(super) fn render(
        &mut self,
        frame: &mut Frame,
        place: (Rect, Rect),
        hits: &mut HitMap<Click>,
    ) {
        let text_width = usize::from(dialog_width(place.1).saturating_sub(FRAME_WIDTH));
        let mut field = vec![Span::styled("\u{203A} ", theme::key_hint_key())];
        field.extend(self.input.spans(
            text_width.saturating_sub(2),
            true,
            (self.request.secret && !self.revealed).then_some('\u{25CF}'),
            Style::default().fg(theme::accent_secondary()),
        ));
        let mut text = vec![
            Line::from(Span::styled(
                self.request.label.clone(),
                Style::default().fg(theme::text_secondary()),
            )),
            Line::from(field),
        ];
        if let Some(hint) = &self.request.hint {
            text.extend(styled(wrap(hint, text_width), theme::key_hint()));
        }

        let mut keys = vec![
            Hint::button("Enter", "save", KeyCode::Enter),
            Hint::button("Esc", "cancel", KeyCode::Esc),
        ];
        if self.request.secret {
            let reveal = KeyEvent::new(KeyCode::Char('t'), KeyModifiers::CONTROL);
            let label = if self.revealed { "hide" } else { "show" };
            keys.push(Hint::button("^t", label, reveal));
        }
        let (within, room) = dialog_place(place, text.len());
        self.drawn = room > 0;
        let size = (DIALOG_WIDTH, rows(text.len(), DIALOG_ROWS));
        let inner = Modal::new(&self.request.title)
            .footer(&keys)
            .draw(frame, within, size, hits);
        let place = dialog_text(inner, text.len());
        if room == 1 {
            text.remove(0);
        }
        frame.render_widget(Paragraph::new(text), place);
    }
}

impl App {
    /// Move an overlay that is longer than its box. The next frame stops
    /// it at the end.
    pub(super) fn scroll_overlay(&mut self, by: isize) {
        self.overlay_scroll = self.overlay_scroll.saturating_add_signed(by);
    }

    /// Take a key that scrolls an overlay. Returns whether it was one.
    pub(super) fn overlay_scroll_key(&mut self, key: KeyEvent) -> bool {
        match (key.code, key.modifiers == KeyModifiers::CONTROL) {
            (KeyCode::Down | KeyCode::Char('j'), false) => self.scroll_overlay(1),
            (KeyCode::Up | KeyCode::Char('k'), false) => self.scroll_overlay(-1),
            (KeyCode::PageDown, _) | (KeyCode::Char('d'), true) => self.scroll_overlay(10),
            (KeyCode::PageUp, _) | (KeyCode::Char('u'), true) => self.scroll_overlay(-10),
            (KeyCode::Home | KeyCode::Char('g'), false) => self.overlay_scroll = 0,
            (KeyCode::End | KeyCode::Char('G'), false) => self.overlay_scroll = usize::MAX,
            _ => return false,
        }
        true
    }

    pub(super) fn render_about_overlay(frame: &mut Frame, area: Rect, hits: &mut HitMap<Click>) {
        let text = about_text();
        let inner = Modal::new("About")
            .footer(&[
                Hint::button("d", "donate", click::char_key('d')),
                Hint::button("g", "GitHub", click::char_key('g')),
                Hint::button("Esc", "close", KeyCode::Esc),
            ])
            .draw(frame, area, (44, rows(text.len(), DIALOG_ROWS)), hits);
        frame.render_widget(Paragraph::new(text).centered(), below_the_title(inner));
    }

    /// The help overlay: the active screen's own keys first, then the keys
    /// that work everywhere, side by side so the whole thing fits a 24-row
    /// terminal. It is centered in `content` where it fits there, and in
    /// the whole `area` where it needs the rows.
    pub(super) fn render_help_overlay(&mut self, frame: &mut Frame, area: Rect, content: Rect) {
        let (heading, screen_keys) = if self.diagnosis.is_some() {
            (
                "Client diagnosis".to_owned(),
                super::diagnosis::HELP.to_vec(),
            )
        } else {
            let keys = self
                .screens
                .get(&self.active_screen)
                .map(|screen| screen.help())
                .unwrap_or_default();
            (format!("{} screen", self.active_screen), keys)
        };
        let global = self.global_keys();

        let width = HELP_WIDTH.min(area.width.saturating_sub(2));
        let column = usize::from(width.saturating_sub(FRAME_WIDTH + HELP_GAP) / 2);
        let left = help_column(&heading, &screen_keys, column);
        let right = help_column("Everywhere", &global, column);
        // A blank row under the title, and none above the footer, which
        // sits on the border itself.
        let wanted = left.len().max(right.len());
        let height = rows(wanted, 3);
        let within = if height <= content.height {
            content
        } else {
            area
        };
        let clipped = height > area.height.saturating_sub(2);
        let mut keys = vec![Hint::button("Esc", "close", KeyCode::Esc)];
        if clipped {
            keys.insert(0, Hint::info("\u{2191}/\u{2193}", "scroll"));
        }
        let inner = below_the_title(Modal::new("Keyboard shortcuts").footer(&keys).draw(
            frame,
            within,
            (width, height),
            &mut self.hits,
        ));
        let first = self.overlay_first_row(wanted, inner.height);
        let half = u16::try_from(column).unwrap_or(u16::MAX);
        for (x, lines) in [(inner.x, left), (inner.x + half + HELP_GAP, right)] {
            let place = Rect {
                x,
                width: half,
                ..inner
            };
            frame.render_widget(
                Paragraph::new(lines).scroll((first, 0)),
                place.intersection(inner),
            );
        }
    }

    /// The first of an overlay's `rows` to draw in `height`, with the
    /// scroll position brought back to the last one that shows anything
    /// new.
    pub(super) fn overlay_first_row(&mut self, rows: usize, height: u16) -> u16 {
        self.overlay_scroll = self
            .overlay_scroll
            .min(rows.saturating_sub(usize::from(height)));
        u16::try_from(self.overlay_scroll).unwrap_or(u16::MAX)
    }

    /// The keys that work everywhere right now, for the help overlay.
    fn global_keys(&self) -> Vec<(&'static str, String)> {
        let owned = |(key, label): (&'static str, &str)| (key, label.to_owned());
        if self.fills_frame() || self.active_screen_captures_input() {
            return FORM_KEYS.iter().copied().map(owned).collect();
        }
        // The diagnosis covers the screen, and gives some keys another use.
        let taken = match self.diagnosis {
            Some(_) => super::diagnosis::TAKEN,
            None => &[],
        };
        GLOBAL_KEYS
            .iter()
            .filter(|(key, _)| !taken.contains(key))
            .filter_map(|row| match *row {
                SEARCH_KEY => self.active_screen_searches().then(|| owned(SEARCH_KEY)),
                COPY_KEY => self.copy_help(),
                row => Some(owned(row)),
            })
            .collect()
    }
}

fn dialog_width(area: Rect) -> u16 {
    DIALOG_WIDTH.min(area.width.saturating_sub(2))
}

fn about_text() -> Vec<Line<'static>> {
    let muted = Style::default().fg(theme::text_muted());
    let text = Style::default().fg(theme::text_secondary());
    vec![
        Line::from(vec![
            Span::styled(
                "unifly",
                Style::default()
                    .fg(theme::accent_primary())
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(concat!("  v", env!("CARGO_PKG_VERSION")), muted),
        ]),
        Line::from(""),
        Line::from(Span::styled("CLI and TUI for managing", text)),
        Line::from(Span::styled("UniFi network controllers", text)),
        Line::from(""),
        Line::from(vec![
            Span::styled("by ", muted),
            Span::styled(
                "Stefanie Jane",
                Style::default().fg(theme::accent_secondary()),
            ),
        ]),
        Line::from(Span::styled("Apache-2.0", muted)),
    ]
}

/// The row for search, shown where it filters something.
const SEARCH_KEY: (&str, &str) = ("/", "Search this screen");
/// The row for copying, worded for what the selection has to copy.
const COPY_KEY: (&str, &str) = ("y  Y", "Copy the selection");

/// Keys that work on every screen. A row that has nothing to work on is
/// left out.
const GLOBAL_KEYS: &[(&str, &str)] = &[
    ("^k", "Jump to anything"),
    ("1-9", "Go to a screen"),
    ("Tab", "Next screen"),
    ("Shift+Tab", "Previous screen"),
    ("Esc", "Close, clear, or back"),
    SEARCH_KEY,
    COPY_KEY,
    ("^r", "Refresh now, or retry"),
    ("n", "Notifications"),
    (",", "Settings"),
    ("a", "About"),
    ("?  F1", "This help"),
    ("q  ^c", "Quit"),
    ("^l", "Redraw"),
    ("Mouse", "Tap tabs, rows, hints"),
    ("Shift+drag", "Select text"),
];

/// Keys that still work while a full-frame form has the keyboard.
const FORM_KEYS: &[(&str, &str)] = &[
    ("F1", "This help"),
    ("^c", "Quit"),
    ("^l", "Redraw"),
    ("Mouse", "Tap fields and hints"),
    ("Shift+drag", "Select text"),
];

/// Columns of the help overlay, and between its two lists.
const HELP_WIDTH: u16 = 78;
const HELP_GAP: u16 = 2;
/// Columns a key takes in the help overlay, with its gap.
const HELP_KEY_WIDTH: usize = 12;

/// One list of the help overlay, `width` columns wide: a heading over its
/// keys. A description longer than the column continues on the next row
/// under itself, so none is cut.
pub(super) fn help_column(
    heading: &str,
    keys: &[(&'static str, impl AsRef<str>)],
    width: usize,
) -> Vec<Line<'static>> {
    let mut lines = vec![Line::from(Span::styled(
        heading.to_owned(),
        Style::default()
            .fg(theme::accent_primary())
            .add_modifier(Modifier::BOLD),
    ))];
    let label_style = Style::default().fg(theme::text_secondary());
    let room = width.saturating_sub(HELP_KEY_WIDTH).max(8);
    for (key, label) in keys {
        let mut key_cell = Some(format!("{key:<HELP_KEY_WIDTH$}"));
        // A key wider than its column gets a row to itself.
        if Span::raw(*key).width() > HELP_KEY_WIDTH {
            lines.push(Line::from(Span::styled(*key, theme::key_hint_key())));
            key_cell = None;
        }
        for part in wrap(label.as_ref(), room) {
            let lead = key_cell
                .take()
                .unwrap_or_else(|| " ".repeat(HELP_KEY_WIDTH));
            lines.push(Line::from(vec![
                Span::styled(lead, theme::key_hint_key()),
                Span::styled(part, label_style),
            ]));
        }
    }
    if keys.is_empty() {
        lines.push(Line::from(Span::styled(
            "Tap a panel to open its screen",
            label_style,
        )));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::app::focus::Overlay;
    use crate::tui::screen::ScreenId;
    use crate::tui::table::render_lines;

    /// Every key in the help can be read on a terminal shorter than the
    /// list, and one step back from the end moves it at once.
    #[test]
    fn help_taller_than_the_terminal_scrolls_to_its_last_key() {
        let mut app = App::new(None, None, false, true);
        app.active_screen = ScreenId::Devices;
        app.open(Overlay::Help);
        let shown = |app: &mut App| render_lines(80, 14, |frame, _| app.render(frame)).join("\n");

        let top = shown(&mut app);
        assert!(top.contains("Jump to anything"), "{top}");
        assert!(!top.contains("Shift+drag"), "{top}");
        assert!(top.contains("scroll"), "{top}");

        app.scroll_overlay(isize::MAX);
        let end = shown(&mut app);
        assert!(end.contains("Shift+drag"), "{end}");
        app.scroll_overlay(-1);
        assert_ne!(shown(&mut app), end);
    }

    /// The keys beside the search field stay put while its text grows.
    #[test]
    fn search_hints_do_not_move_while_typing() {
        let mut app = App::new(None, None, false, true);
        app.active_screen = ScreenId::Devices;
        app.search_active = true;
        let mut column = |text: &str| {
            for ch in text.chars() {
                app.handle_key_event(KeyCode::Char(ch).into()).expect("key");
            }
            render_lines(80, 24, |frame, _| app.render(frame))
                .iter()
                .find_map(|row| row.find("Esc clear"))
                .expect("the search bar names its keys")
        };
        assert_eq!(column(""), column("ap"));
    }
}
