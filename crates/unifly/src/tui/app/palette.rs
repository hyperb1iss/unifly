//! Jump to anything: a palette over the current screen that finds
//! screens, devices, clients, networks, SSIDs, and firewall rules by
//! name or address, and runs the app-wide commands.
//!
//! It opens with `Ctrl+k` wherever no field has the keyboard. While it is
//! open it takes every key, and pasted text goes into its query.

mod index;
mod render;
mod score;

use std::cell::Cell;
use std::cmp::Reverse;
use std::collections::VecDeque;

use color_eyre::eyre::Result;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use self::index::{Command, Entry};
pub(super) use self::index::{Inventory, Target};
use self::score::Query;
use super::App;
use crate::tui::action::{Action, Notification};
use crate::tui::screen::ScreenId;
use crate::tui::screens::settings::write_default_to;
use crate::tui::widgets::line_input::{Edit, LineInput};
use crate::tui::widgets::theme_picker::{Pick, ThemePicker};

/// Jumps an empty query offers to repeat.
const RECENT: usize = 4;

/// One line of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    Gap,
    Heading(&'static str),
    /// An entry, by its place in the index.
    Entry(usize),
}

/// The open palette.
#[derive(Debug, Default)]
pub(super) struct Palette {
    input: LineInput,
    entries: Vec<Entry>,
    recent: Vec<Target>,
    /// Whether anything of the site has arrived to search.
    loaded: bool,
    rows: Vec<Row>,
    /// The selected row, which is always an entry while there is one.
    cursor: usize,
    /// What the last frame showed: its first row, and how many fit.
    offset: Cell<usize>,
    page: Cell<usize>,
}

impl Palette {
    fn new(inventory: &Inventory, recent: &VecDeque<Target>) -> Self {
        let mut palette = Self {
            recent: recent.iter().cloned().collect(),
            ..Self::default()
        };
        palette.reindex(inventory);
        palette
    }

    /// Read the site again after an update, with the cursor still on the
    /// entry it was on.
    fn reindex(&mut self, inventory: &Inventory) {
        let selected = self.selected().map(|entry| entry.target.clone());
        self.entries = inventory.entries();
        self.loaded = !inventory.is_empty();
        self.rank();
        let held = selected.and_then(|target| {
            self.rows.iter().position(|row| {
                self.entry_on(*row)
                    .is_some_and(|entry| entry.target == target)
            })
        });
        if let Some(row) = held {
            self.cursor = row;
        }
    }

    /// List what the query finds, best first, or what an empty one
    /// offers, and select the first of it.
    fn rank(&mut self) {
        let query = Query::parse(self.input.text());
        self.rows = if query.is_empty() {
            self.offers()
        } else {
            let mut found: Vec<(i32, usize)> = self
                .entries
                .iter()
                .enumerate()
                .filter_map(|(index, entry)| Some((entry.score(&query)?, index)))
                .collect();
            found.sort_unstable_by_key(|(score, index)| (Reverse(*score), *index));
            found
                .into_iter()
                .map(|(_, index)| Row::Entry(index))
                .collect()
        };
        self.offset.set(0);
        self.cursor = 0;
        self.settle(1);
    }

    /// The recent jumps, the screens, and the commands. A recent entry
    /// that has left the site is left out.
    fn offers(&self) -> Vec<Row> {
        let places = |keep: &dyn Fn(&Target) -> bool| -> Vec<usize> {
            self.entries
                .iter()
                .enumerate()
                .filter(|(_, entry)| keep(&entry.target))
                .map(|(index, _)| index)
                .collect()
        };
        let recent: Vec<usize> = self
            .recent
            .iter()
            .flat_map(|target| places(&|held| held == target))
            .collect();
        let mut rows = Vec::new();
        for (heading, group) in [
            ("Recent", recent),
            ("Screens", places(&|held| matches!(held, Target::Screen(_)))),
            (
                "Commands",
                places(&|held| matches!(held, Target::Command(_))),
            ),
        ] {
            if group.is_empty() {
                continue;
            }
            if !rows.is_empty() {
                rows.push(Row::Gap);
            }
            rows.push(Row::Heading(heading));
            rows.extend(group.into_iter().map(Row::Entry));
        }
        rows
    }

    fn entry_on(&self, row: Row) -> Option<&Entry> {
        match row {
            Row::Entry(index) => self.entries.get(index),
            Row::Gap | Row::Heading(_) => None,
        }
    }

    fn selected(&self) -> Option<&Entry> {
        self.entry_on(*self.rows.get(self.cursor)?)
    }

    /// How many entries the list holds.
    fn found(&self) -> usize {
        self.rows
            .iter()
            .filter(|row| matches!(row, Row::Entry(_)))
            .count()
    }

    /// Move the cursor off a heading: onward in the direction of `step`,
    /// or back when that side has no entry left.
    fn settle(&mut self, step: isize) {
        let last = self.rows.len().saturating_sub(1);
        self.cursor = self.cursor.min(last);
        for step in [step.signum(), -step.signum()] {
            let mut at = self.cursor;
            loop {
                if matches!(self.rows.get(at), Some(Row::Entry(_))) {
                    self.cursor = at;
                    return;
                }
                match at.checked_add_signed(step) {
                    Some(next) if next <= last => at = next,
                    _ => break,
                }
            }
        }
    }

    fn step(&mut self, by: isize) {
        self.cursor = self.cursor.saturating_add_signed(by);
        self.settle(by);
    }

    /// Apply a key that moves the cursor or edits the query.
    fn handle_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers == KeyModifiers::CONTROL;
        let page = isize::try_from(self.page.get().max(2) - 1).unwrap_or(1);
        match key.code {
            KeyCode::Down => self.step(1),
            KeyCode::Up => self.step(-1),
            KeyCode::Char('n') if ctrl => self.step(1),
            KeyCode::Char('p') if ctrl => self.step(-1),
            KeyCode::PageDown => self.step(page),
            KeyCode::PageUp => self.step(-page),
            _ => {
                if self.input.handle_key(key) == Edit::Changed {
                    self.rank();
                }
            }
        }
    }
}

impl App {
    /// Open the palette over the active screen, or close it.
    pub(super) fn toggle_palette(&mut self) {
        if self.palette.take().is_some() {
            return;
        }
        // No update brings the VPNs, so they are read once someone may be
        // looking for one.
        if self.access.session && !self.inventory.has_vpns() {
            let _ = self.action_tx.send(Action::RequestVpn);
        }
        self.palette = Some(Palette::new(&self.inventory, &self.recent_jumps));
    }

    /// Keep an update's list for the palette, and show it in an open one.
    pub(super) fn index_update(&mut self, action: &Action) {
        if self.inventory.note(action)
            && let Some(palette) = &mut self.palette
        {
            palette.reindex(&self.inventory);
        }
    }

    /// Forget the site: nothing of one controller may be offered on
    /// another.
    pub(super) fn reset_palette(&mut self) {
        self.palette = None;
        self.inventory = Inventory::default();
        self.recent_jumps.clear();
    }

    pub(super) fn handle_palette_key(&mut self, key: KeyEvent) -> Result<()> {
        let Some(palette) = &mut self.palette else {
            return Ok(());
        };
        match key.code {
            KeyCode::Esc => self.palette = None,
            // The key that opened it closes it.
            KeyCode::Char('k') if key.modifiers == KeyModifiers::CONTROL => self.palette = None,
            KeyCode::Enter => {
                let row = palette.cursor;
                self.choose_from_palette(row)?;
            }
            _ => palette.handle_key(key),
        }
        Ok(())
    }

    pub(super) fn paste_into_palette(&mut self, text: &str) {
        if let Some(palette) = &mut self.palette
            && palette.input.paste(text, |_| true) == Edit::Changed
        {
            palette.rank();
        }
    }

    pub(super) fn step_palette(&mut self, by: isize) {
        if let Some(palette) = &mut self.palette {
            palette.step(by);
        }
    }

    /// Close the palette and go to the entry on `row` of its list.
    pub(super) fn choose_from_palette(&mut self, row: usize) -> Result<()> {
        let chosen = self.palette.as_ref().and_then(|palette| {
            palette
                .entry_on(*palette.rows.get(row)?)
                .map(|entry| entry.target.clone())
        });
        let Some(target) = chosen else {
            return Ok(());
        };
        self.palette = None;
        // A command is a key away already; what is worth offering again is
        // a place.
        if !matches!(target, Target::Command(_) | Target::Screen(_)) {
            self.recent_jumps.retain(|held| *held != target);
            self.recent_jumps.push_front(target.clone());
            self.recent_jumps.truncate(RECENT);
        }
        self.jump_to(target)
    }

    fn jump_to(&mut self, target: Target) -> Result<()> {
        let (screen, action) = match target {
            Target::Screen(screen) => return self.switch_screen(screen),
            Target::Command(command) => return self.run_palette_command(command),
            // These check that the row is still there before leaving the
            // screen the user is on.
            Target::Device(id) => return self.process_action(&Action::ShowDevice(id)),
            Target::Client(id) => return self.process_action(&Action::ShowClient(id)),
            Target::Alarms => return self.process_action(&Action::ShowAlarms(None)),
            Target::FirewallTab(tab) => (ScreenId::Firewall, Action::FirewallSubTab(tab)),
            Target::WifiTab(tab) => (ScreenId::Wifi, Action::WifiSubTab(tab)),
            Target::NetworksTab(tab) => (ScreenId::Networks, Action::NetworksSubTab(tab)),
            Target::Network(id) => (ScreenId::Networks, Action::ShowNetwork(id)),
            Target::Service(tab, id) => (ScreenId::Networks, Action::ShowService(tab, id)),
            Target::Ssid(id) => (ScreenId::Wifi, Action::ShowSsid(id)),
            Target::Rule(tab, id) => (ScreenId::Firewall, Action::ShowFirewallRule(tab, id)),
        };
        self.switch_screen(screen)?;
        self.process_action(&action)
    }

    fn run_palette_command(&mut self, command: Command) -> Result<()> {
        let action = match command {
            Command::Refresh => Action::Refresh,
            Command::Notifications => Action::ToggleNotices,
            Command::Settings => Action::OpenSettings,
            Command::Theme => Action::OpenThemePicker,
            Command::Help => Action::ToggleHelp,
            Command::About => Action::ToggleAbout,
            Command::Quit => Action::Quit,
        };
        self.process_action(&action)
    }
}

impl App {
    pub(super) fn open_theme_picker(&mut self) {
        self.theme_picker = Some(ThemePicker::open());
    }

    pub(super) fn handle_theme_picker_key(&mut self, key: KeyEvent) {
        let pick = match &mut self.theme_picker {
            Some(picker) => picker.handle_key(key),
            None => return,
        };
        if pick != Pick::Open {
            self.theme_picker = None;
        }
        if let Pick::Theme(theme_id) = pick {
            self.keep_theme(theme_id);
        }
    }

    /// Remember a picked theme for the next launch. It is already showing,
    /// so only a theme that will not be there next time needs a word.
    fn keep_theme(&mut self, theme_id: String) {
        let Some(path) = &self.config_path else {
            self.show_notification(Notification::info(
                "The theme is on for this session only: the demo fleet saves nothing",
            ));
            return;
        };
        let saved = write_default_to(path, |defaults| defaults.theme = Some(theme_id));
        if let Err(error) = saved {
            self.show_notification(Notification::error(format!(
                "The theme is on for this session, but could not be saved: {error}"
            )));
        }
    }
}

#[cfg(test)]
mod tests;
