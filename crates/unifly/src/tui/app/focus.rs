//! Who has the input: the one thing open over the screen, and whether the
//! frame on the terminal shows it yet.
//!
//! Work in the background can open a question between two frames. A key
//! or a tap that was meant for what was on screen must not land on it, so
//! input is held against the owner the last frame was drawn for.

use std::mem::discriminant;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind};

use super::App;
use super::navigation::{is_chord, is_ctrl};
use super::palette::Palette;
use crate::tui::action::{Action, ConfirmRequest, Notification, PromptRequest};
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
}

impl Confirm {
    /// Whether all of it could be read, so that yes means yes to all of it.
    pub(super) fn read(&self) -> bool {
        self.rows > 0 && self.seen >= self.rows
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
    searching: bool,
    diagnosis: bool,
    /// The overlay, by its place among all that have been opened: one
    /// question is not the next.
    overlay: Option<u64>,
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
            searching: self.search_active,
            diagnosis: self.diagnosis.is_some(),
            overlay: self.overlay.as_ref().map(|_| self.opened),
        }
    }

    pub(super) fn frame_drawn(&mut self) {
        self.drawn_for = Some(self.input_owner());
    }

    /// Whether the last frame was drawn for what has the input now.
    pub(super) fn frame_is_current(&self) -> bool {
        self.drawn_for == Some(self.input_owner())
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
            prompt: self.shown_text(&request.prompt),
            detail: request
                .detail
                .as_deref()
                .map(|detail| self.shown_text(detail)),
            action: request.action.clone(),
        };
        let named = request.prompt.clone();
        self.ask(
            Overlay::Confirm(Confirm {
                request,
                rows: 0,
                seen: 0,
                width: 0,
            }),
            &named,
        );
    }

    pub(super) fn open_prompt(&mut self, request: &PromptRequest) {
        let request = PromptRequest {
            title: self.shown_text(&request.title),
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
    pub(super) fn handle_confirm_key(&mut self, key: KeyEvent, held: bool) -> Option<Action> {
        let current = self.frame_is_current();
        if self.overlay_scroll_key(key) || is_chord(key) || !current {
            return None;
        }
        let Some(Overlay::Confirm(confirm)) = &self.overlay else {
            return None;
        };
        match key.code {
            KeyCode::Char('y' | 'Y') if confirm.read() && !held => {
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
    pub(super) fn handle_prompt_key(&mut self, key: KeyEvent) -> Option<Action> {
        let current = self.frame_is_current();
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
        crate::tui::table::render_lines(100, 30, |frame, _| self.render(frame));
        self.route_key(KeyCode::Char(answer).into(), false)
            .expect("the answer")
    }
}

#[cfg(test)]
mod tests;
