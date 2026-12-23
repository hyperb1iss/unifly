//! What the Events list shows: the feed, the filters on it, and which of
//! its events they let through.
//!
//! Drawing a frame, its hints, and what `y` copies all ask for that list,
//! so it is worked out once and kept until the feed or a filter changes.
//! Both change only through here, which is what keeps it true.

use std::cell::OnceCell;
use std::ops::Deref;
use std::sync::Arc;

use unifly_api::Event;
use unifly_api::model::EventCategory;

use super::feed::{Feed, Inserted};

pub(super) struct Listing {
    feed: Feed,
    category: Option<EventCategory>,
    search: String,
    /// Feed indices of the events the filters let through.
    view: OnceCell<Vec<usize>>,
}

impl Deref for Listing {
    type Target = Feed;

    fn deref(&self) -> &Feed {
        &self.feed
    }
}

impl Listing {
    pub(super) fn new(capacity: usize) -> Self {
        Self {
            feed: Feed::new(capacity),
            category: None,
            search: String::new(),
            view: OnceCell::new(),
        }
    }

    pub(super) fn category(&self) -> Option<EventCategory> {
        self.category
    }

    pub(super) fn search(&self) -> &str {
        &self.search
    }

    /// Whether a filter is narrowing the list.
    pub(super) fn filtered(&self) -> bool {
        self.category.is_some() || !self.search.is_empty()
    }

    pub(super) fn set_category(&mut self, category: Option<EventCategory>) {
        self.category = category;
        self.view.take();
    }

    pub(super) fn set_search(&mut self, search: &str) {
        search.clone_into(&mut self.search);
        self.view.take();
    }

    /// See [`Feed::insert`].
    pub(super) fn insert(&mut self, event: Arc<Event>) -> Option<Inserted> {
        self.view.take();
        self.feed.insert(event)
    }

    /// See [`Feed::remove_where`].
    pub(super) fn remove_where(&mut self, drop: impl FnMut(&Event) -> bool) -> usize {
        self.view.take();
        self.feed.remove_where(drop)
    }

    /// Feed indices of the events the filters let through, oldest first.
    pub(super) fn view(&self) -> &[usize] {
        self.view.get_or_init(|| {
            let needle = self.search.to_lowercase();
            let events = self.feed.events().iter().enumerate();
            events
                .filter(|(_, event)| self.holds(event, &needle))
                .map(|(index, _)| index)
                .collect()
        })
    }

    /// Whether the filters let `event` through.
    pub(super) fn passes(&self, event: &Event) -> bool {
        self.holds(event, &self.search.to_lowercase())
    }

    /// Whether `event` passes the category filter and holds `needle`, the
    /// search text in lowercase, in its message or type.
    fn holds(&self, event: &Event, needle: &str) -> bool {
        self.category
            .is_none_or(|category| event.category == category)
            && (needle.is_empty()
                || event.message.to_lowercase().contains(needle)
                || event.event_type.to_lowercase().contains(needle))
    }
}

#[cfg(test)]
mod tests {
    use unifly_api::model::EventCategory;

    use super::Listing;
    use crate::tui::screens::events::feed::tests::event;

    #[test]
    fn the_view_follows_every_change_to_the_feed_and_its_filters() {
        let mut listing = Listing::new(3);
        for minute in [1, 2] {
            listing.insert(event(minute));
        }
        assert_eq!(listing.view(), [0, 1]);

        // An earlier event moves the others along, and a full feed pushes
        // the oldest one out.
        listing.insert(event(0));
        assert_eq!(listing.view(), [0, 1, 2]);
        listing.set_search("CLIENT-02");
        assert_eq!(listing.view(), [2]);
        listing.insert(event(3));
        assert_eq!(listing.view(), [1]);

        listing.set_search("");
        assert_eq!(
            listing.remove_where(|event| event.message.contains("01")),
            1
        );
        assert_eq!(listing.view(), [0, 1]);
        listing.set_category(Some(EventCategory::Device));
        assert_eq!(listing.view().first(), None);
    }
}
