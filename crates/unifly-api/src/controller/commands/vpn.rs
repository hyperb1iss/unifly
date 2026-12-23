use crate::command::requests::UpdateWireGuardPeerRequest;
use crate::command::{Command, CommandResult};
use crate::controller::session_queries::common::{redact_sensitive_value, should_redact_field};
use crate::controller::session_queries::unredacted::ensure_unredacted;
use crate::controller::session_queries::vpn::{
    first_non_empty_string, is_remote_access_vpn_server, is_site_to_site_vpn, is_vpn_client_profile,
};
use crate::core_error::CoreError;
use crate::model::EntityId;
use crate::session::SessionClient;
use serde::Serialize;
use serde_json::{Map, Value, json};

use super::{CommandContext, accepted, require_session};

fn require_legacy_id(id: &EntityId) -> Result<&str, CoreError> {
    match id {
        EntityId::Legacy(id) => Ok(id),
        EntityId::Uuid(_) => Err(CoreError::ValidationFailed {
            message: "VPN mutations require a legacy string id".into(),
        }),
    }
}

fn serialize_body<T: Serialize>(value: T, label: &str) -> Result<Value, CoreError> {
    let body = serde_json::to_value(value).map_err(|error| CoreError::ValidationFailed {
        message: format!("invalid {label} payload: {error}"),
    })?;
    ensure_unredacted(&body)?;
    Ok(body)
}

/// The body of a new VPN, which is on unless the request says otherwise.
/// All kinds go to one collection, so it has to be of the kind asked for.
fn new_vpn_body<T: Serialize>(request: T, kind: &Kind) -> Result<Value, CoreError> {
    let mut body = serialize_body(request, kind.name)?;
    if body["purpose"] != kind.purpose {
        return Err(CoreError::ValidationFailed {
            message: format!("a {} has the purpose {}", kind.name, kind.purpose),
        });
    }
    if body.get("enabled").is_none() {
        body["enabled"] = json!(true);
    }
    Ok(body)
}

/// Wrap the first created session record (secrets redacted) as a result.
fn created_record_result(records: &[Value]) -> CommandResult {
    records.first().map_or(CommandResult::Ok, |record| {
        CommandResult::Json(redact_sensitive_value(record))
    })
}

/// A kind of VPN that is one `networkconf` record: what to call it, and
/// how its records are told from LANs and other VPNs.
struct Kind {
    name: &'static str,
    purpose: &'static str,
    holds: fn(&Value) -> bool,
}

const SITE_TO_SITE: Kind = Kind {
    name: "site-to-site VPN",
    purpose: "site-vpn",
    holds: is_site_to_site_vpn,
};
const REMOTE_ACCESS: Kind = Kind {
    name: "remote-access VPN server",
    purpose: "remote-user-vpn",
    holds: is_remote_access_vpn_server,
};
const CLIENT_PROFILE: Kind = Kind {
    name: "VPN client profile",
    purpose: "vpn-client",
    holds: is_vpn_client_profile,
};

fn live_record<'a>(
    entity: &str,
    id: &str,
    records: &'a [Value],
) -> Result<&'a Map<String, Value>, CoreError> {
    records
        .iter()
        .filter_map(Value::as_object)
        .find(|record| first_non_empty_string(record, &["_id", "id"]).as_deref() == Some(id))
        .ok_or_else(|| CoreError::NotFound {
            entity_type: entity.into(),
            identifier: id.into(),
        })
}

/// Refuse a record of another kind. LANs and every VPN share one
/// collection, so an ID alone does not say what a write would change.
fn ensure_kind(kind: &Kind, id: &str, records: &[Value]) -> Result<(), CoreError> {
    let live = live_record(kind.name, id, records)?;
    if (kind.holds)(&Value::Object(live.clone())) {
        return Ok(());
    }
    Err(CoreError::ValidationFailed {
        message: format!("{id} is another kind of network, not a {}", kind.name),
    })
}

/// Complete an update with what it leaves out and must not change: whether
/// the VPN is on, and its secrets, which no read shows.
fn keep_omitted(
    entity: &str,
    id: &str,
    records: &[Value],
    update: &mut Value,
) -> Result<(), CoreError> {
    let live = live_record(entity, id, records)?;
    // A key belongs to its VPN type, and a private key to its public key.
    // Whose either is when the record does not say is unknown.
    let changes = |key: &str| {
        update
            .get(key)
            .is_some_and(|sent| live.get(key) != Some(sent))
    };
    let held_type = first_non_empty_string(live, &["vpn_type", "type"]);
    let retyped = update
        .get("vpn_type")
        .is_some_and(|sent| sent.as_str() != held_type.as_deref());
    let rekeyed = changes("public_key");
    for (key, held) in live {
        let keep = key == "enabled"
            || (should_redact_field(key) && !retyped && !(rekeyed && key == "private_key"));
        if !keep || update.get(key).is_some() {
            continue;
        }
        let kept = json!({ key.as_str(): held });
        ensure_unredacted(&kept).map_err(|_| CoreError::ValidationFailed {
            message: format!("the controller hides {key}; put its value in the update to keep it"),
        })?;
        update[key.as_str()] = held.clone();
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
    keep_omitted("WireGuard peer", peer_id, &peers, &mut body)?;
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
    kind: &Kind,
) -> Result<CommandResult, CoreError> {
    let id = require_legacy_id(id)?;
    let mut body = serialize_body(update, kind.name)?;
    let records = session.list_network_conf().await?;
    ensure_kind(kind, id, &records)?;
    let mut updated = live_record(kind.name, id, &records)?.clone();
    updated.extend(body.as_object().cloned().unwrap_or_default());
    if !(kind.holds)(&Value::Object(updated)) {
        return Err(CoreError::ValidationFailed {
            message: format!(
                "an update cannot turn a {} into another kind of VPN",
                kind.name
            ),
        });
    }
    keep_omitted(kind.name, id, &records, &mut body)?;
    session.update_network_conf(id, &body).await?;
    Ok(CommandResult::Ok)
}

async fn delete_vpn_record(
    session: &SessionClient,
    id: &EntityId,
    kind: &Kind,
) -> Result<CommandResult, CoreError> {
    let id = require_legacy_id(id)?;
    ensure_kind(kind, id, &session.list_network_conf().await?)?;
    session.delete_network_conf(id).await?;
    Ok(CommandResult::Ok)
}

pub(super) async fn route(ctx: &CommandContext, cmd: Command) -> Result<CommandResult, CoreError> {
    let session = ctx.session.as_ref();

    match cmd {
        Command::CreateSiteToSiteVpn(req) => {
            let session = require_session(session)?;
            let body = new_vpn_body(req, &SITE_TO_SITE)?;
            let created = accepted(session.create_network_conf(&body).await)?;
            Ok(created_record_result(&created.unwrap_or_default()))
        }
        Command::UpdateSiteToSiteVpn { id, update } => {
            update_vpn_record(require_session(session)?, &id, update, &SITE_TO_SITE).await
        }
        Command::CreateRemoteAccessVpnServer(req) => {
            let session = require_session(session)?;
            let body = new_vpn_body(req, &REMOTE_ACCESS)?;
            let created = accepted(session.create_network_conf(&body).await)?;
            Ok(created_record_result(&created.unwrap_or_default()))
        }
        Command::UpdateRemoteAccessVpnServer { id, update } => {
            update_vpn_record(require_session(session)?, &id, update, &REMOTE_ACCESS).await
        }
        Command::CreateVpnClientProfile(req) => {
            let session = require_session(session)?;
            let body = new_vpn_body(req, &CLIENT_PROFILE)?;
            let created = accepted(session.create_network_conf(&body).await)?;
            Ok(created_record_result(&created.unwrap_or_default()))
        }
        Command::UpdateVpnClientProfile { id, update } => {
            update_vpn_record(require_session(session)?, &id, update, &CLIENT_PROFILE).await
        }
        Command::CreateWireGuardPeer { server_id, peer } => {
            let session = require_session(session)?;
            let body = serialize_body(vec![peer], "WireGuard peer")?;
            let server = require_legacy_id(&server_id)?;
            let created = accepted(session.create_wireguard_peers(server, &body).await)?;
            // The batch endpoint answers with an array of created peers;
            // unwrap it so the caller gets the peer record, not the envelope.
            Ok(match created {
                Some(Value::Array(items)) => created_record_result(&items),
                Some(other) => created_record_result(&[other]),
                None => CommandResult::Ok,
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
        Command::DeleteSiteToSiteVpn { id } => {
            delete_vpn_record(require_session(session)?, &id, &SITE_TO_SITE).await
        }
        Command::DeleteRemoteAccessVpnServer { id } => {
            delete_vpn_record(require_session(session)?, &id, &REMOTE_ACCESS).await
        }
        Command::DeleteVpnClientProfile { id } => {
            delete_vpn_record(require_session(session)?, &id, &CLIENT_PROFILE).await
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
