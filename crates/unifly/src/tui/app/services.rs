//! App-side work for the Networks screen's service tabs. Every write is
//! checked against what the controller reports afterwards: it can accept
//! a change and not make it, and a toast must not claim otherwise.

mod dns;

use std::sync::Arc;

use color_eyre::eyre::Result;
use tokio::task::AbortHandle;
use tracing::warn;

use unifly_api::model::Voucher;
use unifly_api::store::FailedReads;
use unifly_api::{Command, CommandResult, Controller, CreateVouchersRequest, EntityId};

use super::App;
use super::networks_firewall::accepts_writes;
use crate::tui::action::{Action, Notification, ServiceWrite};
use crate::tui::screen::ScreenId;

/// In-flight work for the service tabs.
#[derive(Default)]
pub(super) struct ServicesState {
    /// The VPN read that is running. There is only ever one, so an older
    /// answer cannot replace a newer one.
    vpn_read: Option<AbortHandle>,
    /// What the screen was last told of the lists that were not read.
    failed_reads: FailedReads,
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

/// Whether the controller kept what a request asked for. A field that was
/// left out is the controller's to fill in.
fn kept<T: Copy + PartialEq>(asked: Option<T>, held: Option<T>) -> bool {
    asked.is_none() || asked == held
}

/// Whether a voucher has every limit `request` asked for.
fn as_asked(request: &CreateVouchersRequest, held: &Voucher) -> bool {
    kept(request.time_limit_minutes, held.time_limit_minutes)
        && kept(request.authorized_guest_limit, held.authorized_guest_limit)
        && kept(request.data_usage_limit_mb, held.data_usage_limit_mb)
        && kept(request.rx_rate_limit_kbps, held.rx_rate_limit_kbps)
        && kept(request.tx_rate_limit_kbps, held.tx_rate_limit_kbps)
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
            Action::ControllerChanged => {
                self.drop_vpn_read();
                self.services.failed_reads = FailedReads::default();
                return Ok(false);
            }
            // The VPNs are not in the store, so a refresh the user asked
            // for reads them again, and so does a new connection. A read
            // from before either starts over.
            Action::Refresh | Action::Connected => {
                if self.drop_vpn_read() {
                    self.fetch_vpns();
                }
                self.forward_to_screen(ScreenId::Networks, action)?;
                return Ok(false);
            }
            Action::Tick => {
                self.report_failed_reads()?;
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

    /// Tell the screen when a list stops or starts being readable. The
    /// store keeps what it had, and publishes no change that would say so.
    fn report_failed_reads(&mut self) -> Result<()> {
        let Some(controller) = &self.controller else {
            return Ok(());
        };
        let failed = controller.store().failed_reads();
        if failed != self.services.failed_reads {
            self.services.failed_reads = failed;
            self.forward_to_screen(ScreenId::Networks, &Action::ServiceReads(failed))?;
            self.needs_redraw = true;
        }
        Ok(())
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

    /// Send the open form's vouchers. The form hears how it went like the
    /// one for a DNS record does.
    fn create_vouchers(&mut self, request: &CreateVouchersRequest) {
        let Some(controller) = self.create_target() else {
            return;
        };
        let request = request.clone();
        let deliveries = self.deliveries();
        tokio::spawn(async move {
            let asked = vouchers(request.count);
            let command = Command::CreateVouchers(request.clone());
            let created = match controller.execute(command).await {
                Ok(CommandResult::Vouchers(created)) => Some(created),
                Ok(_) => None,
                Err(error) => {
                    warn!(%error, "creating vouchers failed");
                    deliveries.send(Action::ServiceCreated(Err(error.to_string())));
                    return;
                }
            };
            let toast = if let Err(error) = controller.refresh_vouchers().await {
                unread(&format!("The controller accepted {asked}"), &error)
            } else if let Some(created) = &created {
                let listed: Vec<Arc<Voucher>> = created
                    .iter()
                    .filter_map(|made| voucher(&controller, &made.id))
                    .collect();
                if u32::try_from(listed.len()) != Ok(request.count) {
                    Notification::warning(format!(
                        "The controller accepted {asked}, but lists {} of them",
                        listed.len()
                    ))
                } else if listed.iter().all(|held| as_asked(&request, held)) {
                    Notification::success(format!("Created {asked}"))
                } else {
                    Notification::warning(format!(
                        "The controller added {asked} with other limits than you set. Check \
                         them before handing one out."
                    ))
                }
            } else {
                Notification::warning(format!(
                    "The controller accepted {asked}, but its answer could not be read. Look \
                     for them in the list before adding more."
                ))
            };
            // They are listed newest first, then by code, so this is the
            // topmost of them.
            let first = created
                .into_iter()
                .flatten()
                .min_by(|a, b| a.code.cmp(&b.code));
            deliveries.send(Action::ServiceCreated(Ok(first.map(|made| made.id))));
            deliveries.send(Action::OpFinished {
                progress: None,
                notification: toast,
                write: true,
            });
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

    /// Stop the VPN read that is running. Returns whether there was one.
    fn drop_vpn_read(&mut self) -> bool {
        let read = self.services.vpn_read.take();
        let running = read.filter(|read| !read.is_finished());
        running.inspect(AbortHandle::abort).is_some()
    }

    /// Read the site's VPNs for the Networks screen, unless a read is
    /// running already. A failure is drawn in the tab, never toasted, since
    /// the read repeats on a timer.
    fn fetch_vpns(&mut self) {
        let running = self.services.vpn_read.as_ref();
        if running.is_some_and(|read| !read.is_finished()) {
            return;
        }
        let deliveries = self.deliveries();
        let Some(controller) = self.controller.clone() else {
            deliveries.send(Action::VpnFetched(Err("not connected".into())));
            return;
        };
        let sanitizer = self.sanitizer.clone();
        let read = tokio::spawn(async move {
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
            deliveries.send(Action::VpnFetched(result));
        });
        self.services.vpn_read = Some(read.abort_handle());
    }

    /// Dial a VPN client connection again. The controller answers before
    /// the connection is up, and answers the same when it does nothing, so
    /// the toast says only that it was asked. The tab shows how it goes.
    fn restart_vpn(&mut self, id: &EntityId, name: &str) {
        let Some(controller) = self.controller.clone() else {
            self.show_notification(Notification::error("Not connected"));
            return;
        };
        let command = Command::RestartVpnClientConnection { id: id.clone() };
        let done = format!("Restart requested for {name}");
        let deliveries = self.deliveries();
        self.spawn_op(&format!("Restarting {name}\u{2026}"), async move {
            if let Err(error) = controller.execute(command).await {
                warn!(%error, "restarting a VPN client connection failed");
                return Notification::error(error.to_string());
            }
            deliveries.send(Action::RequestVpn);
            Notification::info(done)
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
        self.deliveries()
            .send(Action::ServiceCreated(Err(refusal.to_owned())));
        None
    }
}

#[cfg(test)]
mod tests;
