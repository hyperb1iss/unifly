//! DNS records: the switch, the delete, and the create.

use std::net::IpAddr;
use std::sync::Arc;

use tracing::warn;

use unifly_api::model::{DnsPolicy, DnsPolicyType};
use unifly_api::{
    Command, CommandResult, Controller, CreateDnsPolicyRequest, EntityId, UpdateDnsPolicyRequest,
};

use super::{App, kept, unread};
use crate::tui::action::{Action, Notification};
use crate::tui::screens::networks::dns_record_name;

fn dns_record(controller: &Controller, id: &EntityId) -> Option<Arc<DnsPolicy>> {
    controller
        .dns_policies_snapshot()
        .iter()
        .find(|record| &record.id == id)
        .cloned()
}

impl App {
    /// The controller and the record a key was pressed on, or a toast that
    /// says which of them is gone.
    fn dns_target(&mut self, id: &EntityId) -> Option<(Controller, String)> {
        let Some(controller) = self.controller.clone() else {
            self.show_notification(Notification::error("Not connected"));
            return None;
        };
        let Some(record) = dns_record(&controller, id) else {
            self.report_gone("That DNS record");
            return None;
        };
        let name = self.shown_text(&dns_record_name(&record));
        Some((controller, name))
    }

    pub(super) fn set_dns_enabled(&mut self, id: &EntityId, on: bool) {
        let Some((controller, name)) = self.dns_target(id) else {
            return;
        };
        let (doing, done, still) = if on {
            ("Enabling", "Enabled", "disabled")
        } else {
            ("Disabling", "Disabled", "enabled")
        };
        let id = id.clone();
        self.spawn_op(&format!("{doing} {name}\u{2026}"), async move {
            let command = Command::UpdateDnsPolicy {
                id: id.clone(),
                update: UpdateDnsPolicyRequest {
                    enabled: Some(on),
                    ..UpdateDnsPolicyRequest::default()
                },
            };
            if let Err(error) = controller.execute(command).await {
                warn!(%error, "DNS record switch failed");
                return Notification::error(error.to_string());
            }
            if let Err(error) = controller.refresh_dns_policies().await {
                return unread(&format!("The change to {name} was sent"), &error);
            }
            match dns_record(&controller, &id) {
                Some(record) if record.enabled == on => {
                    Notification::success(format!("{done} {name}"))
                }
                Some(_) => Notification::error(format!(
                    "The controller accepted the change, but {name} is still {still}"
                )),
                None => Notification::warning(format!("{name} is no longer on the controller")),
            }
        });
    }

    pub(super) fn delete_dns_record(&mut self, id: &EntityId) {
        let Some((controller, name)) = self.dns_target(id) else {
            return;
        };
        let id = id.clone();
        self.spawn_op(&format!("Deleting {name}\u{2026}"), async move {
            let command = Command::DeleteDnsPolicy { id: id.clone() };
            if let Err(error) = controller.execute(command).await {
                warn!(%error, "deleting a DNS record failed");
                return Notification::error(error.to_string());
            }
            if let Err(error) = controller.refresh_dns_policies().await {
                return unread(&format!("Deleting {name} was sent"), &error);
            }
            if dns_record(&controller, &id).is_some() {
                return Notification::error(format!(
                    "The controller accepted the delete, but {name} is still there"
                ));
            }
            Notification::success(format!("Deleted {name}"))
        });
    }

    /// Send the open form's record. The form hears how it went as
    /// [`Action::ServiceCreated`]: it closes over what the controller
    /// lists, or keeps the draft with the reason.
    pub(super) fn create_dns_record(&mut self, request: &CreateDnsPolicyRequest) {
        let Some(controller) = self.create_target() else {
            return;
        };
        let name = self.shown_text(&request.name);
        let request = request.clone();
        let deliveries = self.deliveries();
        tokio::spawn(async move {
            let command = Command::CreateDnsPolicy(request.clone());
            let answered = match controller.execute(command).await {
                Ok(CommandResult::DnsPolicy(record)) => Some(record.id),
                Ok(_) => None,
                Err(error) => {
                    warn!(%error, "creating a DNS record failed");
                    deliveries.send(Action::ServiceCreated(Err(error.to_string())));
                    return;
                }
            };
            let (listed, toast) = match controller.refresh_dns_policies().await {
                Ok(()) => made(&controller, &request, answered.as_ref(), &name),
                Err(error) => (
                    answered,
                    unread(&format!("The controller accepted {name}"), &error),
                ),
            };
            deliveries.send(Action::ServiceCreated(Ok(listed)));
            deliveries.send(Action::Notify(toast));
        });
    }
}

/// The record a create led to, going by the controller's list, and what to
/// say of it. `answered` is the ID the controller gave it, when its answer
/// could be read.
fn made(
    controller: &Controller,
    request: &CreateDnsPolicyRequest,
    answered: Option<&EntityId>,
    name: &str,
) -> (Option<EntityId>, Notification) {
    let listed = match answered {
        Some(id) => dns_record(controller, id),
        None => controller
            .dns_policies_snapshot()
            .iter()
            .find(|record| differences(request, record).is_empty())
            .cloned(),
    };
    let toast = match &listed {
        Some(record) => match differences(request, record).as_slice() {
            [] => Notification::success(format!("Created {name}")),
            wrong => Notification::warning(format!(
                "The controller added {name} with a different {}",
                wrong.join(" and ")
            )),
        },
        None if answered.is_some() => Notification::warning(format!(
            "The controller accepted {name}, but does not list it"
        )),
        None => Notification::warning(format!(
            "The controller accepted {name}, but its answer could not be read and no such \
             record is listed. Look for it before adding it again."
        )),
    };
    (listed.map(|record| record.id.clone()), toast)
}

/// A name is the same in any case and with or without the root's dot, and
/// an address can be spelled in several ways.
fn spelled(text: &str) -> String {
    text.parse::<IpAddr>().map_or_else(
        |_| text.trim_end_matches('.').to_ascii_lowercase(),
        |address| address.to_string(),
    )
}

/// What of `record` is not as `request` asked.
fn differences(request: &CreateDnsPolicyRequest, record: &DnsPolicy) -> Vec<&'static str> {
    let same = |asked: Option<&String>, held: Option<&String>| {
        asked.is_none_or(|asked| held.is_some_and(|held| spelled(asked) == spelled(held)))
    };
    let answer = record.server_domain.as_ref().unwrap_or(&record.value);
    let same_answer = if request.policy_type == DnsPolicyType::TxtRecord {
        // Every letter of a text counts. Quotes around it are not part of it.
        let asked = request.value.as_deref().unwrap_or_default();
        asked.trim_matches('"') == answer.trim_matches('"')
    } else {
        same(request.value.as_ref(), Some(answer))
    };
    [
        ("type", request.policy_type == record.policy_type),
        ("name", same(request.domain.as_ref(), Some(&record.domain))),
        ("answer", same_answer),
        (
            "service",
            same(request.service.as_ref(), record.service.as_ref()),
        ),
        (
            "transport",
            same(request.protocol.as_ref(), record.protocol.as_ref()),
        ),
        ("port", kept(request.port, record.port)),
        ("priority", kept(request.priority, record.priority)),
        ("weight", kept(request.weight, record.weight)),
        ("TTL", kept(request.ttl_seconds, record.ttl_seconds)),
        ("state", request.enabled == record.enabled),
    ]
    .into_iter()
    .filter_map(|(field, same)| (!same).then_some(field))
    .collect()
}

#[cfg(test)]
mod tests;
