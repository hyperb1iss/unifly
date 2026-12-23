use secrecy::ExposeSecret;
use tabled::Tabled;
use unifly_api::integration_types::{GuestEndResult, HotspotGuest};
use unifly_api::{Controller, EntityId};

use super::util;
use crate::cli::args::{GlobalOpts, GuestCommand};
use crate::cli::{error::CliError, output};
use crate::config::{OsKeyring, SecretStore};

#[derive(Tabled)]
struct Row {
    #[tabled(rename = "ID")]
    id: String,
    #[tabled(rename = "MAC")]
    mac: String,
    #[tabled(rename = "Method")]
    method: String,
    #[tabled(rename = "Voucher")]
    voucher: String,
    #[tabled(rename = "Expires")]
    expires: String,
}

fn row(guest: &HotspotGuest) -> Row {
    let auth = &guest.authorization;
    Row {
        id: guest.id.to_string(),
        mac: guest.mac_address.clone(),
        method: auth.authorization_method.clone(),
        voucher: auth
            .voucher_id
            .map_or_else(|| "-".into(), |v| v.to_string()),
        expires: auth.expires_at.clone(),
    }
}

fn detail(guest: &HotspotGuest) -> String {
    let r = row(guest);
    format!(
        "ID: {}\nMAC: {}\nMethod: {}\nVoucher: {}\nAuthorized: {}\nExpires: {}",
        r.id, r.mac, r.method, r.voucher, guest.authorization.authorized_at, r.expires
    )
}

fn ended(result: &GuestEndResult, global: &GlobalOpts) -> String {
    output::render_single(
        &global.output,
        result,
        |r| {
            format!(
                "Guest devices disconnected: {}",
                r.unauthorized_guest_device_count
            )
        },
        |r| r.unauthorized_guest_device_count.to_string(),
    )
}

fn parse_id(id: String) -> Result<EntityId, CliError> {
    match EntityId::from(id) {
        uuid @ EntityId::Uuid(_) => Ok(uuid),
        _ => Err(CliError::Validation {
            field: "guest".into(),
            reason: "expected an authorization UUID from hotspot guests list".into(),
        }),
    }
}

pub(super) async fn handle(
    controller: &Controller,
    command: GuestCommand,
    global: &GlobalOpts,
) -> Result<(), CliError> {
    let out = match command {
        GuestCommand::List { filter } => {
            let guests = controller.fetch_guests(filter.as_deref()).await?;
            output::render_list(&global.output, &guests, row, |guest| guest.id.to_string())
        }
        GuestCommand::Get { id } => {
            let guest = controller.get_guest(&parse_id(id)?).await?;
            output::render_single(&global.output, &guest, detail, |g| g.id.to_string())
        }
        GuestCommand::End { id } => {
            let id = parse_id(id)?;
            if !util::confirm(&format!("End guest access for {id}?"), global.yes)? {
                return Ok(());
            }
            output::print_after_write(
                &ended(&controller.end_guest(&id).await?, global),
                global.quiet,
            );
            return Ok(());
        }
        GuestCommand::EndMatching { filter } => {
            if filter.trim().is_empty() {
                return Err(CliError::Validation {
                    field: "filter".into(),
                    reason: "a non-empty guest filter is required".into(),
                });
            }
            if !util::confirm(
                &format!("End access for every guest matching {filter:?}?"),
                global.yes,
            )? {
                return Ok(());
            }
            output::print_after_write(
                &ended(&controller.end_guests(&filter).await?, global),
                global.quiet,
            );
            return Ok(());
        }
        GuestCommand::IssuePassword { id } => {
            let id = parse_id(id)?;
            if !util::confirm(
                &format!(
                    "Replace any current WiFi password for guest {id} and save the new one in the OS keyring?"
                ),
                global.yes,
            )? {
                return Ok(());
            }
            return issue(controller, &id, global, &OsKeyring).await;
        }
        GuestCommand::RevokePassword { id } => {
            let id = parse_id(id)?;
            if !util::confirm(
                &format!("Revoke the personal WiFi password for {id}?"),
                global.yes,
            )? {
                return Ok(());
            }
            controller.revoke_guest_password(&id).await?;
            if !global.quiet {
                eprintln!(
                    "Password revoked. Remove any saved copy from the unifly keyring under guest/{id}."
                );
            }
            return Ok(());
        }
    };
    output::print_output(&out, global.quiet)?;
    Ok(())
}

async fn issue(
    controller: &Controller,
    id: &EntityId,
    global: &GlobalOpts,
    store: &(impl SecretStore + Sync),
) -> Result<(), CliError> {
    let key = format!("guest/{id}");
    store.get(&key).map_err(|_| CliError::Validation {
        field: "keyring".into(),
        reason: "cannot access the OS keyring. No password requested".into(),
    })?;
    let result = controller.issue_guest_password(id).await?;
    let secret = result.password.as_ref().filter(|password| !password.expose_secret().is_empty()).ok_or_else(|| CliError::Validation {
        field: "password".into(),
        reason: "controller accepted the request but returned no password. Check the guest in UniFi before retrying".into(),
    })?;
    store.set(&key, secret.expose_secret()).map_err(|_| CliError::Validation {
        field: "keyring".into(),
        reason: format!("password issued but could not be saved. Revoke it with unifly hotspot guests revoke-password {id}"),
    })?;
    let out = output::render_single(
        &global.output,
        &result,
        |p| {
            format!(
                "Saved password for {} in the unifly keyring under {key}",
                p.ssid
            )
        },
        |_| key.clone(),
    );
    output::print_after_write(&out, global.quiet);
    Ok(())
}
