use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent};

use unifly_api::EntityId;

use super::NetworksScreen;
use super::edit::{FormError, NetworkForm, Submit, Target};
use super::form::{Keyed, OpenForm};
use crate::tui::action::{Action, ConfirmRequest, NetworksSubTab, Notification};
use crate::tui::widgets::click::{self, Click};

impl NetworksScreen {
    pub(super) fn handle_key_input(&mut self, key: KeyEvent) -> Option<Action> {
        if self.form.is_some() {
            return self.handle_form_key(key);
        }

        match key.code {
            KeyCode::Char('j') | KeyCode::Down => self.active_mut().step(1),
            KeyCode::Char('k') | KeyCode::Up => self.active_mut().step(-1),
            KeyCode::Char('g') => self.active_mut().select(0),
            KeyCode::Char('G') => self.active_mut().select(usize::MAX),
            KeyCode::Char('d') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.active_mut().step(10);
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.active_mut().step(-10);
            }
            KeyCode::Char('l') | KeyCode::Right => return Some(self.step_sub_tab(1)),
            KeyCode::Char('h') | KeyCode::Left => return Some(self.step_sub_tab(-1)),
            KeyCode::Enter => self.active_mut().toggle_detail(),
            // A consumed Esc still returns an action, or the App would go on
            // to its global Esc and jump back to the previous screen.
            KeyCode::Esc if self.active().detail_open() => {
                self.active_mut().set_detail(false);
                return Some(Action::Invalidate);
            }
            code => {
                return match self.sub_tab {
                    NetworksSubTab::Networks => self.handle_network_key(code),
                    NetworksSubTab::Dns => self.handle_dns_key(code),
                    NetworksSubTab::Vpn => self.handle_vpn_key(code),
                    NetworksSubTab::Vouchers => self.handle_voucher_key(code),
                };
            }
        }
        None
    }

    fn handle_network_key(&mut self, key: KeyCode) -> Option<Action> {
        match key {
            KeyCode::Char('e') => {
                let form = NetworkForm::edit(self.selected_network()?);
                self.form = Some(OpenForm::Network(Box::new(form)));
                // The detail stays behind the form, to read while editing.
                self.networks.detail_open = true;
                None
            }
            KeyCode::Char('c') => self.open_create_form(),
            KeyCode::Char('D') => self.request_delete(),
            _ => None,
        }
    }

    /// Show the sub-tab `delta` along, wrapping at either end.
    fn step_sub_tab(&mut self, delta: isize) -> Action {
        let tabs = NetworksSubTab::ALL;
        let at = tabs
            .iter()
            .position(|tab| *tab == self.sub_tab)
            .unwrap_or(0);
        let step = delta.rem_euclid(isize::try_from(tabs.len()).unwrap_or(1));
        self.sub_tab = tabs[at.saturating_add_signed(step) % tabs.len()];
        Action::NetworksSubTab(self.sub_tab)
    }

    /// Open the form for a new network, where the controller can take one.
    /// Networks on screen prove the Integration API answers, whatever the
    /// access report says.
    fn open_create_form(&mut self) -> Option<Action> {
        if self.networks.all().is_empty() && self.access.is_some_and(|access| !access.integration) {
            return Some(Action::Notify(Notification::warning(
                "Creating a network needs the Integration API: add an API key to this profile",
            )));
        }
        self.form = Some(OpenForm::Network(Box::new(NetworkForm::create())));
        None
    }

    fn request_delete(&self) -> Option<Action> {
        let network = self.selected_network()?;
        if network.is_default {
            return Some(Action::Notify(Notification::warning(format!(
                "{} is the default network and cannot be deleted",
                network.name
            ))));
        }
        Some(Action::RequestDeleteNetwork(network.id.clone()))
    }

    /// The check of what uses network `id` is back. Ask whether to
    /// delete it only if the networks are still on show with the cursor on
    /// it and no form is open: the answer is a single `y`, which copies on
    /// every sub-tab and is a letter in a form.
    pub(super) fn answer_delete_check(
        &self,
        id: &EntityId,
        name: &str,
        confirm: &ConfirmRequest,
    ) -> Action {
        let still_on_it = self.sub_tab == NetworksSubTab::Networks
            && self.form.is_none()
            && self
                .selected_network()
                .is_some_and(|network| &network.id == id);
        if still_on_it {
            Action::ShowConfirm(confirm.clone())
        } else {
            Action::Notify(Notification::info(format!(
                "Checked what uses {name}. Press D on it again to delete it."
            )))
        }
    }

    /// Mouse and touch input: rows, sub-tabs, and key hints by click, the
    /// list by wheel. A form holds the input while it is open.
    pub(super) fn handle_mouse_input(&mut self, mouse: MouseEvent) -> Option<Action> {
        if let Some(form) = self.form.as_mut().map(OpenForm::get_mut) {
            if form.is_saving() {
                return None;
            }
            if let Some(delta) = click::wheel_delta(mouse) {
                form.move_focus(delta);
                return None;
            }
            return match self.hits.borrow().clicked(mouse)? {
                Click::Row(index) => {
                    form.tap(index);
                    None
                }
                Click::Key(key) => Some(Action::PressKey(key)),
                _ => None,
            };
        }

        if let Some(delta) = click::wheel_delta(mouse) {
            self.active_mut().step(delta);
            return None;
        }
        let target = self.hits.borrow().clicked(mouse)?;
        match target {
            Click::Row(index) => {
                let list = self.active_mut();
                // A second tap on the selected row toggles its detail, like `Enter`.
                if list.selected_index() == index {
                    list.toggle_detail();
                } else {
                    list.select(index);
                }
                None
            }
            Click::Tab(index) => {
                self.sub_tab = *NetworksSubTab::ALL.get(index)?;
                Some(Action::NetworksSubTab(self.sub_tab))
            }
            Click::Key(key) => Some(Action::PressKey(key)),
            _ => None,
        }
    }

    fn handle_form_key(&mut self, key: KeyEvent) -> Option<Action> {
        let form = self.form.as_mut()?;
        match form.get_mut().handle_key(key) {
            Keyed::Stay => None,
            Keyed::Close => {
                self.form = None;
                None
            }
            Keyed::Submit => match form {
                OpenForm::Network(_) => self.submit_network(),
                OpenForm::Dns(_) => self.submit_dns(),
                OpenForm::Vouchers(_) => self.submit_vouchers(),
            },
        }
    }

    /// Validate the draft and send it. A draft that cannot be saved stays
    /// open with the reason on the field to fix.
    fn submit_network(&mut self) -> Option<Action> {
        let Some(OpenForm::Network(form)) = self.form.as_mut() else {
            return None;
        };
        // Save to the network the form was opened on, never to whatever
        // row the selection sits on after a refresh.
        if let Target::Edit { id, name } = &form.target
            && !self.networks.all().iter().any(|network| &network.id == id)
        {
            let gone = Notification::warning(format!(
                "{name} is no longer on the controller, so nothing was saved"
            ));
            self.form = None;
            return Some(Action::Notify(gone));
        }
        match form.submit() {
            Err(FormError { field, message }) => {
                if let Some(field) = field {
                    form.focus_on(field);
                }
                form.error = Some(FormError { field, message });
                None
            }
            Ok(Submit::Unchanged) => {
                self.form = None;
                Some(Action::Notify(Notification::info("Nothing changed")))
            }
            Ok(Submit::Create(request)) => Some(Action::NetworkCreate(request)),
            Ok(Submit::Update { id, request }) => {
                let save = Action::NetworkSave(id, request);
                let consequences = form.consequences();
                if consequences.is_empty() {
                    return Some(save);
                }
                let name = match &form.target {
                    Target::Edit { name, .. } => name.clone(),
                    Target::Create => String::new(),
                };
                let mut detail = form.changes();
                detail.extend(consequences);
                Some(Action::ShowConfirm(
                    ConfirmRequest::new(format!("Save these changes to {name}?"), save)
                        .detail(detail.join("\n")),
                ))
            }
        }
    }
}
