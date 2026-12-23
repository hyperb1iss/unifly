//! The DNS sub-tab: the site's local records and forwarded domains, with
//! a switch, a delete, and a form for adding one.

pub(super) mod form;
mod render;

use std::net::IpAddr;
use std::sync::Arc;

use crossterm::event::KeyCode;
use unifly_api::model::{DnsPolicy, DnsPolicyType, EntityOrigin};
use unifly_api::{CreateDnsPolicyRequest, EntityId};

use crate::tui::action::{Action, ConfirmRequest, Notification, ServiceWrite};
use crate::tui::copy::Copyable;

use super::NetworksScreen;
use super::form::OpenForm;
use super::list::Listed;
use super::offer::Offer;
use super::state::format_lease_time;

use self::form::DnsForm;

/// The name a record answers for. An SRV record's is its service and
/// transport ahead of the domain, which is what a client looks up.
pub(crate) fn owner_name(record: &DnsPolicy) -> String {
    match (&record.service, &record.protocol) {
        (Some(service), Some(protocol)) => format!("{service}.{protocol}.{}", record.domain),
        _ => record.domain.clone(),
    }
}

/// What a record answers with, as one line.
pub(crate) fn answer(record: &DnsPolicy) -> String {
    match (&record.server_domain, record.port) {
        (Some(server), Some(port)) => format!("{server}:{port}"),
        (Some(server), None) => server.clone(),
        _ => record.value.clone(),
    }
}

/// Whether the controller holds what a request asked for in a field it may
/// leave out. A name is the same in any case and with or without the root's
/// dot, and an address can be spelled in several ways.
pub(crate) fn same_text(asked: Option<&String>, held: Option<&String>) -> bool {
    let spelled = |text: &String| {
        text.parse::<IpAddr>().map_or_else(
            |_| text.trim_end_matches('.').to_ascii_lowercase(),
            |address| address.to_string(),
        )
    };
    asked.is_none_or(|asked| held.is_some_and(|held| spelled(asked) == spelled(held)))
}

/// Whether `record` answers with what `request` asks it to.
pub(crate) fn same_answer(request: &CreateDnsPolicyRequest, record: &DnsPolicy) -> bool {
    let answer = record.server_domain.as_ref().unwrap_or(&record.value);
    if request.policy_type == DnsPolicyType::TxtRecord {
        // Every letter of a text counts. Quotes around it are not part of it.
        let asked = request.value.as_deref().unwrap_or_default();
        return asked.trim_matches('"') == answer.trim_matches('"');
    }
    same_text(request.value.as_ref(), Some(answer))
}

/// Why `request` would add nothing: one of the records there answers the
/// same already.
pub(crate) fn repeated(
    request: &CreateDnsPolicyRequest,
    existing: &[Arc<DnsPolicy>],
) -> Option<String> {
    let record = existing.iter().find(|record| {
        record.policy_type == request.policy_type
            && same_text(request.domain.as_ref(), Some(&record.domain))
            && same_answer(request, record)
            && same_text(request.service.as_ref(), record.service.as_ref())
            && same_text(request.protocol.as_ref(), record.protocol.as_ref())
            && (request.port.is_none() || request.port == record.port)
    })?;
    Some(format!(
        "{} already answers with {}",
        owner_name(record),
        answer(record)
    ))
}

/// The name a record answers for, then what it answers.
pub(super) fn copyable(record: &DnsPolicy) -> Vec<Copyable> {
    vec![
        Copyable::new("name", owner_name(record)),
        Copyable::new("answer", answer(record)),
    ]
}

/// Why a record that is not an admin's cannot be changed.
fn fixed(record: &DnsPolicy) -> Option<&'static str> {
    match record.origin? {
        EntityOrigin::UserDefined => None,
        EntityOrigin::SystemDefined | EntityOrigin::Derived | EntityOrigin::Orchestrated => {
            Some("is managed by the controller and cannot be changed")
        }
    }
}

impl Listed for DnsPolicy {
    fn id(&self) -> &EntityId {
        &self.id
    }

    fn matches(&self, query: &str) -> bool {
        // A whole address matches however it is written.
        let same_address = query
            .parse::<IpAddr>()
            .is_ok_and(|wanted| self.value.parse::<IpAddr>() == Ok(wanted));
        same_address
            || self.policy_type.to_string().to_lowercase() == query
            || [owner_name(self), answer(self)]
                .iter()
                .any(|text| text.to_lowercase().contains(query))
    }
}

impl NetworksScreen {
    pub(super) fn handle_dns_key(&mut self, key: KeyCode) -> Option<Action> {
        match key {
            KeyCode::Char('c') => {
                if self.dns.all().is_empty()
                    && self.access.is_some_and(|access| !access.integration)
                {
                    return Some(Action::Notify(Notification::warning(
                        "Adding a DNS record needs the Integration API: add an API key to this \
                         profile",
                    )));
                }
                self.form = Some(OpenForm::Dns(DnsForm::new()));
                None
            }
            KeyCode::Char('E') => self.confirm_dns_switch(),
            KeyCode::Char('D') => self.confirm_dns_delete(),
            _ => None,
        }
    }

    /// The selected record, or why it takes no change.
    fn changeable_record(&self) -> Option<Result<&DnsPolicy, Action>> {
        let record = self.dns.selected()?;
        Some(match fixed(record) {
            Some(reason) => Err(Action::Notify(Notification::warning(format!(
                "{} {reason}",
                owner_name(record)
            )))),
            None => Ok(record),
        })
    }

    fn confirm_dns_switch(&self) -> Option<Action> {
        let record = match self.changeable_record()? {
            Ok(record) => record,
            Err(refusal) => return Some(refusal),
        };
        let name = owner_name(record);
        let forward = record.policy_type == DnsPolicyType::ForwardDomain;
        let (question, cost) = match (record.enabled, forward) {
            (true, false) => (
                format!("Disable {} record {name}?", record.policy_type),
                record.ttl_seconds.filter(|ttl| *ttl > 0).map_or_else(
                    || "The gateway stops answering for it.".to_owned(),
                    |ttl| {
                        format!(
                            "The gateway stops answering for it. Clients keep the last answer \
                             for up to {}.",
                            format_lease_time(ttl.into())
                        )
                    },
                ),
            ),
            (false, false) => (
                format!("Enable {} record {name}?", record.policy_type),
                format!("The gateway starts answering with {}.", answer(record)),
            ),
            (true, true) => (
                format!("Stop forwarding {name}?"),
                "Lookups for it go to the usual DNS servers again.".to_owned(),
            ),
            (false, true) => (
                format!("Forward {name} again?"),
                format!("Lookups for it go to {}.", answer(record)),
            ),
        };
        let write = ServiceWrite::SetDnsEnabled {
            id: record.id.clone(),
            on: !record.enabled,
        };
        Some(Action::ShowConfirm(
            ConfirmRequest::new(question, Action::ServiceWrite(write)).detail(cost),
        ))
    }

    fn confirm_dns_delete(&self) -> Option<Action> {
        let record = match self.changeable_record()? {
            Ok(record) => record,
            Err(refusal) => return Some(refusal),
        };
        let what = if record.policy_type == DnsPolicyType::ForwardDomain {
            "forwarding for".to_owned()
        } else {
            format!("{} record", record.policy_type)
        };
        Some(Action::ShowConfirm(
            ConfirmRequest::new(
                format!("Delete {what} {}?", owner_name(record)),
                Action::ServiceWrite(ServiceWrite::DeleteDns(record.id.clone())),
            )
            .detail(format!(
                "It answers with {} today. This cannot be undone.",
                answer(record)
            )),
        ))
    }

    /// What the keys do for the selected record.
    pub(super) fn dns_offers(&self) -> Vec<Offer> {
        let mut offers = Vec::new();
        let ours = self.dns.selected().filter(|record| fixed(record).is_none());
        if let Some(record) = ours {
            let label = if record.enabled { "disable" } else { "enable" };
            offers.push(Offer::letter(1, "E", label, "Enable / disable"));
        }
        let can_create =
            !self.dns.all().is_empty() || self.access.is_some_and(|access| access.integration);
        if can_create {
            offers.push(Offer::letter(2, "c", "new", "Add a DNS record"));
        }
        if ours.is_some() {
            offers.push(Offer::letter(3, "D", "delete", "Delete the record"));
        }
        offers
    }

    pub(super) fn dns_empty_reason(&self) -> &'static str {
        match self.access {
            None => "Waiting for the controller\u{2026}",
            Some(access) if !access.integration => {
                "DNS records come from the Integration API, which this profile cannot reach. \
                 Add an API key to it to see them."
            }
            Some(_) if self.failed_reads.dns_policies => {
                "DNS records could not be read. Press ^r to try again."
            }
            Some(_) => "No local DNS records on this site. Press c to add one.",
        }
    }

    /// Send the draft of a new record. One that cannot be sent stays open
    /// with the reason on the field to fix.
    pub(super) fn submit_dns(&mut self) -> Option<Action> {
        let Some(OpenForm::Dns(form)) = self.form.as_mut() else {
            return None;
        };
        let request = form.submit(self.dns.all())?;
        Some(Action::ServiceWrite(ServiceWrite::CreateDns(Box::new(
            request,
        ))))
    }
}

#[cfg(test)]
mod tests;
