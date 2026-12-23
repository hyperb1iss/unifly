//! App-side work for the Networks and Firewall screens: saving, creating,
//! and deleting a network, and moving a firewall policy.

use color_eyre::eyre::Result;
use serde_json::Value;
use tracing::warn;

use unifly_api::{Command, ConnectionState, Controller, EntityId, UpdateNetworkRequest};

use super::App;
use super::commands::MASKED_NAME;
use crate::tui::action::{Action, ConfirmRequest, Notice, Notification};
use crate::tui::screen::ScreenId;

/// Whether the controller can be sent a write.
///
/// `Reconnecting` counts: it means a periodic refresh failed while the
/// clients and the command processor are still up, so the write is worth
/// sending and reports its own failure if the link is really gone. Only a
/// controller that is not connected at all fails every command at once.
pub(super) fn accepts_writes(controller: &Controller) -> bool {
    state_accepts_writes(&controller.connection_state().borrow())
}

fn state_accepts_writes(state: &ConnectionState) -> bool {
    match state {
        ConnectionState::Connected | ConnectionState::Reconnecting { .. } => true,
        ConnectionState::Disconnected | ConnectionState::Connecting | ConnectionState::Failed => {
            false
        }
    }
}

/// Fetch the controller's data after a write, so the screens show it
/// before anything says it is done. Returns whether the data is current.
pub(super) async fn refresh_after_write(controller: &Controller) -> bool {
    match controller.full_refresh().await {
        Ok(()) => true,
        Err(error) => {
            warn!(%error, "refresh after a write failed");
            false
        }
    }
}

/// What uses a network, as a sentence for the delete confirmation, and
/// whether anything does. The controller reports counts per kind of
/// resource.
fn reference_summary(references: &Value) -> (String, bool) {
    let uses: Vec<String> = references
        .get("referenceResources")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|resource| {
            let count = resource.get("referenceCount")?.as_u64()?;
            let kind = resource.get("resourceType")?.as_str()?;
            let (one, many) = match kind {
                "CLIENT" => ("client", "clients"),
                "DEVICE" => ("device", "devices"),
                "WIFI" => ("WiFi network", "WiFi networks"),
                "NAT_RULE" => ("NAT rule", "NAT rules"),
                "STATIC_ROUTE" => ("static route", "static routes"),
                "OSPF_ROUTE" => ("OSPF route", "OSPF routes"),
                "SD_WAN" => ("SD-WAN link", "SD-WAN links"),
                _ => ("other setting", "other settings"),
            };
            (count > 0).then(|| format!("{count} {}", if count == 1 { one } else { many }))
        })
        .collect();
    if uses.is_empty() {
        ("Nothing uses it. This cannot be undone.".to_owned(), false)
    } else {
        (
            format!(
                "In use by {}. They lose this network. This cannot be undone.",
                uses.join(", ")
            ),
            true,
        )
    }
}

impl App {
    pub(super) fn handle_networks_firewall_action(&mut self, action: &Action) -> Result<bool> {
        match action {
            Action::NetworkSave(_, update)
                if update
                    .name
                    .as_deref()
                    .is_some_and(|name| self.is_masked(name)) =>
            {
                self.forward_to_screen(ScreenId::Networks, action)?;
                self.deliveries()
                    .send(Action::NetworkEditResult(Err(format!(
                        "Not saved: {MASKED_NAME}"
                    ))));
            }
            Action::NetworkSave(id, update) => {
                let name = update.name.clone().unwrap_or_else(|| self.network_name(id));
                self.write_network(
                    action,
                    Command::UpdateNetwork {
                        id: id.clone(),
                        update: self.with_real_addresses((**update).clone()),
                    },
                    format!("Saved {}", self.shown_name(&name)),
                )?;
            }
            Action::NetworkCreate(request) => {
                self.write_network(
                    action,
                    Command::CreateNetwork((**request).clone()),
                    format!("Created network {}", self.shown_name(&request.name)),
                )?;
            }
            // The form draws the failure, so it is sanitized like a toast.
            Action::NetworkEditResult(result) => {
                let shown = result.clone().map_err(|error| self.shown_text(&error));
                self.forward_to_screen(ScreenId::Networks, &Action::NetworkEditResult(shown))?;
            }
            Action::RequestDeleteNetwork(id) => self.request_delete_network(id),
            Action::NetworkDeleteChecked { name, .. } => {
                // The check took a moment, and the user may have moved on.
                // A dialog opened now over a form, a search, or another
                // screen would take the keys typed for that.
                if self.networks_screen_has_the_keys() {
                    self.forward_to_screen(ScreenId::Networks, action)?;
                } else {
                    self.show_notification(Notification::info(format!(
                        "Checked what uses {name}. Press D on it again to delete it."
                    )));
                }
            }
            Action::MovePolicy { policy, plan } => self.move_firewall_policy(policy, plan),
            Action::SetRuleSwitch { id, switch, on } => self.set_rule_switch(id, *switch, *on),
            // The move's own task has already freed the keys.
            Action::PolicyMoveSettled { .. } => {
                self.forward_to_screen(ScreenId::Firewall, action)?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// A network's real name, or its ID when it has left the store.
    fn network_name(&self, id: &EntityId) -> String {
        self.controller
            .as_ref()
            .and_then(|controller| controller.store().network_by_id(id))
            .map_or_else(|| id.to_string(), |network| network.name.clone())
    }

    /// `update` as the controller must get it. A redacting form opens on
    /// stand-ins, and a field edited in part still holds them, so each one
    /// goes back to the address it stands for.
    fn with_real_addresses(&self, mut update: UpdateNetworkRequest) -> UpdateNetworkRequest {
        let Some(sanitizer) = &self.sanitizer else {
            return update;
        };
        let subnet = update.subnet.iter_mut();
        let servers = update
            .dhcp
            .iter_mut()
            .flat_map(|dhcp| &mut dhcp.dns_servers);
        for text in subnet.chain(servers.flatten()) {
            // A subnet is the gateway's address and a prefix length.
            let shown = text.split('/').next().unwrap_or_default().to_owned();
            if let Ok(ip) = shown.parse() {
                let real = sanitizer.real_ip(ip);
                *text = text.replacen(&shown, &real.to_string(), 1);
            }
        }
        update
    }

    /// Send a network create or update for the open form. The form locks
    /// while the controller has it and hears how it went as
    /// [`Action::NetworkEditResult`]: it closes on success and keeps the
    /// draft, with the reason, on failure.
    fn write_network(&mut self, request: &Action, command: Command, done: String) -> Result<()> {
        self.forward_to_screen(ScreenId::Networks, request)?;
        let deliveries = self.deliveries();
        let refused = |reason: &str| {
            deliveries.send(Action::NetworkEditResult(Err(reason.to_owned())));
        };
        let Some(controller) = self.controller.clone() else {
            refused("Not connected to a controller");
            return Ok(());
        };
        if !accepts_writes(&controller) {
            refused("The controller is not connected, so nothing was sent");
            return Ok(());
        }
        tokio::spawn(async move {
            let result = match controller.execute(command).await {
                Ok(_) => {
                    refresh_after_write(&controller).await;
                    Ok(())
                }
                Err(error) => {
                    warn!(%error, "network write failed");
                    Err(error.to_string())
                }
            };
            let saved = result.is_ok();
            deliveries.send(Action::NetworkEditResult(result));
            if saved {
                deliveries.send(Action::Notify(Notification::success(done)));
            }
        });
        Ok(())
    }

    /// Whether a key pressed now goes to the Networks list: it is the
    /// screen in view and no dialog, prompt, search, or overlay is open
    /// over it. The screen itself knows whether its form is.
    fn networks_screen_has_the_keys(&self) -> bool {
        self.active_screen == ScreenId::Networks && !self.keys_held()
    }

    /// Find out what uses a network before asking whether to delete it:
    /// the answer goes in the question. The question itself is opened by
    /// [`Action::NetworkDeleteChecked`], once the check is back.
    fn request_delete_network(&mut self, id: &EntityId) {
        let Some(controller) = self.controller.clone() else {
            self.show_notification(Notification::error("Not connected"));
            return;
        };
        if controller.store().network_by_id(id).is_none() {
            self.report_gone("That network");
            return;
        }
        let name = self.shown_name(&self.network_name(id));
        let checking = self.begin_progress(&format!("Checking what uses {name}\u{2026}"));
        let id = id.clone();
        let deliveries = self.deliveries();
        let sanitizer = self.sanitizer.clone();
        tokio::spawn(async move {
            // The controller refuses to delete a network that is in use
            // unless told to. Yes to a question that listed the uses is
            // that telling; with no uses, or none known, a plain delete
            // is the one that cannot take more than was shown.
            let (detail, force) = match controller.get_network_references(&id).await {
                Ok(references) => reference_summary(&references),
                Err(error) => {
                    warn!(%error, "network reference check failed");
                    let error = error.to_string();
                    let error =
                        sanitizer.map_or_else(|| error.clone(), |s| s.sanitize_text(&error));
                    (
                        format!(
                            "What uses it could not be checked ({error}). The controller \
                             refuses if something does. This cannot be undone."
                        ),
                        false,
                    )
                }
            };
            let delete = Action::Run {
                command: Box::new(Command::DeleteNetwork {
                    id: id.clone(),
                    force,
                }),
                notice: Notice::new(
                    format!("Deleting {name}\u{2026}"),
                    format!("Deleted network {name}"),
                ),
            };
            let confirm =
                ConfirmRequest::new(format!("Delete network {name}?"), delete).detail(detail);
            deliveries.send(Action::DismissToast(checking));
            deliveries.send(Action::NetworkDeleteChecked {
                id,
                name,
                confirm: Box::new(confirm),
            });
        });
    }
}

#[cfg(test)]
mod tests;
