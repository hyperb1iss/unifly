//! App-side work for the Networks screen's service tabs. Every write is
//! checked against what the controller reports afterwards: it can accept
//! a change and not make it, and a toast must not claim otherwise.

use std::sync::Arc;

use color_eyre::eyre::Result;
use tracing::warn;

use unifly_api::model::{DnsPolicy, Voucher};
use unifly_api::{
    Command, CommandResult, Controller, CreateDnsPolicyRequest, CreateVouchersRequest, EntityId,
    UpdateDnsPolicyRequest,
};

use super::App;
use super::networks_firewall::accepts_writes;
use crate::tui::action::{Action, Notification, ServiceWrite};
use crate::tui::screen::ScreenId;
use crate::tui::screens::networks::dns_record_name;

fn dns_record(controller: &Controller, id: &EntityId) -> Option<Arc<DnsPolicy>> {
    controller
        .dns_policies_snapshot()
        .iter()
        .find(|record| &record.id == id)
        .cloned()
}

fn voucher(controller: &Controller, id: &EntityId) -> Option<Arc<Voucher>> {
    controller
        .vouchers_snapshot()
        .iter()
        .find(|voucher| &voucher.id == id)
        .cloned()
}

fn vouchers(count: u32) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} voucher{plural}")
}

/// What to say when a write went through and reading its result did not.
fn unread(what: &str, error: &unifly_api::CoreError) -> Notification {
    warn!(%error, "refresh after a service write failed");
    Notification::warning(format!(
        "{what}, but the result could not be read back: {error}"
    ))
}

impl App {
    pub(super) fn handle_services_action(&mut self, action: &Action) -> Result<bool> {
        match action {
            Action::DnsPoliciesUpdated(_) | Action::VouchersUpdated(_) | Action::VpnFetched(_) => {
                self.index_update(action);
                self.forward_to_screen(ScreenId::Networks, action)?;
            }
            // Whatever is still running was asked of the controller that
            // just went.
            Action::ControllerChanged => {
                self.notices.abandon_work();
                return Ok(false);
            }
            // The VPNs are not in the store, so a refresh the user asked
            // for reads them again, and so does a new connection.
            Action::Refresh | Action::Connected => {
                self.forward_to_screen(ScreenId::Networks, action)?;
                return Ok(false);
            }
            Action::RequestVpn => self.fetch_vpns(),
            Action::ServiceWrite(write) => match write {
                ServiceWrite::SetDnsEnabled { id, on } => self.set_dns_enabled(id, *on),
                ServiceWrite::DeleteDns(id) => self.delete_dns_record(id),
                ServiceWrite::CreateDns(request) => {
                    // The form locks while the controller has its draft.
                    self.forward_to_screen(ScreenId::Networks, action)?;
                    self.create_dns_record(request);
                }
                ServiceWrite::CreateVouchers(request) => {
                    self.forward_to_screen(ScreenId::Networks, action)?;
                    self.create_vouchers(request);
                }
                ServiceWrite::DeleteVoucher(id) => self.delete_voucher(id),
                ServiceWrite::RestartVpn { id, name } => {
                    // The screen reads the state often until it settles.
                    self.forward_to_screen(ScreenId::Networks, action)?;
                    self.restart_vpn(id, name);
                }
            },
            // The form draws the failure, so it is sanitized like a toast.
            Action::ServiceCreated(result) => {
                // The cursor goes to the new entry, so the screen has to
                // hold it by now, not whenever the data bridge delivers it.
                if result.is_ok() {
                    self.hand_over_services()?;
                }
                let shown = result.clone().map_err(|error| self.shown_text(&error));
                self.forward_to_screen(ScreenId::Networks, &Action::ServiceCreated(shown))?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// What sends an answer from the controller in use now. One that comes
    /// after a switch to another controller is dropped.
    pub(super) fn reply(&self) -> impl Fn(Action) + Send + Sync + 'static {
        let fenced = self.fenced();
        let tx = self.action_tx.clone();
        move |answer| {
            let _ = tx.send(fenced(answer));
        }
    }

    /// Give the screens the store's DNS records and vouchers.
    fn hand_over_services(&mut self) -> Result<()> {
        let Some(controller) = &self.controller else {
            return Ok(());
        };
        let mut records = controller.dns_policies_snapshot();
        let mut vouchers = controller.vouchers_snapshot();
        if let Some(sanitizer) = &self.sanitizer {
            records = sanitizer.sanitize_dns_policies(&records);
            vouchers = sanitizer.sanitize_vouchers(&vouchers);
        }
        self.process_action(&Action::DnsPoliciesUpdated(records))?;
        self.process_action(&Action::VouchersUpdated(vouchers))
    }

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

    fn set_dns_enabled(&mut self, id: &EntityId, on: bool) {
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

    fn delete_dns_record(&mut self, id: &EntityId) {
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
    /// [`Action::ServiceCreated`]: it closes over the new record, or keeps
    /// the draft with the reason.
    fn create_dns_record(&mut self, request: &CreateDnsPolicyRequest) {
        let Some(controller) = self.create_target() else {
            return;
        };
        let name = self.shown_text(&request.name);
        let command = Command::CreateDnsPolicy(request.clone());
        let reply = self.reply();
        tokio::spawn(async move {
            let created = match controller.execute(command).await {
                Ok(CommandResult::DnsPolicy(record)) => Some(record.id),
                Ok(_) => None,
                Err(error) => {
                    warn!(%error, "creating a DNS record failed");
                    reply(Action::ServiceCreated(Err(error.to_string())));
                    return;
                }
            };
            let toast = match controller.refresh_dns_policies().await {
                Err(error) => unread(&format!("{name} was created"), &error),
                Ok(()) => match &created {
                    Some(id) if dns_record(&controller, id).is_none() => Notification::warning(
                        format!("The controller accepted {name}, but does not list it"),
                    ),
                    _ => Notification::success(format!("Created {name}")),
                },
            };
            reply(Action::ServiceCreated(Ok(created)));
            reply(Action::Notify(toast));
        });
    }

    /// Send the open form's vouchers. The form hears how it went like the
    /// one for a DNS record does.
    fn create_vouchers(&mut self, request: &CreateVouchersRequest) {
        let Some(controller) = self.create_target() else {
            return;
        };
        let asked = request.count;
        let command = Command::CreateVouchers(request.clone());
        let reply = self.reply();
        tokio::spawn(async move {
            let created = match controller.execute(command).await {
                Ok(CommandResult::Vouchers(created)) => created,
                Ok(_) => Vec::new(),
                Err(error) => {
                    warn!(%error, "creating vouchers failed");
                    reply(Action::ServiceCreated(Err(error.to_string())));
                    return;
                }
            };
            let toast = if let Err(error) = controller.refresh_vouchers().await {
                unread(&format!("{} created", vouchers(asked)), &error)
            } else {
                let listed = created
                    .iter()
                    .filter(|made| voucher(&controller, &made.id).is_some())
                    .count();
                if u32::try_from(listed) == Ok(asked) {
                    Notification::success(format!("Created {}", vouchers(asked)))
                } else {
                    Notification::warning(format!(
                        "The controller accepted {}, but lists {listed} of them",
                        vouchers(asked)
                    ))
                }
            };
            // They are listed newest first, then by code, so this is the
            // topmost of them.
            let first = created.into_iter().min_by(|a, b| a.code.cmp(&b.code));
            reply(Action::ServiceCreated(Ok(first.map(|made| made.id))));
            reply(Action::Notify(toast));
        });
    }

    /// Delete a voucher. The toasts name it by its note: its code would
    /// stay in the notification history and, on a failure, in the log.
    fn delete_voucher(&mut self, id: &EntityId) {
        let Some(controller) = self.controller.clone() else {
            self.show_notification(Notification::error("Not connected"));
            return;
        };
        let Some(held) = voucher(&controller, id) else {
            self.report_gone("That voucher");
            return;
        };
        let note = match &self.sanitizer {
            Some(sanitizer) => sanitizer.sanitize_voucher(&held).name,
            None => held.name.clone(),
        };
        // One made without a note is noted down as "Voucher".
        let name = match note.filter(|note| !note.is_empty() && note != "Voucher") {
            Some(note) => format!("the {note} voucher"),
            None => "the voucher".to_owned(),
        };
        let id = id.clone();
        self.spawn_op(&format!("Deleting {name}\u{2026}"), async move {
            let command = Command::DeleteVoucher { id: id.clone() };
            if let Err(error) = controller.execute(command).await {
                warn!(%error, "deleting a voucher failed");
                return Notification::error(error.to_string());
            }
            if let Err(error) = controller.refresh_vouchers().await {
                return unread(&format!("Deleting {name} was sent"), &error);
            }
            if voucher(&controller, &id).is_some() {
                return Notification::error(format!(
                    "The controller accepted the delete, but {name} is still there"
                ));
            }
            Notification::success(format!("Deleted {name}"))
        });
    }

    /// Read the site's VPNs for the Networks screen. A failure is drawn in
    /// the tab, never toasted, since the read repeats on a timer.
    fn fetch_vpns(&self) {
        let reply = self.reply();
        let Some(controller) = self.controller.clone() else {
            reply(Action::VpnFetched(Err("not connected".into())));
            return;
        };
        let sanitizer = self.sanitizer.clone();
        tokio::spawn(async move {
            let read = controller.vpn_inventory().await;
            let result = match (&read, sanitizer.as_deref()) {
                (Ok(vpn), Some(sanitizer)) => Ok(Arc::new(sanitizer.sanitize_vpn_inventory(vpn))),
                (Ok(vpn), None) => Ok(Arc::new(vpn.clone())),
                (Err(error), sanitizer) => {
                    warn!(%error, "reading the VPNs failed");
                    let error = error.to_string();
                    Err(sanitizer.map_or(error.clone(), |s| s.sanitize_text(&error)))
                }
            };
            reply(Action::VpnFetched(result));
        });
    }

    /// Dial a VPN client connection again. The controller answers before
    /// the connection is up, so the toast says it was asked, and the tab
    /// shows how it goes.
    fn restart_vpn(&mut self, id: &EntityId, name: &str) {
        let Some(controller) = self.controller.clone() else {
            self.show_notification(Notification::error("Not connected"));
            return;
        };
        let command = Command::RestartVpnClientConnection { id: id.clone() };
        let done = format!("{name} is reconnecting");
        let reply = self.reply();
        self.spawn_op(&format!("Restarting {name}\u{2026}"), async move {
            if let Err(error) = controller.execute(command).await {
                warn!(%error, "restarting a VPN client connection failed");
                return Notification::error(error.to_string());
            }
            reply(Action::RequestVpn);
            Notification::success(done)
        });
    }

    /// The controller a create form's draft goes to. Without one that
    /// takes writes, the form hears why nothing was sent.
    fn create_target(&self) -> Option<Controller> {
        let refusal = match &self.controller {
            Some(controller) if accepts_writes(controller) => return Some(controller.clone()),
            Some(_) => "The controller is not connected, so nothing was sent",
            None => "Not connected to a controller",
        };
        self.reply()(Action::ServiceCreated(Err(refusal.to_owned())));
        None
    }
}

#[cfg(test)]
mod tests;
