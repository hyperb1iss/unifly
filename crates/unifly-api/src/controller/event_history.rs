use std::collections::HashSet;

use jiff::Timestamp;

use crate::convert::system_log::{invalid_history, legacy_history_event};
use crate::model::timestamp::unix_millis;
use crate::model::{EntityId, Event};
use crate::session::system_log::{SystemLogPage, SystemLogQuery};
use crate::{CoreError, Error, SessionClient};

use super::Controller;
use super::support::require_session;

const PAGE_SIZE: u32 = 1_000;

mod progress;
mod retained;

use progress::RawProgress;
use retained::RetainedEvents;

/// Bounds and visibility for a newest-first event history query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EventHistoryQuery {
    /// How far back the window reaches from its end.
    pub within_hours: u32,
    pub limit: u32,
    /// Include firewall-block events in addition to the usual operational events.
    pub include_firewall: bool,
    /// The newest moment the window covers; `None` is now. Passing the
    /// time of the oldest event already held asks for the ones before it,
    /// which is how a caller pages past its `limit`. The bound is
    /// inclusive, so events of that exact instant come back again.
    pub until: Option<Timestamp>,
}

impl Default for EventHistoryQuery {
    fn default() -> Self {
        Self {
            within_hours: 24,
            limit: 100,
            include_firewall: false,
            until: None,
        }
    }
}

impl Controller {
    /// Query controller history, including pages beyond the refresh snapshot.
    pub async fn list_events(&self, query: EventHistoryQuery) -> Result<Vec<Event>, CoreError> {
        if query.limit == 0 {
            return Ok(Vec::new());
        }
        #[cfg(feature = "demo")]
        if let Some(demo) = self.demo_runtime() {
            // The simulation's own history, not the store: the store
            // holds what a refresh lists, which leaves firewall blocks out.
            let mut history = History::new(query);
            for event in demo.with(|sim| sim.fleet.events.clone()) {
                let firewall = event.event_type == crate::demo::sim::FIREWALL_BLOCK;
                history.push(event, firewall);
            }
            return Ok(history.finish());
        }
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        Ok(fetch_events(session, query).await?)
    }

    /// Read the dedicated threat feed. Legacy event history cannot substitute for it.
    pub async fn list_threat_alerts(
        &self,
        query: EventHistoryQuery,
    ) -> Result<Vec<Event>, CoreError> {
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        Ok(fetch_history(session, query, Feed::Threats).await?)
    }
}

#[derive(Clone, Copy)]
enum Feed {
    All,
    Threats,
}

pub(crate) async fn fetch_events(
    session: &SessionClient,
    query: EventHistoryQuery,
) -> Result<Vec<Event>, Error> {
    fetch_history(session, query, Feed::All).await
}

async fn fetch_history(
    session: &SessionClient,
    query: EventHistoryQuery,
    feed: Feed,
) -> Result<Vec<Event>, Error> {
    if query.limit == 0 {
        return Ok(Vec::new());
    }
    let mut history = History::new(query);
    let mut page_query = SystemLogQuery {
        timestamp_from: history.start,
        timestamp_to: history.end,
        page_number: 0,
        page_size: PAGE_SIZE,
    };
    let mut progress = RawProgress::default();
    let mut initial_total = None;
    let mut crossed_short_page = false;
    loop {
        let page = match feed {
            Feed::Threats => session.list_threat_alerts(&page_query).await?,
            Feed::All => match session.list_system_log(&page_query).await {
                Ok(page) => page,
                Err(error) if page_query.page_number == 0 && error.is_not_found() => {
                    return legacy_events(session, history).await;
                }
                Err(error) => return Err(error),
            },
        };
        let new_records = progress.check(&page.data, |entry| entry.id.as_deref())?;
        let total_at_start = *initial_total.get_or_insert(page.total_element_count);
        let done = validate_page(&page, &page_query, progress.len(), total_at_start)?;
        let short_page =
            u32::try_from(page.data.len()).is_ok_and(|count| count < page_query.page_size);
        for (entry, is_new) in page.data.into_iter().zip(new_records) {
            if !is_new {
                continue;
            }
            let firewall = entry.subcategory.as_deref() == Some("SECURITY_FIREWALL");
            history.push(Event::try_from(entry)?, firewall);
        }
        if (history.full() && !crossed_short_page) || done {
            return Ok(history.finish());
        }
        // The page-number API has no row-offset contract. A short page can
        // be legitimate, but crossing it needs an end-to-end count check.
        crossed_short_page |= short_page;
        page_query.page_number = page_query
            .page_number
            .checked_add(1)
            .ok_or_else(|| invalid_history("system-log page number overflow"))?;
    }
}

async fn legacy_events(session: &SessionClient, mut history: History) -> Result<Vec<Event>, Error> {
    let mut start = 0_u32;
    let mut progress = RawProgress::default();
    loop {
        let page = session
            .list_events_page(history.legacy_within_hours, start, PAGE_SIZE)
            .await?;
        let raw_count = u32::try_from(page.len())
            .map_err(|_| invalid_history("legacy event page is too large"))?;
        if raw_count > PAGE_SIZE {
            return Err(invalid_history(
                "legacy event page exceeds the requested size",
            ));
        }
        let new_records = progress.check(&page, |entry| Some(entry.id.as_str()))?;
        for (entry, is_new) in page.into_iter().zip(new_records) {
            if !is_new {
                continue;
            }
            let firewall = entry.key.as_deref() == Some("EVT_GW_FirewallBlock");
            history.push(legacy_history_event(entry)?, firewall);
        }
        if history.full() || raw_count < PAGE_SIZE {
            return Ok(history.finish());
        }
        start = start
            .checked_add(raw_count)
            .ok_or_else(|| invalid_history("legacy event offset overflow"))?;
    }
}

fn validate_page(
    page: &SystemLogPage,
    query: &SystemLogQuery,
    distinct_records: usize,
    initial_total: u64,
) -> Result<bool, Error> {
    if page.page_number != query.page_number {
        return Err(invalid_history(
            "system-log returned a non-advancing page number",
        ));
    }
    let count = u64::try_from(page.data.len())
        .map_err(|_| invalid_history("system-log page is too large"))?;
    if count > u64::from(query.page_size) {
        return Err(invalid_history(
            "system-log page exceeds the requested size",
        ));
    }
    let distinct_records = u64::try_from(distinct_records)
        .map_err(|_| invalid_history("system-log record count overflow"))?;
    let continuation = page.has_next || page.or_more;
    if !continuation && count > page.total_element_count {
        return Err(invalid_history(
            "system-log returned inconsistent page totals",
        ));
    }
    if page.total_page_count == 0 && !continuation {
        if page.total_element_count == 0 && count == 0 {
            return Ok(true);
        }
        return Err(invalid_history(
            "system-log reports no pages for nonempty history",
        ));
    }
    // Continuation flags make reported totals a lower bound. A later page can
    // exceed that bound, or the total may shrink while the request is in flight.
    // Stop only after continuation clears and all declared pages are covered.
    let done = !continuation && page.page_number >= page.total_page_count.saturating_sub(1);
    // Fixed time bounds do not prevent late arrivals or retention deletes.
    // Require the initial inventory, reduced only if the final total shrank.
    let expected_records = initial_total.min(page.total_element_count);
    if (done && distinct_records < expected_records) || (!done && count == 0) {
        return Err(invalid_history(
            "system-log history is incomplete for its page totals",
        ));
    }
    Ok(done)
}

struct History {
    query: EventHistoryQuery,
    start: i64,
    end: i64,
    /// Hours from now back to `start`. The legacy endpoint only counts
    /// back from now, so a window that ends in the past is asked for whole
    /// and the rows after `end` are dropped as they arrive.
    legacy_within_hours: u32,
    events: RetainedEvents,
    ids: HashSet<EntityId>,
}

impl History {
    fn new(query: EventHistoryQuery) -> Self {
        let now = Timestamp::now().as_millisecond();
        let end = query.until.map_or(now, |until| unix_millis(until).min(now));
        let start = end
            .saturating_sub(i64::from(query.within_hours) * 3_600_000)
            .max(0);
        let legacy_within_hours = if query.until.is_none() {
            query.within_hours
        } else {
            u32::try_from((now - start).max(0).unsigned_abs().div_ceil(3_600_000))
                .unwrap_or(u32::MAX)
        };
        Self {
            query,
            start,
            end,
            legacy_within_hours,
            events: RetainedEvents::new(query.limit),
            ids: HashSet::new(),
        }
    }

    fn push(&mut self, event: Event, firewall: bool) {
        let timestamp = unix_millis(event.timestamp);
        if timestamp < self.start
            || timestamp > self.end
            || (firewall && !self.query.include_firewall)
        {
            return;
        }
        if let Some(id) = &event.id
            && !self.ids.insert(id.clone())
        {
            return;
        }
        self.events.push(event);
    }

    fn full(&self) -> bool {
        self.events.len() >= usize::try_from(self.query.limit).unwrap_or(usize::MAX)
    }

    fn finish(self) -> Vec<Event> {
        self.events.finish()
    }
}

#[cfg(test)]
mod tests;
