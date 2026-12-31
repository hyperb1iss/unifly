mod verify;

use uuid::Uuid;

use crate::command::{ChangePreview, Command, UpdateNetworkRequest, UpdateWifiBroadcastRequest};
use crate::controller::session_queries::common::redact_sensitive_value;
use crate::controller::session_queries::unredacted::ensure_real_secret;
use crate::controller::{Controller, integration_site_context};
use crate::core_error::CoreError;
use crate::integration_types::{
    NetworkCreateUpdate, NetworkDetailsResponse, WifiBroadcastCreateUpdate,
    WifiBroadcastDetailsResponse,
};
use crate::{EntityId, IntegrationClient};

use super::{
    CommandContext, accepted, apply_ipv4_update, build_create_network_payload,
    build_create_wifi_broadcast_payload, build_update_wifi_broadcast_payload, require_integration,
    require_uuid, wifi_uses_preshared_keys,
};

pub(super) async fn route(
    ctx: &CommandContext,
    cmd: Command,
) -> Result<crate::command::CommandResult, CoreError> {
    let integration = ctx.integration.as_ref();
    let site_id = ctx.site_id;

    match cmd {
        Command::CreateNetwork(req) => {
            let (ic, sid) = require_integration(integration, site_id, "CreateNetwork")?;
            let body = build_create_network_payload(req)?;
            Ok(accepted(ic.create_network(&sid, &body).await)?
                .map_or(crate::command::CommandResult::Ok, |created| {
                    crate::command::CommandResult::Network(created.into())
                }))
        }
        Command::UpdateNetwork { id, update } => {
            let (ic, sid) = require_integration(integration, site_id, "UpdateNetwork")?;
            let uuid = require_uuid(&id)?;
            let existing = ic.get_network(&sid, &uuid).await?;
            let body = prepare_network_update(ic, &sid, existing, &update).await?;
            ic.update_network(&sid, &uuid, &body).await?;
            verify::network(ic, &sid, &uuid, &update, &body).await?;
            Ok(crate::command::CommandResult::Ok)
        }
        Command::DeleteNetwork { id, force } => {
            let (ic, sid) = require_integration(integration, site_id, "DeleteNetwork")?;
            let uuid = require_uuid(&id)?;
            ic.delete_network(&sid, &uuid, force).await?;
            Ok(crate::command::CommandResult::Ok)
        }
        Command::CreateWifiBroadcast(req) => {
            let (ic, sid) = require_integration(integration, site_id, "CreateWifiBroadcast")?;
            ensure_real_secret("passphrase", req.passphrase.as_deref())?;
            let body = build_create_wifi_broadcast_payload(&req)?;
            Ok(accepted(ic.create_wifi_broadcast(&sid, &body).await)?
                .map_or(crate::command::CommandResult::Ok, |created| {
                    crate::command::CommandResult::WifiBroadcast(created.into())
                }))
        }
        Command::UpdateWifiBroadcast { id, update } => {
            let (ic, sid) = require_integration(integration, site_id, "UpdateWifiBroadcast")?;
            let uuid = require_uuid(&id)?;
            let (_, payload) = prepare_wifi_update(ic, &sid, &uuid, &update).await?;
            ic.update_wifi_broadcast(&sid, &uuid, &payload).await?;
            let detail = verify::wifi(ic, &sid, &uuid, &update, &payload).await?;
            Ok(crate::command::CommandResult::WifiBroadcast(detail))
        }
        Command::DeleteWifiBroadcast { id, force } => {
            let (ic, sid) = require_integration(integration, site_id, "DeleteWifiBroadcast")?;
            let uuid = require_uuid(&id)?;
            ic.delete_wifi_broadcast_with_force(&sid, &uuid, force)
                .await?;
            Ok(crate::command::CommandResult::Ok)
        }
        _ => unreachable!("network::route received non-network command"),
    }
}

async fn prepare_network_update(
    ic: &IntegrationClient,
    sid: &Uuid,
    existing: NetworkDetailsResponse,
    update: &UpdateNetworkRequest,
) -> Result<NetworkCreateUpdate, CoreError> {
    let dhcp_serving = crate::model::Network::from(existing.clone())
        .dhcp
        .is_some_and(|dhcp| dhcp.enabled);
    reject_settings_the_network_cannot_take(&existing.management, update)?;
    let mut extra = existing.extra;
    if update.ipv6_wan_id.is_some()
        && (update.ipv6_enabled != Some(true)
            || extra.get("ipv6Configuration").is_some_and(|v| !v.is_null()))
    {
        return Err(CoreError::ValidationFailed {
            message: "choose a WAN only when enabling IPv6 on a network without IPv6 settings"
                .into(),
        });
    }
    if let Some(zone) = update.firewall_zone_id {
        extra.insert("zoneId".into(), serde_json::json!(zone));
    }
    if let Some(v) = update.isolation_enabled {
        extra.insert("isolationEnabled".into(), serde_json::Value::Bool(v));
    }
    if let Some(v) = update.internet_access_enabled {
        extra.insert("internetAccessEnabled".into(), serde_json::Value::Bool(v));
    }
    if let Some(v) = update.mdns_forwarding_enabled {
        extra.insert("mdnsForwardingEnabled".into(), serde_json::Value::Bool(v));
    }
    match update.ipv6_enabled {
        // IPv6 is on when the network has an IPv6 configuration.
        // Turned on here it takes what the controller's own form
        // starts from: a prefix delegated from the WAN, handed out
        // by SLAAC, with the gateway advertised as the router.
        Some(true)
            if extra
                .get("ipv6Configuration")
                .is_none_or(serde_json::Value::is_null) =>
        {
            let wan = Box::pin(delegating_wan(ic, sid, update.ipv6_wan_id)).await?;
            extra.insert(
                "ipv6Configuration".into(),
                serde_json::json!({
                    "interfaceType": "PREFIX_DELEGATION",
                    "prefixDelegationWanInterfaceId": wan.to_string(),
                    "clientAddressAssignment": { "slaacEnabled": true },
                    "routerAdvertisement": { "priority": "HIGH" },
                }),
            );
        }
        Some(false) => {
            extra.remove("ipv6Configuration");
        }
        Some(true) | None => {}
    }
    apply_ipv4_update(&mut extra, &existing.management, dhcp_serving, update)?;
    Ok(NetworkCreateUpdate {
        name: update.name.clone().unwrap_or(existing.name),
        enabled: update.enabled.unwrap_or(existing.enabled),
        management: existing.management,
        vlan_id: update.vlan_id.map_or(existing.vlan_id, i32::from),
        dhcp_guarding: existing.dhcp_guarding,
        extra,
    })
}

async fn prepare_wifi_update(
    ic: &IntegrationClient,
    sid: &Uuid,
    uuid: &Uuid,
    update: &UpdateWifiBroadcastRequest,
) -> Result<(WifiBroadcastDetailsResponse, WifiBroadcastCreateUpdate), CoreError> {
    ensure_real_secret("passphrase", update.passphrase.as_deref())?;
    let existing = ic.get_wifi_broadcast(sid, uuid).await?;
    // One passphrase written beside per-network keys is ambiguous:
    // the controller could reject it, ignore it, or drop the keys.
    if update.passphrase.is_some() && wifi_uses_preshared_keys(&existing) {
        return Err(CoreError::ValidationFailed {
            message: format!(
                "{} gives each network its own preshared key, so it has no single \
                 passphrase to change; edit its keys in the UniFi console",
                existing.name
            ),
        });
    }
    let payload = build_update_wifi_broadcast_payload(&existing, update)?;
    Ok((existing, payload))
}

impl Controller {
    /// Resolve the same network update as a PUT, including the delegating WAN.
    pub async fn preview_network_update(
        &self,
        id: &EntityId,
        update: UpdateNetworkRequest,
    ) -> Result<ChangePreview, CoreError> {
        let uuid = require_uuid(id)?;
        let (ic, site) = integration_site_context(self, "preview_network_update").await?;
        let existing = ic.get_network(&site, &uuid).await?;
        let mut before = serde_json::json!(existing);
        let body = prepare_network_update(&ic, &site, existing, &update).await?;
        if let Some(fields) = before.as_object_mut() {
            fields.remove("default");
        }
        Ok(preview(before, &serde_json::json!(body)))
    }

    /// Resolve the WiFi replacement without writing or exposing credentials.
    pub async fn preview_wifi_broadcast_update(
        &self,
        id: &EntityId,
        update: UpdateWifiBroadcastRequest,
    ) -> Result<ChangePreview, CoreError> {
        let uuid = require_uuid(id)?;
        let (ic, site) = integration_site_context(self, "preview_wifi_broadcast_update").await?;
        let (existing, body) = prepare_wifi_update(&ic, &site, &uuid, &update).await?;
        let mut before = serde_json::json!(existing);
        if let Some(fields) = before.as_object_mut() {
            // Absent optional fields in the detail DTO serialize as null.
            fields.retain(|key, value| {
                !(matches!(key.as_str(), "network" | "broadcastingDeviceFilter") && value.is_null())
            });
        }
        let mut result = preview(before, &serde_json::json!(body));
        // Two identical masks would conceal a passphrase replacement in
        // the diff. Mark every supplied value without comparing secrets.
        if update.passphrase.is_some()
            && let Some(previous) = result
                .before
                .as_mut()
                .and_then(|row| row.pointer_mut("/securityConfiguration/passphrase"))
        {
            *previous = serde_json::json!("(stored passphrase hidden)");
        }
        Ok(result)
    }
}

fn preview(mut before: serde_json::Value, after: &serde_json::Value) -> ChangePreview {
    if let Some(fields) = before.as_object_mut() {
        fields.remove("id");
        fields.remove("metadata");
    }
    ChangePreview {
        before: Some(redact_sensitive_value(&before)),
        after: redact_sensitive_value(after),
    }
}

/// Neither snapshot order nor API list order implies WAN preference.
async fn delegating_wan(
    integration: &crate::IntegrationClient,
    site_id: &uuid::Uuid,
    requested: Option<uuid::Uuid>,
) -> Result<uuid::Uuid, CoreError> {
    let wans = integration
        .paginate_complete(25, |offset, limit| {
            integration.list_wans(site_id, offset, limit)
        })
        .await?;
    let ids = wans.iter().map(|wan| {
        wan.fields
            .get("id")
            .and_then(|v| v.as_str())?
            .parse::<uuid::Uuid>()
            .ok()
    });
    if let Some(id) = requested {
        return ids
            .flatten()
            .find(|wan| *wan == id)
            .ok_or_else(|| CoreError::ValidationFailed {
                message: "WAN not found on this site. Check unifly wans list.".into(),
            });
    }
    if wans.len() > 1 {
        let inferred = live_delegation(integration, site_id).await?;
        return ids
            .flatten()
            .find(|id| Some(*id) == inferred)
            .ok_or_else(ambiguous_wan);
    }
    ids.flatten()
        .next()
        .ok_or_else(|| CoreError::ValidationFailed {
            message: "IPv6 needs a WAN to delegate a prefix from, and the controller lists none"
                .into(),
        })
}

// A dashboard snapshot can contain summaries or cached network details.
// Neither can rule out another active delegation on a multi-WAN site.
async fn live_delegation(
    integration: &crate::IntegrationClient,
    site_id: &uuid::Uuid,
) -> Result<Option<uuid::Uuid>, CoreError> {
    use futures_util::stream::{self, StreamExt, TryStreamExt};
    let networks = integration
        .paginate_complete(200, |o, l| integration.list_networks(site_id, o, l))
        .await
        .map_err(|_| ambiguous_wan())?;
    let details: Vec<_> = stream::iter(
        networks
            .into_iter()
            .filter(|n| n.management == "GATEWAY")
            .map(|n| async move {
                let detail = integration
                    .get_network(site_id, &n.id)
                    .await
                    .map_err(|_| ambiguous_wan())?;
                if detail.id != n.id {
                    return Err(ambiguous_wan());
                }
                let delegated = detail
                    .extra
                    .get("ipv6Configuration")
                    .is_some_and(|v| v["interfaceType"] == "PREFIX_DELEGATION");
                let network = crate::model::Network::from(detail);
                if delegated && network.ipv6_wan_id.is_none() {
                    return Err(ambiguous_wan());
                }
                Ok(std::sync::Arc::new(network))
            }),
    )
    .buffer_unordered(crate::controller::REFRESH_DETAIL_CONCURRENCY)
    .try_collect()
    .await?;
    wan_in_use(&details)
}

fn ambiguous_wan() -> CoreError {
    CoreError::ValidationFailed {
        message: "Multiple WANs could delegate the IPv6 prefix. Run unifly wans list and specify --ipv6-wan <UUID> or ipv6_wan_id in JSON.".into(),
    }
}

fn wan_in_use(
    networks: &[std::sync::Arc<crate::model::Network>],
) -> Result<Option<uuid::Uuid>, CoreError> {
    let mut ids = networks
        .iter()
        .filter_map(|network| match &network.ipv6_wan_id {
            Some(crate::model::EntityId::Uuid(id)) => Some(*id),
            _ => None,
        });
    let first = ids.next();
    if ids.any(|id| Some(id) != first) {
        return Err(ambiguous_wan());
    }
    Ok(first)
}

/// Refuse settings the network's kind has no field for. The controller
/// keeps isolation for gateway- and switch-managed networks only, and
/// internet access, mDNS forwarding, and IPv6 for gateway-managed ones.
/// Sent anyway they are dropped or the whole update is rejected.
fn reject_settings_the_network_cannot_take(
    management: &str,
    update: &crate::command::UpdateNetworkRequest,
) -> Result<(), CoreError> {
    let gateway_only = [
        ("firewall zone", update.firewall_zone_id.is_some()),
        ("internet access", update.internet_access_enabled.is_some()),
        ("mDNS forwarding", update.mdns_forwarding_enabled.is_some()),
        ("IPv6", update.ipv6_enabled.is_some()),
    ];
    let refused = match management {
        "SWITCH" => gateway_only
            .iter()
            .find(|(_, named)| *named)
            .map(|(setting, _)| (*setting, "a switch-managed")),
        "UNMANAGED" => std::iter::once(&("isolation", update.isolation_enabled.is_some()))
            .chain(&gateway_only)
            .find(|(_, named)| *named)
            .map(|(setting, _)| (*setting, "an unmanaged (VLAN-only)")),
        // A gateway-managed network takes them all, and a kind this
        // version does not know is the controller's to judge.
        _ => None,
    };
    match refused {
        Some((setting, kind)) => Err(CoreError::ValidationFailed {
            message: format!("{kind} network has no {setting} setting"),
        }),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::model::Network;

    fn network(name: &str, wan: Option<&str>) -> Arc<Network> {
        let mut record = serde_json::json!({
            "id": "8a1e5f3c-2b4d-4e6f-9a0b-1c2d3e4f5a01", "name": name, "enabled": true,
            "management": "GATEWAY", "vlanId": 30, "metadata": {"origin": "USER_DEFINED"},
        });
        if let Some(wan) = wan {
            record["ipv6Configuration"] = serde_json::json!({
                "interfaceType": "PREFIX_DELEGATION",
                "prefixDelegationWanInterfaceId": wan,
                "clientAddressAssignment": {"slaacEnabled": true},
            });
        }
        let details: crate::integration_types::NetworkDetailsResponse =
            serde_json::from_value(record).expect("network");
        Arc::new(Network::from(details))
    }

    #[test]
    fn ipv6_comes_from_the_wan_the_site_already_delegates_from() {
        let second = "6b1e5f3c-2b4d-4e6f-9a0b-1c2d3e4f5a66";
        let networks = [network("Guest", None), network("Home", Some(second))];
        assert_eq!(
            super::wan_in_use(&networks).expect("one WAN"),
            second.parse().ok()
        );
        assert_eq!(super::wan_in_use(&networks[..1]).expect("no WAN"), None);
    }

    #[test]
    fn two_delegating_wans_require_a_choice_in_either_snapshot_order() {
        let first = network("Home", Some("6b1e5f3c-2b4d-4e6f-9a0b-1c2d3e4f5a66"));
        let second = network("Lab", Some("5b1e5f3c-2b4d-4e6f-9a0b-1c2d3e4f5a55"));
        assert!(super::wan_in_use(&[first.clone(), first.clone()]).is_ok());
        let mut networks = [first, second];
        for _ in 0..2 {
            let err = super::wan_in_use(&networks).expect_err("ambiguous WANs");
            assert!(err.to_string().contains("--ipv6-wan"));
            networks.reverse();
        }
    }
}
