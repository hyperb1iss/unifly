use crate::command::requests::UpdateWireGuardPeerRequest;
use crate::command::{Command, CommandResult};
use crate::controller::session_queries::common::{redact_sensitive_value, should_redact_field};
use crate::controller::session_queries::unredacted::ensure_unredacted;
use crate::core_error::CoreError;
use crate::model::EntityId;
use crate::session::SessionClient;
use serde::Serialize;
use serde_json::json;

use super::{CommandContext, require_session};

fn require_legacy_id(id: &EntityId) -> Result<&str, CoreError> {
    match id {
        EntityId::Legacy(id) => Ok(id),
        EntityId::Uuid(_) => Err(CoreError::ValidationFailed {
            message: "VPN mutations require a legacy string id".into(),
        }),
    }
}

fn serialize_body<T: Serialize>(value: T, label: &str) -> Result<serde_json::Value, CoreError> {
    let body = serde_json::to_value(value).map_err(|error| CoreError::ValidationFailed {
        message: format!("invalid {label} payload: {error}"),
    })?;
    ensure_unredacted(&body)?;
    Ok(body)
}

/// Wrap the first created session record (secrets redacted) as a result.
fn created_record_result(records: &[serde_json::Value]) -> CommandResult {
    records.first().map_or(CommandResult::Ok, |record| {
        CommandResult::Json(redact_sensitive_value(record))
    })
}

/// Complete an update with the secrets it leaves out. A read shows no
/// secret to send back, and an update must not lose one for that.
fn keep_omitted_secrets(
    entity: &str,
    id: &str,
    records: &[serde_json::Value],
    update: &mut serde_json::Value,
) -> Result<(), CoreError> {
    let live = records
        .iter()
        .find(|record| record.get("_id").and_then(serde_json::Value::as_str) == Some(id))
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| CoreError::NotFound {
            entity_type: entity.into(),
            identifier: id.into(),
        })?;
    for (key, held) in live {
        if should_redact_field(key) && update.get(key).is_none() {
            update[key.as_str()] = held.clone();
        }
    }
    Ok(())
}

async fn update_peer(
    session: &SessionClient,
    server_id: &str,
    peer_id: &str,
    update: UpdateWireGuardPeerRequest,
) -> Result<CommandResult, CoreError> {
    let mut body = serialize_body(update, "WireGuard peer")?;
    let peers = session.list_wireguard_peers(server_id).await?;
    keep_omitted_secrets("WireGuard peer", peer_id, &peers, &mut body)?;
    body["_id"] = json!(peer_id);
    session
        .update_wireguard_peers(server_id, &json!([body]))
        .await?;
    Ok(CommandResult::Ok)
}

async fn update_vpn_record(
    session: &SessionClient,
    id: &EntityId,
    update: impl Serialize,
    label: &str,
) -> Result<CommandResult, CoreError> {
    let id = require_legacy_id(id)?;
    let mut body = serialize_body(update, label)?;
    let records = session.list_network_conf().await?;
    keep_omitted_secrets(label, id, &records, &mut body)?;
    session.update_network_conf(id, &body).await?;
    Ok(CommandResult::Ok)
}

pub(super) async fn route(ctx: &CommandContext, cmd: Command) -> Result<CommandResult, CoreError> {
    let session = ctx.session.as_ref();

    match cmd {
        Command::CreateSiteToSiteVpn(req) => {
            let session = require_session(session)?;
            let body = serialize_body(req, "site-to-site VPN")?;
            let created = session.create_network_conf(&body).await?;
            Ok(created_record_result(&created))
        }
        Command::UpdateSiteToSiteVpn { id, update } => {
            update_vpn_record(require_session(session)?, &id, update, "site-to-site VPN").await
        }
        Command::CreateRemoteAccessVpnServer(req) => {
            let session = require_session(session)?;
            let body = serialize_body(req, "remote-access VPN server")?;
            let created = session.create_network_conf(&body).await?;
            Ok(created_record_result(&created))
        }
        Command::UpdateRemoteAccessVpnServer { id, update } => {
            update_vpn_record(
                require_session(session)?,
                &id,
                update,
                "remote-access VPN server",
            )
            .await
        }
        Command::CreateVpnClientProfile(req) => {
            let session = require_session(session)?;
            let body = serialize_body(req, "VPN client profile")?;
            let created = session.create_network_conf(&body).await?;
            Ok(created_record_result(&created))
        }
        Command::UpdateVpnClientProfile { id, update } => {
            update_vpn_record(require_session(session)?, &id, update, "VPN client profile").await
        }
        Command::CreateWireGuardPeer { server_id, peer } => {
            let session = require_session(session)?;
            let body = serialize_body(vec![peer], "WireGuard peer")?;
            let created = session
                .create_wireguard_peers(require_legacy_id(&server_id)?, &body)
                .await?;
            // The batch endpoint answers with an array of created peers;
            // unwrap it so the caller gets the peer record, not the envelope.
            Ok(match created {
                serde_json::Value::Array(items) => created_record_result(&items),
                other => created_record_result(&[other]),
            })
        }
        Command::UpdateWireGuardPeer {
            server_id,
            peer_id,
            update,
        } => {
            let session = require_session(session)?;
            update_peer(
                session,
                require_legacy_id(&server_id)?,
                require_legacy_id(&peer_id)?,
                update,
            )
            .await
        }
        Command::DeleteSiteToSiteVpn { id }
        | Command::DeleteRemoteAccessVpnServer { id }
        | Command::DeleteVpnClientProfile { id } => {
            let session = require_session(session)?;
            session.delete_network_conf(require_legacy_id(&id)?).await?;
            Ok(CommandResult::Ok)
        }
        Command::DeleteWireGuardPeer { server_id, peer_id } => {
            let session = require_session(session)?;
            session
                .delete_wireguard_peers(
                    require_legacy_id(&server_id)?,
                    &json!([require_legacy_id(&peer_id)?]),
                )
                .await?;
            Ok(CommandResult::Ok)
        }
        Command::RestartVpnClientConnection { id } => {
            let session = require_session(session)?;
            session
                .restart_vpn_client_connection(require_legacy_id(&id)?)
                .await?;
            Ok(CommandResult::Ok)
        }
        _ => unreachable!("vpn::route received non-VPN command"),
    }
}
