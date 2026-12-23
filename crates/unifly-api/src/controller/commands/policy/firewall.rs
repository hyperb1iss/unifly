use crate::command::{
    ChangePreview, Command, CommandResult, CreateFirewallPolicyRequest, TrafficFilterSpec,
    UpdateFirewallPolicyRequest,
};
use crate::controller::{Controller, integration_site_context};
use crate::core_error::CoreError;
use crate::integration_types::{
    FirewallPolicyCreateUpdate, FirewallPolicyOrdering, FirewallPolicyResponse,
};
use crate::model::{EntityId, FirewallAction};

use super::super::{CommandContext, build_endpoint_json, require_integration, require_uuid};

/// Refuse to call a reorder done when the controller answers it with the
/// policies somewhere else. It may list policies the request did not name.
fn ensure_ordered(
    asked: &FirewallPolicyOrdering,
    kept: &FirewallPolicyOrdering,
) -> Result<(), CoreError> {
    let same = |asked: &[uuid::Uuid], kept: &[uuid::Uuid]| {
        kept.iter().filter(|id| asked.contains(id)).eq(asked)
    };
    if same(&asked.before_system_defined, &kept.before_system_defined)
        && same(&asked.after_system_defined, &kept.after_system_defined)
    {
        return Ok(());
    }
    Err(CoreError::Rejected {
        message: "the controller accepted the new policy order but did not apply it".into(),
    })
}

#[allow(clippy::too_many_lines)]
pub(super) async fn route(ctx: &CommandContext, cmd: Command) -> Result<CommandResult, CoreError> {
    let integration = ctx.integration.as_ref();
    let site_id = ctx.site_id;

    match cmd {
        Command::CreateFirewallPolicy(req) => {
            let (ic, sid) = require_integration(integration, site_id, "CreateFirewallPolicy")?;
            let body = create_body(req)?;
            let resp = ic.create_firewall_policy(&sid, &body).await?;
            if resp.id.is_none() {
                return Err(CoreError::ValidationFailed {
                    message: "firewall policy create response did not include an id".into(),
                });
            }
            Ok(CommandResult::FirewallPolicy(resp.into()))
        }
        Command::UpdateFirewallPolicy { id, update } => {
            let (ic, sid) = require_integration(integration, site_id, "UpdateFirewallPolicy")?;
            let uuid = require_uuid(&id)?;
            update_policy(ic, &sid, &uuid, update).await?;
            Ok(CommandResult::Ok)
        }
        Command::DeleteFirewallPolicy { id } => {
            let (ic, sid) = require_integration(integration, site_id, "DeleteFirewallPolicy")?;
            let uuid = require_uuid(&id)?;
            ic.delete_firewall_policy(&sid, &uuid).await?;
            Ok(CommandResult::Ok)
        }
        Command::PatchFirewallPolicy {
            id,
            enabled,
            logging,
            report_flow_enabled,
        } => {
            let (ic, sid) = require_integration(integration, site_id, "PatchFirewallPolicy")?;
            let uuid = require_uuid(&id)?;
            // The controller's PATCH takes logging and flow reporting
            // only. Sent there, `enabled` is at best ignored, so a change
            // to it replaces the policy with itself instead.
            if enabled.is_some() {
                let update = UpdateFirewallPolicyRequest {
                    enabled,
                    logging_enabled: logging,
                    report_flow_enabled,
                    ..Default::default()
                };
                update_policy(ic, &sid, &uuid, update).await?;
            } else {
                let body = crate::integration_types::FirewallPolicyPatch {
                    logging_enabled: logging,
                    report_flow_enabled,
                };
                ic.patch_firewall_policy(&sid, &uuid, &body).await?;
            }
            Ok(CommandResult::Ok)
        }
        Command::ReorderFirewallPolicies {
            zone_pair,
            before_system_ids,
            after_system_ids,
        } => {
            let (ic, sid) = require_integration(integration, site_id, "ReorderFirewallPolicies")?;
            let source_zone_uuid = require_uuid(&zone_pair.0)?;
            let destination_zone_uuid = require_uuid(&zone_pair.1)?;
            let before: Result<Vec<uuid::Uuid>, _> =
                before_system_ids.iter().map(require_uuid).collect();
            let after: Result<Vec<uuid::Uuid>, _> =
                after_system_ids.iter().map(require_uuid).collect();
            let body = FirewallPolicyOrdering {
                before_system_defined: before?,
                after_system_defined: after?,
            };
            let kept = ic
                .set_firewall_policy_ordering(
                    &sid,
                    &source_zone_uuid,
                    &destination_zone_uuid,
                    &body,
                )
                .await?;
            ensure_ordered(&body, &kept)?;
            Ok(CommandResult::Ok)
        }
        Command::CreateFirewallZone(req) => {
            let (ic, sid) = require_integration(integration, site_id, "CreateFirewallZone")?;
            let network_uuids: Result<Vec<uuid::Uuid>, _> =
                req.network_ids.iter().map(require_uuid).collect();
            let body = crate::integration_types::FirewallZoneCreateUpdate {
                name: req.name,
                network_ids: network_uuids?,
            };
            let created = ic.create_firewall_zone(&sid, &body).await?;
            Ok(CommandResult::FirewallZone(created.into()))
        }
        Command::UpdateFirewallZone { id, update } => {
            let (ic, sid) = require_integration(integration, site_id, "UpdateFirewallZone")?;
            let uuid = require_uuid(&id)?;
            let existing = ic.get_firewall_zone(&sid, &uuid).await?;
            let network_ids = if let Some(ids) = update.network_ids {
                let uuids: Result<Vec<uuid::Uuid>, _> = ids.iter().map(require_uuid).collect();
                uuids?
            } else {
                existing.network_ids
            };
            let body = crate::integration_types::FirewallZoneCreateUpdate {
                name: update.name.unwrap_or(existing.name),
                network_ids,
            };
            ic.update_firewall_zone(&sid, &uuid, &body).await?;
            Ok(CommandResult::Ok)
        }
        Command::DeleteFirewallZone { id } => {
            let (ic, sid) = require_integration(integration, site_id, "DeleteFirewallZone")?;
            let uuid = require_uuid(&id)?;
            ic.delete_firewall_zone(&sid, &uuid).await?;
            Ok(CommandResult::Ok)
        }
        _ => unreachable!("firewall::route received non-firewall command"),
    }
}

impl Controller {
    /// Prepare the POST body without creating a policy.
    pub fn preview_firewall_policy_create(
        req: CreateFirewallPolicyRequest,
    ) -> Result<ChangePreview, CoreError> {
        Ok(ChangePreview {
            before: None,
            after: policy_json(create_body(req)?)?,
        })
    }

    /// Read the policy and prepare the same full replacement as an update.
    pub async fn preview_firewall_policy_update(
        &self,
        id: &EntityId,
        update: UpdateFirewallPolicyRequest,
    ) -> Result<ChangePreview, CoreError> {
        let uuid = require_uuid(id)?;
        let (client, site) =
            integration_site_context(self, "preview_firewall_policy_update").await?;
        let existing = client.get_firewall_policy(&site, &uuid).await?;
        let mut before = policy_json(&existing)?;
        if let Some(fields) = before.as_object_mut() {
            fields.retain(|key, value| {
                !(matches!(key.as_str(), "id" | "index" | "metadata")
                    || (key == "description" && value.is_null()))
            });
        }
        Ok(ChangePreview {
            before: Some(before),
            after: policy_json(update_body(existing, update)?)?,
        })
    }
}

fn policy_json(value: impl serde::Serialize) -> Result<serde_json::Value, CoreError> {
    serde_json::to_value(value).map_err(|error| CoreError::ValidationFailed {
        message: format!("invalid firewall policy: {error}"),
    })
}

fn action_name(action: FirewallAction) -> &'static str {
    match action {
        FirewallAction::Allow => "ALLOW",
        FirewallAction::Block => "BLOCK",
        FirewallAction::Reject => "REJECT",
    }
}

fn policy_action(
    kind: &str,
    allow_return: Option<bool>,
    previous: Option<&serde_json::Value>,
) -> Result<serde_json::Value, CoreError> {
    if kind != "ALLOW" && allow_return == Some(true) {
        return Err(CoreError::ValidationFailed {
            message: "Only Allow actions support return traffic".into(),
        });
    }
    // Carry any other settings on an unchanged action. A different action
    // starts fresh so a previous policy cannot opt it into return traffic.
    let mut action = previous
        .filter(|old| old["type"] == kind)
        .cloned()
        .unwrap_or_else(|| serde_json::json!({ "type": kind }));
    if kind == "ALLOW" {
        let allow = allow_return
            .or_else(|| action["allowReturnTraffic"].as_bool())
            .unwrap_or(false);
        action["allowReturnTraffic"] = serde_json::json!(allow);
    }
    Ok(action)
}

fn ip_version(value: &str) -> Result<&str, CoreError> {
    match value {
        "IPV4_ONLY" | "IPV4" => Ok("IPV4"),
        "IPV6_ONLY" | "IPV6" => Ok("IPV6"),
        "IPV4_AND_IPV6" => Ok("IPV4_AND_IPV6"),
        _ => Err(CoreError::ValidationFailed {
            message: "firewall IP version must be IPV4, IPV6 or IPV4_AND_IPV6".into(),
        }),
    }
}

fn create_body(req: CreateFirewallPolicyRequest) -> Result<FirewallPolicyCreateUpdate, CoreError> {
    let source = build_endpoint_json(
        &require_uuid(&req.source_zone_id)?.to_string(),
        req.source_filter.as_ref(),
    )?;
    let destination = build_endpoint_json(
        &require_uuid(&req.destination_zone_id)?.to_string(),
        req.destination_filter.as_ref(),
    )?;
    let version = ip_version(req.ip_version.as_deref().unwrap_or("IPV4_AND_IPV6"))?;
    Ok(FirewallPolicyCreateUpdate {
        name: req.name,
        description: req.description,
        enabled: req.enabled,
        action: policy_action(action_name(req.action), req.allow_return_traffic, None)?,
        source,
        destination,
        ip_protocol_scope: serde_json::json!({ "ipVersion": version }),
        logging_enabled: req.logging_enabled,
        report_flow_enabled: req.report_flow_enabled,
        ipsec_filter: None,
        schedule: None,
        connection_state_filter: req.connection_states,
    })
}

/// Replace a firewall policy with itself plus `update`: the PUT takes the
/// whole policy, so every field the request does not name goes back as the
/// controller returned it.
async fn update_policy(
    ic: &crate::integration::IntegrationClient,
    sid: &uuid::Uuid,
    uuid: &uuid::Uuid,
    update: UpdateFirewallPolicyRequest,
) -> Result<(), CoreError> {
    let existing = ic.get_firewall_policy(sid, uuid).await?;
    let payload = update_body(existing, update)?;
    ic.update_firewall_policy(sid, uuid, &payload).await?;
    Ok(())
}

fn update_body(
    existing: FirewallPolicyResponse,
    update: UpdateFirewallPolicyRequest,
) -> Result<FirewallPolicyCreateUpdate, CoreError> {
    let source = update_endpoint(
        &existing.source,
        "source",
        update.source_filter.as_ref(),
        update.merge_source_filter,
    )?;
    let destination = update_endpoint(
        &existing.destination,
        "destination",
        update.destination_filter.as_ref(),
        update.merge_destination_filter,
    )?;

    // A default action could turn a malformed Block policy into an Allow.
    let kind = update
        .action
        .map(action_name)
        .or_else(|| existing.action.get("type")?.as_str())
        .ok_or_else(|| CoreError::ValidationFailed {
            message: "existing firewall policy has no recognizable action type".into(),
        })?;
    // Older controllers used DROP for BLOCK.
    let kind = if kind == "DROP" { "BLOCK" } else { kind };
    let action = policy_action(kind, update.allow_return_traffic, Some(&existing.action))?;

    // A new IP version is set on the scope as fetched. The scope also
    // carries the policy's protocol filter, and replacing it whole would
    // widen a single-protocol policy to every protocol.
    let mut ip_protocol_scope = existing
        .ip_protocol_scope
        .unwrap_or_else(|| serde_json::json!({ "ipVersion": "IPV4_AND_IPV6" }));
    if let Some(version) = update.ip_version.as_deref() {
        let version = ip_version(version)?;
        match ip_protocol_scope.as_object_mut() {
            Some(scope) => {
                scope.insert("ipVersion".into(), serde_json::json!(version));
            }
            None => ip_protocol_scope = serde_json::json!({ "ipVersion": version }),
        }
    }

    let connection_state_filter = update.connection_states.or_else(|| {
        existing
            .extra
            .get("connectionStateFilter")
            .and_then(serde_json::Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(ToOwned::to_owned))
                    .collect::<Vec<_>>()
            })
    });

    Ok(FirewallPolicyCreateUpdate {
        name: update.name.unwrap_or(existing.name),
        description: update.description.or(existing.description),
        enabled: update.enabled.unwrap_or(existing.enabled),
        action,
        source,
        destination,
        ip_protocol_scope,
        logging_enabled: update.logging_enabled.unwrap_or(existing.logging_enabled),
        report_flow_enabled: update.report_flow_enabled.or(existing.report_flow_enabled),
        ipsec_filter: existing
            .extra
            .get("ipsecFilter")
            .and_then(serde_json::Value::as_str)
            .map(ToOwned::to_owned),
        schedule: existing.extra.get("schedule").cloned(),
        connection_state_filter,
    })
}

/// Reads remain forward-compatible, but an unknown tagged filter has already
/// lost its body during decoding and cannot safely be echoed in a PUT.
fn update_endpoint(
    endpoint: &impl serde::Serialize,
    side: &str,
    filter: Option<&TrafficFilterSpec>,
    merge: bool,
) -> Result<serde_json::Value, CoreError> {
    let mut value = policy_json(endpoint)?;
    let zone = value["zoneId"]
        .as_str()
        .ok_or_else(|| CoreError::ValidationFailed {
            message: format!("existing firewall {side} has no zone ID"),
        })?;
    if filter.is_some() && !merge {
        return build_endpoint_json(zone, filter);
    }
    if contains_unknown_filter(&value) {
        return Err(CoreError::ValidationFailed {
            message: format!(
                "unsupported existing firewall {side} filter; replace that filter explicitly before updating the policy"
            ),
        });
    }
    let Some(spec) = filter else {
        return Ok(value);
    };
    let mut next = build_endpoint_json(zone, Some(spec))?;
    let Some(old) = value.get_mut("trafficFilter") else {
        return Ok(next);
    };
    let patch = &mut next["trafficFilter"];
    let port_only = matches!(spec, TrafficFilterSpec::Port { .. });
    // A shorthand cannot express negation or a change from a special
    // selector (e.g. VPN) to an address. Require an explicit filter then.
    if (patch.get("portFilter").is_some() && old["portFilter"]["matchOpposite"] == true)
        || (!port_only
            && (!matches!(
                old["type"].as_str(),
                Some("IP_ADDRESS" | "NETWORK" | "PORT")
            ) || old["networkFilter"]["matchOpposite"] == true
                || old["ipAddressFilter"]["matchOpposite"] == true))
    {
        return Err(CoreError::ValidationFailed {
            message: format!(
                "cannot safely edit this {side} filter with shorthand. Supply a full {side}_filter in --from-file"
            ),
        });
    }
    if port_only {
        old["portFilter"] = patch["portFilter"].take();
        return Ok(value);
    }
    for key in ["portFilter", "macAddressFilter"] {
        if patch.get(key).is_none()
            && let Some(field) = old.get_mut(key)
        {
            patch[key] = field.take();
        }
    }
    Ok(next)
}

fn contains_unknown_filter(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Object(fields) => {
            fields.get("type").is_some_and(|kind| kind == "Unknown")
                || fields.values().any(contains_unknown_filter)
        }
        serde_json::Value::Array(items) => items.iter().any(contains_unknown_filter),
        _ => false,
    }
}
