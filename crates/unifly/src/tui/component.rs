//! Component trait — the building block for every UI element.

use color_eyre::eyre::Result;
use crossterm::event::{KeyEvent, MouseEvent};
use ratatui::{Frame, layout::Rect};
use tokio::sync::mpsc::UnboundedSender;

use crate::tui::action::Action;
use crate::tui::copy::Copyable;
use crate::tui::widgets::click::Hint;

/// The keys every list in the app takes, for a screen's [`Component::help`].
pub const LIST_HELP: &[(&str, &str)] = &[
    ("j/k \u{2191}/\u{2193}", "Move up / down"),
    ("g/G", "Top / bottom"),
    ("PgUp/PgDn", "Page up / down"),
];

/// Every UI element implements Component.
///
/// Lifecycle: `init` → (`handle_key_event` | `handle_mouse_event` | `update` | `render`)*
pub trait Component: Send {
    /// Called once when the component is mounted.
    /// Receives the action sender for dispatching actions to the app loop.
    fn init(&mut self, _action_tx: UnboundedSender<Action>) -> Result<()> {
        Ok(())
    }

    /// Handle a keyboard event. Return an Action to dispatch, or None.
    fn handle_key_event(&mut self, _key: KeyEvent) -> Result<Option<Action>> {
        Ok(None)
    }

    /// Handle a mouse event. Return an Action to dispatch, or None.
    fn handle_mouse_event(&mut self, _mouse: MouseEvent) -> Result<Option<Action>> {
        Ok(None)
    }

    /// Take pasted text. Only called while the component captures input.
    fn handle_paste(&mut self, _text: &str) -> Option<Action> {
        None
    }

    /// Process a dispatched action. May return a follow-up action.
    fn update(&mut self, _action: &Action) -> Result<Option<Action>> {
        Ok(None)
    }

    /// Render into the provided frame area.
    fn render(&self, frame: &mut Frame, area: Rect);

    /// Whether the component is taking typed input, such as a form field.
    /// Its keys then skip the global shortcuts, so typing `q` or a digit
    /// edits the field instead of quitting or switching screens.
    fn captures_input(&self) -> bool {
        false
    }

    /// What the keys do now, for a screen that work in the background moves
    /// on without a word: a name that changes whenever they do something
    /// else. A key pressed before the change was drawn is then not taken for
    /// an answer to it.
    fn stage(&self) -> &'static str {
        ""
    }

    /// The filter this component's search applies, or `None` when search
    /// filters nothing here. Search only opens where it filters.
    fn search_query(&self) -> Option<&str> {
        None
    }

    /// Every key this component takes in its current mode, for the help
    /// overlay: `(keys, what they do)`. A list screen starts from
    /// [`LIST_HELP`].
    fn help(&self) -> Vec<(&'static str, &'static str)> {
        Vec::new()
    }

    /// What the selection or the screen can do right now, for the status
    /// bar: the actions, not the navigation every list shares, which lives
    /// in [`Component::help`]. Each hint carries a rank, and the highest
    /// ranks are dropped first on a narrow terminal.
    fn hints(&self) -> Vec<(u8, Hint)> {
        Vec::new()
    }

    /// What `y` (the first) and `Y` (the second) copy from the selected
    /// row, or nothing where no row is selected. Never a secret, except
    /// for a voucher's code: [`Copyable`] says why.
    fn copyable(&self) -> Vec<Copyable> {
        Vec::new()
    }

    /// Whether this component currently holds input focus.
    #[allow(dead_code)]
    fn focused(&self) -> bool {
        false
    }

    /// Set focus state.
    fn set_focused(&mut self, _focused: bool) {}

    /// Unique identifier for this component (for focus management).
    #[allow(dead_code)]
    fn id(&self) -> &str;
}
