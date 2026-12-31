//! Check requested fields against a fresh detail read. The PUT response can
//! echo the request even when the controller silently ignored an option.

use serde_json::Value;
use uuid::Uuid;

use crate::command::{UpdateNetworkRequest, UpdateWifiBroadcastRequest};
use crate::integration_types::{NetworkCreateUpdate, WifiBroadcastCreateUpdate};
use crate::{CoreError, IntegrationClient};

fn unconfirmed(field: &str) -> CoreError {
    CoreError::OperationFailed {
        message: format!(
            "controller accepted the update but did not confirm {field}. Some changes may have applied. Check the saved record before retrying"
        ),
    }
}

fn check(field: &str, matches: bool) -> Result<(), CoreError> {
    if matches {
        Ok(())
    } else {
        Err(unconfirmed(field))
    }
}

pub(super) async fn network(
    client: &IntegrationClient,
    site: &Uuid,
    id: &Uuid,
    update: &UpdateNetworkRequest,
    sent: &NetworkCreateUpdate,
) -> Result<(), CoreError> {
    let saved = client
        .get_network(site, id)
        .await
        .map_err(|_| unconfirmed("the saved network"))?;
    check("network ID", saved.id == *id)?;
    check("name", update.name.is_none() || saved.name == sent.name)?;
    check(
        "enabled",
        update.enabled.is_none() || saved.enabled == sent.enabled,
    )?;
    check(
        "vlanId",
        update.vlan_id.is_none() || saved.vlan_id == sent.vlan_id,
    )?;
    for (requested, key) in [
        (update.firewall_zone_id.is_some(), "zoneId"),
        (update.isolation_enabled.is_some(), "isolationEnabled"),
        (
            update.internet_access_enabled.is_some(),
            "internetAccessEnabled",
        ),
        (
            update.mdns_forwarding_enabled.is_some(),
            "mdnsForwardingEnabled",
        ),
    ] {
        if requested {
            check(key, saved.extra.get(key) == sent.extra.get(key))?;
        }
    }
    if let Some(enabled) = update.ipv6_enabled {
        let ipv6 = saved
            .extra
            .get("ipv6Configuration")
            .filter(|v| !v.is_null());
        check("ipv6Configuration", enabled == ipv6.is_some())?;
        if let Some(config) = ipv6 {
            let wanted = sent
                .extra
                .get("ipv6Configuration")
                .ok_or_else(|| unconfirmed("ipv6Configuration"))?;
            for path in [
                "/interfaceType",
                "/prefixDelegationWanInterfaceId",
                "/clientAddressAssignment/slaacEnabled",
                "/routerAdvertisement/priority",
            ] {
                if let Some(value) = wanted.pointer(path) {
                    check(
                        path.trim_start_matches('/'),
                        config.pointer(path) == Some(value),
                    )?;
                }
            }
        }
    }

    let wanted = sent.extra.get("ipv4Configuration").unwrap_or(&Value::Null);
    let actual = saved.extra.get("ipv4Configuration").unwrap_or(&Value::Null);
    if update.subnet.is_some() {
        for key in ["hostIpAddress", "prefixLength"] {
            check(key, wanted[key] == actual[key])?;
        }
    }
    if let Some(enabled) = update.dhcp_enabled {
        let serving = crate::model::Network::from(saved.clone())
            .dhcp
            .is_some_and(|d| d.enabled);
        check("DHCP server", serving == enabled)?;
    }
    verify_dhcp(
        update,
        &wanted["dhcpConfiguration"],
        &actual["dhcpConfiguration"],
    )
}

fn verify_dhcp(
    update: &UpdateNetworkRequest,
    wanted: &Value,
    actual: &Value,
) -> Result<(), CoreError> {
    let dhcp = update.dhcp.as_ref();
    if dhcp.is_some() || update.dhcp_lease_time.is_some() {
        // Clearing the DNS override must still leave a functioning server.
        check("DHCP server", actual["mode"] == "SERVER")?;
    }
    for (requested, key) in [
        (update.dhcp_lease_time.is_some(), "leaseTimeSeconds"),
        (
            dhcp.is_some_and(|d| d.range_start.is_some() || d.range_stop.is_some()),
            "ipAddressRange",
        ),
        (
            dhcp.is_some_and(|d| d.dns_servers.is_some()),
            "dnsServerIpAddressesOverride",
        ),
    ] {
        if requested {
            check(key, wanted[key] == actual[key])?;
        }
    }
    Ok(())
}

pub(super) async fn wifi(
    client: &IntegrationClient,
    site: &Uuid,
    id: &Uuid,
    update: &UpdateWifiBroadcastRequest,
    sent: &WifiBroadcastCreateUpdate,
) -> Result<crate::model::WifiBroadcast, CoreError> {
    let saved = client
        .get_wifi_broadcast(site, id)
        .await
        .map_err(|_| unconfirmed("the saved WiFi broadcast"))?;
    check("broadcast ID", saved.id == *id)?;
    if update.name.is_some() || update.ssid.is_some() {
        check("name", saved.name == sent.name)?;
    }
    check(
        "enabled",
        update.enabled.is_none() || saved.enabled == sent.enabled,
    )?;
    check(
        "type",
        update.broadcast_type.is_none() || saved.broadcast_type == sent.broadcast_type,
    )?;
    if let Some(locked) = update.channel2g_locked_to6 {
        check(
            "channel2gLockedTo6",
            saved.channel2g_locked_to6 == Some(locked),
        )?;
    }
    if let Some(locked) = update.dtim_period2g_locked_to3 {
        check(
            "dtimPeriod2gLockedTo3",
            saved.dtim_period2g_locked_to3 == Some(locked),
        )?;
    }
    if update.security_mode.is_some() {
        check(
            "securityConfiguration.type",
            saved.security_configuration["type"] == sent.body["securityConfiguration"]["type"],
        )?;
    }
    if update.network_id.is_some() {
        let network = saved.network.as_ref().unwrap_or(&Value::Null);
        let expected = &sent.body["network"];
        check(
            "network",
            network["type"] == expected["type"] && network["networkId"] == expected["networkId"],
        )?;
    }
    if let Some(hidden) = update.hide_ssid {
        match saved.extra.get("hideName").and_then(Value::as_bool) {
            Some(actual) if actual != hidden => {
                let state = if actual { "hidden" } else { "announced" };
                return Err(CoreError::OperationFailed {
                    message: format!(
                        "controller accepted the visibility change but still reports its name {state}"
                    ),
                });
            }
            None => return Err(unconfirmed("hideName")),
            _ => {}
        }
    }
    if update.frequencies_ghz.is_some() {
        let key = "broadcastingFrequenciesGHz";
        let actual = saved.extra.get(key).and_then(Value::as_array);
        let expected = sent.body.get(key).and_then(Value::as_array);
        check(
            key,
            expected.zip(actual).is_some_and(|(bands, got)| {
                bands.len() == got.len()
                    && bands
                        .iter()
                        .all(|band| got.iter().any(|v| v.as_f64() == band.as_f64()))
            }),
        )?;
    }
    Ok(saved.into())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::verify_dhcp;
    use crate::command::{DhcpUpdate, UpdateNetworkRequest};

    #[test]
    fn clearing_dns_requires_a_saved_dhcp_server() {
        let update = UpdateNetworkRequest {
            dhcp: Some(DhcpUpdate {
                dns_servers: Some(Vec::new()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let automatic = json!({"mode":"SERVER"});
        for saved in [
            Value::Null,
            json!({"mode":"RELAY"}),
            json!({"mode":"SERVER","dnsServerIpAddressesOverride":["192.0.2.1"]}),
        ] {
            assert!(verify_dhcp(&update, &automatic, &saved).is_err());
        }
        verify_dhcp(&update, &automatic, &automatic).expect("automatic DNS");
    }
}
