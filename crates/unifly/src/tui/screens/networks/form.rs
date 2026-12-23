//! The forms this screen opens over its lists. [`Form`] is what one has
//! to say about itself to be drawn and driven; [`ServiceForm`] is the
//! shorter version for a create form made of text fields and a choice.

use crossterm::event::{KeyCode, KeyEvent};

use crate::tui::widgets::line_input::{Edit, LineInput};

use super::dns::form::DnsForm;
use super::edit::NetworkForm;
use super::vouchers::form::VoucherForm;

/// What a field holds.
pub(super) enum FieldValue<'a> {
    Text {
        input: &'a LineInput,
        /// What an empty field shows, as guidance.
        placeholder: &'static str,
    },
    Switch(bool),
    /// One of a few values, stepped with the arrows.
    Choice(&'static str),
}

/// One field as the form draws it.
pub(super) struct FieldView<'a> {
    pub(super) label: &'static str,
    pub(super) value: FieldValue<'a>,
    /// Beside the value: what it means, or what saving it costs.
    pub(super) note: Option<String>,
    /// Whether an edit changed it.
    pub(super) changed: bool,
    /// Where the switch it sits under stands, when it sits under one. It
    /// means nothing while that is off.
    pub(super) under: Option<bool>,
    pub(super) starts_group: bool,
}

/// What a key did to an open form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Keyed {
    Stay,
    Close,
    Submit,
}

pub(super) trait Form {
    fn title(&self) -> String;
    /// What `Enter` does, for its button.
    fn submit_label(&self) -> &'static str;
    /// Every field the form takes as it stands, in order.
    fn view(&self) -> Vec<FieldView<'_>>;
    fn focus(&self) -> usize;
    fn set_focus(&mut self, index: usize);
    /// Whether the controller has the draft: the form takes no input.
    fn is_saving(&self) -> bool;
    /// Why the draft cannot be saved, and the field to fix. A failure the
    /// controller reports belongs to no field.
    fn problem(&self) -> Option<(Option<usize>, &str)>;
    /// The controller has the draft now.
    fn sent(&mut self);
    /// Keep the draft open with the controller's reason.
    fn refused(&mut self, message: String);
    /// Flip the focused switch, or step the focused choice.
    fn step_value(&mut self, delta: isize);
    fn type_key(&mut self, key: KeyEvent);
    fn paste_text(&mut self, text: &str);

    /// Move the focus `delta` fields, wrapping at either end.
    fn move_focus(&mut self, delta: isize) {
        let len = isize::try_from(self.view().len()).unwrap_or(1).max(1);
        let focus = isize::try_from(self.focus()).unwrap_or(0);
        self.set_focus(usize::try_from((focus + delta).rem_euclid(len)).unwrap_or(0));
    }

    /// Focus the tapped field, and change it when it takes no typing:
    /// there is nothing else to do with one.
    fn tap(&mut self, index: usize) {
        if index < self.view().len() {
            self.set_focus(index);
            self.step_value(1);
        }
    }

    fn handle_key(&mut self, key: KeyEvent) -> Keyed {
        if self.is_saving() {
            return Keyed::Stay;
        }
        let (switch, choice) = match self.view().get(self.focus()).map(|field| &field.value) {
            Some(FieldValue::Switch(_)) => (true, false),
            Some(FieldValue::Choice(_)) => (false, true),
            _ => (false, false),
        };
        match key.code {
            KeyCode::Esc => return Keyed::Close,
            KeyCode::Enter => return Keyed::Submit,
            KeyCode::Tab | KeyCode::Down => self.move_focus(1),
            KeyCode::BackTab | KeyCode::Up => self.move_focus(-1),
            KeyCode::Char(' ') if switch || choice => self.step_value(1),
            KeyCode::Right if choice => self.step_value(1),
            KeyCode::Left if choice => self.step_value(-1),
            _ => self.type_key(key),
        }
        Keyed::Stay
    }
}

/// The form on screen. One is open at a time, and it holds the keyboard.
pub(super) enum OpenForm {
    Network(Box<NetworkForm>),
    Dns(DnsForm),
    Vouchers(VoucherForm),
}

impl OpenForm {
    pub(super) fn get(&self) -> &dyn Form {
        match self {
            Self::Network(form) => form.as_ref(),
            Self::Dns(form) => form,
            Self::Vouchers(form) => form,
        }
    }

    pub(super) fn get_mut(&mut self) -> &mut dyn Form {
        match self {
            Self::Network(form) => form.as_mut(),
            Self::Dns(form) => form,
            Self::Vouchers(form) => form,
        }
    }

    /// The form's keys for the help overlay, by the kinds of field it has.
    pub(super) fn help(&self) -> Vec<(&'static str, &'static str)> {
        let mut keys = vec![
            ("Tab \u{2193}", "Next field"),
            ("Shift+Tab \u{2191}", "Previous field"),
        ];
        let fields = self.get().view();
        let has =
            |wanted: fn(&FieldValue<'_>) -> bool| fields.iter().any(|field| wanted(&field.value));
        if has(|value| matches!(value, FieldValue::Switch(_))) {
            keys.push(("Space", "Flip an on/off field"));
        }
        if has(|value| matches!(value, FieldValue::Choice(_))) {
            keys.push(("\u{2190}/\u{2192}", "Change the type"));
        }
        let submit = if self.get().submit_label() == "save" {
            "Save"
        } else {
            "Create"
        };
        keys.extend([
            ("\u{2190}/\u{2192}", "Move in the text"),
            ("Home/End", "Start / end of the text"),
            ("^w  ^u", "Delete word / to start"),
            ("Enter", submit),
            ("Esc", "Close without saving"),
        ]);
        keys
    }
}

/// The text a create form holds, which field has the focus, and how the
/// last attempt to send it went.
pub(super) struct Draft<F> {
    inputs: Vec<(F, LineInput)>,
    focus: usize,
    saving: bool,
    problem: Option<(Option<F>, String)>,
}

impl<F: Copy + PartialEq> Draft<F> {
    /// A draft with these text fields and what each starts out holding.
    pub(super) fn new(inputs: impl IntoIterator<Item = (F, &'static str)>) -> Self {
        Self {
            inputs: inputs
                .into_iter()
                .map(|(field, text)| (field, LineInput::new(text)))
                .collect(),
            focus: 0,
            saving: false,
            problem: None,
        }
    }

    fn input(&self, field: F) -> Option<&LineInput> {
        self.inputs
            .iter()
            .find_map(|(other, input)| (*other == field).then_some(input))
    }

    /// Change a text field; a changed draft is worth trying again.
    fn edit(&mut self, field: F, change: impl FnOnce(&mut LineInput) -> Edit) {
        let input = self
            .inputs
            .iter_mut()
            .find_map(|(other, input)| (*other == field).then_some(input));
        if let Some(input) = input
            && change(input) == Edit::Changed
        {
            self.problem = None;
        }
    }

    /// What a text field holds, without the space around it.
    pub(super) fn text(&self, field: F) -> &str {
        self.input(field).map_or("", |input| input.text().trim())
    }

    pub(super) fn clear_problem(&mut self) {
        self.problem = None;
    }
}

/// A create form for one of the network's services.
pub(super) trait ServiceForm {
    type Field: Copy + PartialEq + 'static;

    fn draft(&self) -> &Draft<Self::Field>;
    fn draft_mut(&mut self) -> &mut Draft<Self::Field>;
    fn heading(&self) -> &'static str;
    /// The fields the draft takes as it stands, in form order.
    fn fields(&self) -> &'static [Self::Field];
    fn label(&self, field: Self::Field) -> &'static str;
    fn placeholder(&self, field: Self::Field) -> &'static str;
    /// Whether a typed or pasted character belongs in the field.
    fn accepts(field: Self::Field, ch: char) -> bool;

    fn note(&self, _field: Self::Field) -> Option<String> {
        None
    }

    fn starts_group(&self, _field: Self::Field) -> bool {
        false
    }

    /// The value of a field picked from a few rather than typed.
    fn choice(&self, _field: Self::Field) -> Option<&'static str> {
        None
    }

    fn step_choice(&mut self, _delta: isize) {}

    fn focused(&self) -> Option<Self::Field> {
        self.fields().get(self.draft().focus).copied()
    }

    /// Keep the draft open with the focus on the field to fix.
    fn reject(&mut self, field: Self::Field, message: String) {
        if let Some(index) = self.fields().iter().position(|other| *other == field) {
            self.draft_mut().focus = index;
        }
        self.draft_mut().problem = Some((Some(field), message));
    }
}

impl<S: ServiceForm> Form for S {
    fn title(&self) -> String {
        self.heading().to_owned()
    }

    fn submit_label(&self) -> &'static str {
        "create"
    }

    fn view(&self) -> Vec<FieldView<'_>> {
        self.fields()
            .iter()
            .filter_map(|field| {
                let value = match self.choice(*field) {
                    Some(value) => FieldValue::Choice(value),
                    None => FieldValue::Text {
                        input: self.draft().input(*field)?,
                        placeholder: self.placeholder(*field),
                    },
                };
                Some(FieldView {
                    label: self.label(*field),
                    value,
                    note: self.note(*field),
                    changed: false,
                    under: None,
                    starts_group: self.starts_group(*field),
                })
            })
            .collect()
    }

    fn focus(&self) -> usize {
        self.draft().focus
    }

    fn set_focus(&mut self, index: usize) {
        self.draft_mut().focus = index;
    }

    fn is_saving(&self) -> bool {
        self.draft().saving
    }

    fn problem(&self) -> Option<(Option<usize>, &str)> {
        let (field, message) = self.draft().problem.as_ref()?;
        let index = field.and_then(|field| self.fields().iter().position(|other| *other == field));
        Some((index, message))
    }

    fn sent(&mut self) {
        let draft = self.draft_mut();
        draft.saving = true;
        draft.problem = None;
    }

    fn refused(&mut self, message: String) {
        let draft = self.draft_mut();
        draft.saving = false;
        draft.problem = Some((None, message));
    }

    fn step_value(&mut self, delta: isize) {
        if self
            .focused()
            .is_some_and(|field| self.choice(field).is_some())
        {
            self.step_choice(delta);
        }
    }

    fn type_key(&mut self, key: KeyEvent) {
        if let Some(field) = self.focused() {
            self.draft_mut().edit(field, |input| {
                input.handle_key_accepting(key, |ch| S::accepts(field, ch))
            });
        }
    }

    fn paste_text(&mut self, text: &str) {
        if let Some(field) = self.focused() {
            self.draft_mut()
                .edit(field, |input| input.paste(text, |ch| S::accepts(field, ch)));
        }
    }
}
