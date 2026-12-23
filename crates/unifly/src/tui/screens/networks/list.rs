//! One sub-tab's rows: what the controller has, what a search leaves of
//! it, and where the cursor is. The cursor follows its row through
//! refreshes and searches by ID.

use std::sync::Arc;

use ratatui::widgets::TableState;
use unifly_api::EntityId;

use crate::tui::table::{TableScroll, reselect};

/// An entry a sub-tab lists.
pub(super) trait Listed {
    fn id(&self) -> &EntityId;
    /// Whether the entry matches a search, which comes lowercased.
    fn matches(&self, query: &str) -> bool;
}

pub(super) struct List<T> {
    all: Vec<Arc<T>>,
    /// The rows the search leaves, in display order.
    shown: Vec<Arc<T>>,
    query: String,
    state: TableState,
    pub(super) scroll: TableScroll,
    pub(super) detail_open: bool,
    /// An entry to put the cursor on once the controller reports it.
    wanted: Option<EntityId>,
}

impl<T> Default for List<T> {
    fn default() -> Self {
        Self {
            all: Vec::new(),
            shown: Vec::new(),
            query: String::new(),
            state: TableState::default(),
            scroll: TableScroll::default(),
            detail_open: false,
            wanted: None,
        }
    }
}

impl<T: Listed> List<T> {
    /// Take refreshed entries, already in display order.
    pub(super) fn replace(&mut self, entries: Vec<Arc<T>>) {
        self.all = entries;
        self.refilter();
        self.find_wanted();
    }

    /// Put the cursor on an entry that was just created, now or when the
    /// refresh that brings it arrives.
    pub(super) fn select_when_listed(&mut self, id: EntityId) {
        self.wanted = Some(id);
        self.find_wanted();
    }

    fn find_wanted(&mut self) {
        if let Some(id) = self.wanted.take()
            && !self.reveal(&id)
        {
            self.wanted = Some(id);
        }
    }

    /// Put the cursor on an entry, clearing a search that hides it.
    /// Returns whether the list has it.
    fn reveal(&mut self, id: &EntityId) -> bool {
        if !self.all.iter().any(|entry| entry.id() == id) {
            return false;
        }
        if !self.shown.iter().any(|entry| entry.id() == id) {
            self.query.clear();
            self.refilter();
        }
        let index = self.shown.iter().position(|entry| entry.id() == id);
        self.state.select(index);
        true
    }

    fn refilter(&mut self) {
        let selected = self.selected().map(|entry| entry.id().clone());
        let previous = self.state.selected();
        let query = self.query.trim().to_lowercase();
        self.shown = self
            .all
            .iter()
            .filter(|entry| query.is_empty() || entry.matches(&query))
            .cloned()
            .collect();
        let next = reselect(
            self.shown.iter().map(|entry| entry.id()),
            selected.as_ref(),
            previous,
        );
        self.state.select(next.or(previous));
        if self.shown.is_empty() {
            self.detail_open = false;
        }
    }

    /// Every entry, whatever the search hides.
    pub(super) fn all(&self) -> &[Arc<T>] {
        &self.all
    }

    pub(super) fn rows(&self) -> &[Arc<T>] {
        &self.shown
    }

    pub(super) fn selected(&self) -> Option<&Arc<T>> {
        self.shown.get(self.selected_index())
    }

    /// The selected entry while its detail is open.
    pub(super) fn detailed(&self) -> Option<&Arc<T>> {
        self.selected().filter(|_| self.detail_open)
    }

    pub(super) fn state(&self) -> &TableState {
        &self.state
    }
}

/// The cursor side of a [`List`], whatever it lists.
pub(super) trait Cursor {
    fn len(&self) -> usize;
    fn total(&self) -> usize;
    fn selected_index(&self) -> usize;
    fn select(&mut self, index: usize);
    fn query(&self) -> &str;
    fn search(&mut self, query: &str);
    fn detail_open(&self) -> bool;
    fn set_detail(&mut self, open: bool);
    /// Put the cursor on an entry and open its detail.
    fn show(&mut self, id: &EntityId);

    fn step(&mut self, delta: isize) {
        if self.len() > 0 {
            self.select(self.selected_index().saturating_add_signed(delta));
        }
    }

    /// Open the selected entry's detail, or close it. With no entry there
    /// is nothing to show one of.
    fn toggle_detail(&mut self) {
        self.set_detail(self.len() > 0 && !self.detail_open());
    }

    /// The tab's label: how many entries there are, and how many of them
    /// a search leaves.
    fn count_label(&self) -> String {
        if self.query().is_empty() {
            self.total().to_string()
        } else {
            format!("{}/{}", self.len(), self.total())
        }
    }
}

impl<T: Listed> Cursor for List<T> {
    fn len(&self) -> usize {
        self.shown.len()
    }

    fn total(&self) -> usize {
        self.all.len()
    }

    fn selected_index(&self) -> usize {
        self.state.selected().unwrap_or(0)
    }

    fn select(&mut self, index: usize) {
        let last = self.shown.len().saturating_sub(1);
        self.state.select(Some(index.min(last)));
    }

    fn query(&self) -> &str {
        &self.query
    }

    fn search(&mut self, query: &str) {
        query.clone_into(&mut self.query);
        self.refilter();
    }

    fn detail_open(&self) -> bool {
        self.detail_open
    }

    fn set_detail(&mut self, open: bool) {
        self.detail_open = open;
    }

    fn show(&mut self, id: &EntityId) {
        if self.reveal(id) {
            self.detail_open = true;
        }
    }
}
