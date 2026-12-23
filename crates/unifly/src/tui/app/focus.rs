//! Who has the input: the one thing open over the screen, and whether it
//! was on the terminal when the input was received.
//!
//! What work in the background brings is taken in right before a frame, so
//! between two frames only the user changes anything. A key or a tap that
//! comes while a frame is being drawn waits behind it, and must not land on
//! what that frame brought: it was meant for the one before.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::mem::discriminant;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind};
use ratatui::buffer::Buffer;

use super::App;
use super::navigation::{is_chord, is_ctrl};
use super::palette::{Palette, Target};
use crate::tui::action::{Action, ConfirmRequest, Notification, PromptRequest};
use crate::tui::copy::Copyable;
use crate::tui::screen::ScreenId;
use crate::tui::widgets::line_input::LineInput;
use crate::tui::widgets::theme_picker::ThemePicker;

/// What is open over the screen. There is only ever one, so what is drawn
/// on top is what takes the keys.
pub(super) enum Overlay {
    Confirm(Confirm),
    Prompt(Prompt),
    Help,
    Notices,
    About,
    Palette(Palette),
    Theme(ThemePicker),
}

/// A question whose yes runs something, and how much of it has been on
/// screen.
pub(super) struct Confirm {
    pub(super) request: ConfirmRequest,
    /// Rows the text wraps to at `width` columns, and how many of them,
    /// from the top, a frame has shown.
    pub(super) rows: usize,
    pub(super) seen: usize,
    pub(super) width: u16,
    /// When a frame was complete by which all of it had been on screen.
    pub(super) read_at: Option<Instant>,
}

impl Confirm {
    /// Whether every row has been drawn.
    pub(super) fn whole(&self) -> bool {
        self.rows > 0 && self.seen >= self.rows
    }

    /// Whether all of it could be read by `at`, so that a yes from then
    /// means yes to all of it.
    fn read(&self, at: Instant) -> bool {
        self.read_at.is_some_and(|read| read <= at)
    }
}

/// A question answered with one line of text.
pub(super) struct Prompt {
    pub(super) request: PromptRequest,
    pub(super) input: LineInput,
    /// Whether a masked value is being shown for now.
    pub(super) revealed: bool,
    /// Whether the last frame had room for the field.
    pub(super) drawn: bool,
}

/// Everything that decides where a key or a tap goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct InputOwner {
    screen: ScreenId,
    typing: bool,
    /// What the screen's keys do, where that changes.
    stage: &'static str,
    searching: bool,
    diagnosis: bool,
    /// The overlay, by its place among all that have been opened: one
    /// question is not the next.
    overlay: Option<u64>,
}

/// Where a key goes, and what it acts on there.
#[derive(PartialEq, Eq)]
pub(super) struct Aim {
    owner: InputOwner,
    /// The palette's entry, while it is open.
    entry: Option<Target>,
    /// What names the screen's selected record, also while something open
    /// over the screen hides it: closing that is the user's own move.
    record: Vec<Copyable>,
}

/// What the terminal shows, and since when. Input is about what was on
/// screen when it was received, and a part of the screen counts from the
/// moment the first frame to show it was complete.
#[derive(Default)]
pub(super) struct Shown {
    owner: Option<(InputOwner, Instant)>,
    /// Each row, by a hash of its text.
    rows: Vec<(u64, Instant)>,
    /// The rows of a frame that is not complete yet, and whether what came
    /// from the background for it moved the input or the selection.
    next_rows: Vec<u64>,
    moves_input: bool,
    moves_selection: bool,
    input_moved: Option<Instant>,
    selection_moved: Option<Instant>,
}

impl Shown {
    /// Note the rows of the frame being drawn.
    pub(super) fn drawing(&mut self, frame: &Buffer) {
        let width = usize::from(frame.area.width).max(1);
        self.next_rows = frame
            .content
            .chunks(width)
            .map(|cells| {
                let mut text = DefaultHasher::new();
                for cell in cells {
                    cell.symbol().hash(&mut text);
                }
                text.finish()
            })
            .collect();
    }

    fn complete(&mut self, owner: InputOwner, at: Instant) {
        if self.owner.is_none_or(|(held, _)| held != owner) {
            self.owner = Some((owner, at));
        }
        let before = std::mem::take(&mut self.rows);
        self.rows = std::mem::take(&mut self.next_rows)
            .into_iter()
            .enumerate()
            .map(|(y, text)| match before.get(y) {
                Some((held, since)) if *held == text => (text, *since),
                _ => (text, at),
            })
            .collect();
        if std::mem::take(&mut self.moves_input) {
            self.input_moved = Some(at);
        }
        if std::mem::take(&mut self.moves_selection) {
            self.selection_moved = Some(at);
        }
    }

    /// Whether the row a press at `at` landed on has looked the same since.
    pub(super) fn row_held_since(&self, row: u16, at: Instant) -> bool {
        self.rows
            .get(usize::from(row))
            .is_some_and(|(_, since)| *since <= at)
    }

    /// Whether something in the background has moved the input since `at`.
    pub(super) fn input_moved_since(&self, at: Instant) -> bool {
        self.input_moved.is_some_and(|moved| at < moved)
    }

    /// Whether something in the background has moved the selection since `at`.
    pub(super) fn selection_moved_since(&self, at: Instant) -> bool {
        self.selection_moved.is_some_and(|moved| at < moved)
    }
}

/// How long a held key can take to repeat for the first time, and then
/// between repeats. Both are longer than the usual slowest settings.
const FIRST_REPEAT: Duration = Duration::from_secs(2);
const NEXT_REPEAT: Duration = Duration::from_millis(600);

/// The last key pressed. Most terminals report a key held down as press
/// after press, so only the time between them tells it from a new one.
#[derive(Default)]
pub(super) struct KeyRun {
    last: Option<(KeyCode, Instant)>,
    repeating: bool,
}

impl KeyRun {
    /// Note a key, and say whether it can be the one before it still held
    /// down.
    pub(super) fn press(&mut self, key: KeyEvent, now: Instant) -> bool {
        let limit = if self.repeating {
            NEXT_REPEAT
        } else {
            FIRST_REPEAT
        };
        self.repeating = key.kind == KeyEventKind::Repeat
            || self
                .last
                .is_some_and(|(code, at)| code == key.code && now.duration_since(at) < limit);
        self.last = Some((key.code, now));
        self.repeating
    }
}

impl App {
    fn input_owner(&self) -> InputOwner {
        InputOwner {
            screen: self.active_screen,
            typing: self.active_screen_captures_input(),
            stage: self
                .screens
                .get(&self.active_screen)
                .map_or("", |screen| screen.stage()),
            searching: self.search_active,
            diagnosis: self.diagnosis.is_some(),
            overlay: self.overlay.as_ref().map(|_| self.opened),
        }
    }

    pub(super) fn aim(&self) -> Aim {
        let entry = match &self.overlay {
            Some(Overlay::Palette(palette)) => palette.chosen(),
            _ => None,
        };
        Aim {
            owner: self.input_owner(),
            entry,
            record: self.copyable(),
        }
    }

    /// Note what the background results for the next frame did to `before`.
    pub(super) fn note_moved(&mut self, before: &Aim) {
        let now = self.aim();
        self.shown.moves_input |= now.owner != before.owner;
        self.shown.moves_selection |= now.entry != before.entry || now.record != before.record;
        self.needs_redraw |= now != *before;
    }

    /// The terminal has all of the last frame, as of `at`.
    pub(super) fn frame_complete(&mut self, at: Instant) {
        self.shown.complete(self.input_owner(), at);
        if let Some(Overlay::Confirm(confirm)) = &mut self.overlay
            && confirm.whole()
        {
            confirm.read_at.get_or_insert(at);
        }
    }

    /// Whether what has the input now was on screen at `at`.
    pub(super) fn aimed(&self, at: Instant) -> bool {
        self.shown
            .owner
            .is_some_and(|(owner, since)| owner == self.input_owner() && since <= at)
    }

    /// Whether something in the background came between a key received at
    /// `at` and what it was meant for. The user's own moves never do: a
    /// typed or held key can be ahead of the frame.
    pub(super) fn overtaken(&self, key: KeyEvent, at: Instant) -> bool {
        // Only Enter acts on the palette's entry, and nothing typed into a
        // field or given to an overlay acts on the record behind it.
        let selects = match self.overlay {
            Some(Overlay::Palette(_)) => key.code == KeyCode::Enter,
            Some(_) => false,
            None => !self.search_active && !self.active_screen_captures_input(),
        };
        !is_ctrl(key, 'c')
            && (self.shown.input_moved_since(at)
                || (selects && self.shown.selection_moved_since(at)))
    }

    /// Whether a dialog, search bar, or overlay is open over the screen
    /// and takes the keys.
    pub(super) fn overlay_open(&self) -> bool {
        self.overlay.is_some() || self.search_active
    }

    /// Whether something other than the screen has the keys. A question
    /// that comes back late from background work must not open then: it
    /// would take what is typed there as its answer.
    pub(super) fn keys_held(&self) -> bool {
        self.overlay_open() || self.diagnosis.is_some()
    }

    /// Open `overlay` in place of whatever is open. Only a question keeps
    /// its place, because it has to be answered.
    pub(super) fn open(&mut self, overlay: Overlay) {
        if matches!(self.overlay, Some(Overlay::Confirm(_) | Overlay::Prompt(_))) {
            return;
        }
        self.overlay = Some(overlay);
        self.opened += 1;
        self.overlay_scroll = 0;
    }

    /// Open `overlay`, or close it when it is what is open.
    pub(super) fn toggle(&mut self, overlay: Overlay) {
        let open = self
            .overlay
            .as_ref()
            .is_some_and(|held| discriminant(held) == discriminant(&overlay));
        if open {
            self.overlay = None;
        } else {
            self.open(overlay);
        }
    }

    /// Open a question, unless something else has the keyboard: it must
    /// neither replace what is being read nor take what is being typed.
    fn ask(&mut self, question: Overlay, named: &str) {
        if self.keys_held() {
            self.show_notification(Notification::warning(format!(
                "Not asked while something else was open: {named} Press the key again."
            )));
            return;
        }
        self.open(question);
    }

    pub(super) fn open_confirm(&mut self, request: &ConfirmRequest) {
        let request = ConfirmRequest {
            prompt: self.shown_message(&request.prompt),
            detail: request
                .detail
                .as_deref()
                .map(|detail| self.shown_message(detail)),
            action: request.action.clone(),
        };
        let named = request.prompt.clone();
        self.ask(
            Overlay::Confirm(Confirm {
                request,
                rows: 0,
                seen: 0,
                width: 0,
                read_at: None,
            }),
            &named,
        );
    }

    pub(super) fn open_prompt(&mut self, request: &PromptRequest) {
        let request = PromptRequest {
            title: self.shown_message(&request.title),
            ..request.clone()
        };
        let named = format!("{}.", request.title);
        self.ask(
            Overlay::Prompt(Prompt {
                input: LineInput::new(request.initial.clone()),
                request,
                revealed: false,
                drawn: false,
            }),
            &named,
        );
    }

    /// Keys while a confirmation is open. Yes needs the whole question to
    /// have been on screen, and a press of its own: a key still down from
    /// before the question is not an answer.
    pub(super) fn handle_confirm_key(
        &mut self,
        key: KeyEvent,
        held: bool,
        at: Instant,
    ) -> Option<Action> {
        let current = self.aimed(at);
        if self.overlay_scroll_key(key) || is_chord(key) || !current {
            return None;
        }
        let Some(Overlay::Confirm(confirm)) = &self.overlay else {
            return None;
        };
        match key.code {
            KeyCode::Char('y' | 'Y') if confirm.read(at) && !held => {
                let confirmed = (*confirm.request.action).clone();
                self.overlay = None;
                Some(confirmed)
            }
            KeyCode::Char('n' | 'N') | KeyCode::Esc => {
                self.overlay = None;
                None
            }
            _ => None,
        }
    }

    /// Keys while a prompt is open: Enter hands its text to the active
    /// screen, Esc drops it, and everything else edits the line. Typing
    /// may run ahead of the frame, since it is there to be read before
    /// Enter sends it.
    pub(super) fn handle_prompt_key(&mut self, key: KeyEvent, at: Instant) -> Option<Action> {
        let current = self.aimed(at);
        let Some(Overlay::Prompt(prompt)) = &mut self.overlay else {
            return None;
        };
        match key.code {
            KeyCode::Esc if current => self.overlay = None,
            KeyCode::Enter if current && prompt.drawn => {
                // A secret is taken exactly as typed: a passphrase may
                // begin or end with a space.
                let text = if prompt.request.secret {
                    prompt.input.text()
                } else {
                    prompt.input.text().trim()
                };
                let submitted = Action::PromptSubmitted(text.to_owned());
                self.overlay = None;
                return Some(submitted);
            }
            KeyCode::Esc | KeyCode::Enter => {}
            // A masked value typed blind can lock a network out: Ctrl+T
            // shows it, and hides it again.
            KeyCode::Char('t') if is_ctrl(key, 't') => {
                prompt.revealed = prompt.request.secret && !prompt.revealed;
            }
            _ => {
                prompt.input.handle_key(key);
            }
        }
        None
    }
}

#[cfg(test)]
impl App {
    /// The question that is open.
    pub(super) fn asked(&self) -> Option<&ConfirmRequest> {
        match &self.overlay {
            Some(Overlay::Confirm(confirm)) => Some(&confirm.request),
            _ => None,
        }
    }

    pub(super) fn prompted(&self) -> Option<&PromptRequest> {
        match &self.overlay {
            Some(Overlay::Prompt(prompt)) => Some(&prompt.request),
            _ => None,
        }
    }

    /// Answer the question that is open the way a person does: once it is
    /// on screen, with a key of its own.
    pub(super) fn answer(&mut self, answer: char) -> Option<Action> {
        assert!(self.asked().is_some(), "a question is open");
        self.frame(100, 30);
        self.route_key(KeyCode::Char(answer).into(), false, Instant::now())
            .expect("the answer")
    }

    /// Show a whole frame, and return its rows.
    pub(super) fn frame(&mut self, width: u16, height: u16) -> Vec<String> {
        let rows = crate::tui::table::render_lines(width, height, |frame, _| self.render(frame));
        self.frame_complete(Instant::now());
        rows
    }

    /// Take a key pressed now.
    pub(super) fn handle_key_event(
        &mut self,
        key: KeyEvent,
    ) -> color_eyre::eyre::Result<Option<Action>> {
        self.key_received(key, Instant::now())
    }

    pub(super) fn handle_mouse_event(
        &mut self,
        mouse: crossterm::event::MouseEvent,
    ) -> color_eyre::eyre::Result<Option<Action>> {
        self.mouse_received(mouse, Instant::now())
    }

    pub(super) fn handle_paste(&mut self, text: &str) -> Option<Action> {
        self.paste_received(text, Instant::now())
    }
}

#[cfg(test)]
mod tests;
