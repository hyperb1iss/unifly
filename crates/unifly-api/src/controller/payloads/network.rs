mod create;
#[cfg(test)]
mod dhcp_tests;
mod wifi;
pub(in super::super) use create::build_create_network_payload;

use std::collections::HashMap;
use std::net::Ipv4Addr;

use serde_json::{Map, Value};

use crate::command::UpdateNetworkRequest;
use crate::core_error::CoreError;
use crate::model::WifiSecurityMode;

/// DHCP lease time used when a request does not name one.
pub(in super::super) const DEFAULT_DHCP_LEASE_SECS: u32 = 86_400;

pub(in super::super) fn parse_ipv4_cidr(cidr: &str) -> Result<(Ipv4Addr, u8), CoreError> {
    let (host, prefix) = cidr
        .split_once('/')
        .ok_or_else(|| CoreError::ValidationFailed {
            message: format!("invalid ipv4 host/prefix value '{cidr}'"),
        })?;
    let host_ip = host
        .parse::<Ipv4Addr>()
        .map_err(|_| CoreError::ValidationFailed {
            message: format!("invalid IPv4 host address '{host}'"),
        })?;
    let prefix_len = prefix
        .parse::<u8>()
        .map_err(|_| CoreError::ValidationFailed {
            message: format!("invalid IPv4 prefix length '{prefix}'"),
        })?;
    if prefix_len > 32 {
        return Err(CoreError::ValidationFailed {
            message: format!("IPv4 prefix length must be <= 32, got {prefix_len}"),
        });
    }
    Ok((host_ip, prefix_len))
}

/// Apply the IPv4 parts of a network update (subnet, DHCP server state,
/// DHCP range and DNS servers) to the fields of the network as last read.
///
/// The Integration API replaces the whole network on update, so these are
/// written into `ipv4Configuration` alongside everything the controller
/// returned. A DHCP server is `dhcpConfiguration.mode = "SERVER"`, which
/// the API requires to carry an `ipAddressRange`. Turning it off sets
/// `dhcpConfiguration` to null. Re-enabling needs an explicit range if the
/// controller no longer returns the old server configuration.
///
/// `dhcp_serving` is the server state as the network reads back, so a
/// request that restates it changes
/// nothing, whatever shape the controller described it in.
pub(in super::super) fn apply_ipv4_update(
    extra: &mut HashMap<String, Value>,
    management: &str,
    dhcp_serving: bool,
    update: &UpdateNetworkRequest,
) -> Result<(), CoreError> {
    let editing_server = update.dhcp.is_some() || update.dhcp_lease_time.is_some();
    if !matches!(management, "GATEWAY" | "SWITCH")
        && (update.subnet.is_some() || update.dhcp_enabled == Some(true) || editing_server)
    {
        return Err(CoreError::ValidationFailed {
            message: "IPv4 and DHCP server settings require a gateway- or switch-managed network"
                .into(),
        });
    }
    if let Some(cidr) = update.subnet.as_deref() {
        let (host_ip, prefix_len) = parse_ipv4_cidr(cidr)?;
        let ipv4 = ipv4_configuration(extra, "subnet")?;
        ipv4.insert("hostIpAddress".into(), Value::String(host_ip.to_string()));
        ipv4.insert("prefixLength".into(), Value::from(prefix_len));
    }

    if editing_server && !update.dhcp_enabled.unwrap_or(dhcp_serving) {
        return Err(CoreError::ValidationFailed {
            message:
                "editing DHCP server settings requires an enabled server; set dhcp_enabled to true"
                    .into(),
        });
    }

    if let Some(dhcp) = update.dhcp.as_ref()
        && (dhcp.range_start.is_some() || dhcp.range_stop.is_some())
    {
        apply_dhcp_range(extra, dhcp)?;
    }

    if let Some(enable) = update.dhcp_enabled
        && enable != dhcp_serving
    {
        let ipv4 = ipv4_configuration(extra, "dhcp_enabled")?;
        let current = ipv4.get("dhcpConfiguration").and_then(Value::as_object);
        if enable {
            let mut dhcp = current.cloned().unwrap_or_default();
            let range = dhcp.get("ipAddressRange");
            let bound = |name| {
                range
                    .and_then(|range| range.get(name))
                    .and_then(Value::as_str)
            };
            let range = validated_dhcp_range(bound("start"), bound("stop"))?;
            dhcp.insert("ipAddressRange".into(), range);
            dhcp.insert("mode".into(), Value::String("SERVER".into()));
            // Relay targets do not belong to a server configuration.
            dhcp.remove("dhcpServerIpAddresses");
            dhcp.entry("leaseTimeSeconds")
                .or_insert_with(|| Value::from(DEFAULT_DHCP_LEASE_SECS));
            if management == "GATEWAY" {
                dhcp.entry("pingConflictDetectionEnabled")
                    .or_insert(Value::Bool(false));
            }
            ipv4.insert("dhcpConfiguration".into(), Value::Object(dhcp));
        } else if let Some(Value::Object(dhcp)) = ipv4.get_mut("dhcpConfiguration")
            && dhcp.get("mode").and_then(Value::as_str) == Some("SERVER")
        {
            ipv4.insert("dhcpConfiguration".into(), Value::Null);
        } else {
            return Err(CoreError::ValidationFailed {
                message: "this network does not describe its DHCP server in \
                          dhcpConfiguration, so it cannot be turned off here"
                    .into(),
            });
        }
    }

    if editing_server {
        let server = extra
            .get_mut("ipv4Configuration")
            .and_then(|ipv4| ipv4.get_mut("dhcpConfiguration"))
            .and_then(Value::as_object_mut)
            .filter(|dhcp| dhcp.get("mode").and_then(Value::as_str) == Some("SERVER"))
            .ok_or_else(|| CoreError::ValidationFailed {
                message: "this network does not describe its DHCP server in dhcpConfiguration"
                    .into(),
            })?;
        if let Some(lease) = update.dhcp_lease_time {
            UpdateNetworkRequest::validate_lease(lease)?;
            server.insert("leaseTimeSeconds".into(), Value::from(lease));
        }
        if let Some(servers) = update
            .dhcp
            .as_ref()
            .and_then(|dhcp| dhcp.dns_servers.as_deref())
        {
            validate_dns_servers(servers)?;
            apply_dns_servers(server, servers);
        }
    }

    Ok(())
}

/// Set the DNS servers the DHCP server hands out. The API takes one to
/// four, or no key at all for the servers it picks itself: an empty list
/// is not a way to say so.
fn apply_dns_servers(dhcp: &mut Map<String, Value>, servers: &[String]) {
    if servers.is_empty() {
        dhcp.remove("dnsServerIpAddressesOverride");
    } else {
        dhcp.insert(
            "dnsServerIpAddressesOverride".into(),
            serde_json::json!(servers),
        );
    }
}

/// A DHCP server hands out up to four DNS servers, by IPv4 address.
pub(in super::super) fn validate_dns_servers(servers: &[String]) -> Result<(), CoreError> {
    if servers.len() > 4 {
        return Err(CoreError::ValidationFailed {
            message: format!(
                "a DHCP server takes at most 4 DNS servers, got {}",
                servers.len()
            ),
        });
    }
    match servers
        .iter()
        .find(|server| server.parse::<Ipv4Addr>().is_err())
    {
        Some(server) => Err(CoreError::ValidationFailed {
            message: format!("DNS server '{server}' is not an IPv4 address"),
        }),
        None => Ok(()),
    }
}

fn apply_dhcp_range(
    extra: &mut HashMap<String, Value>,
    update: &crate::command::DhcpUpdate,
) -> Result<(), CoreError> {
    let ipv4 = ipv4_configuration(extra, "dhcp range")?;
    let mut dhcp = ipv4
        .get("dhcpConfiguration")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let current = dhcp.get("ipAddressRange");
    let bound = |name| {
        current
            .and_then(|range| range.get(name))
            .and_then(Value::as_str)
    };
    let range = validated_dhcp_range(
        update.range_start.as_deref().or_else(|| bound("start")),
        update.range_stop.as_deref().or_else(|| bound("stop")),
    )?;
    dhcp.insert("ipAddressRange".into(), range);
    ipv4.insert("dhcpConfiguration".into(), Value::Object(dhcp));
    Ok(())
}

fn validated_dhcp_range(start: Option<&str>, stop: Option<&str>) -> Result<Value, CoreError> {
    let (Some(start), Some(stop)) = (start, stop) else {
        return Err(CoreError::ValidationFailed {
            message: "enabling DHCP requires both range start and stop addresses".into(),
        });
    };
    let parse = |name, value: &str| {
        value
            .parse::<Ipv4Addr>()
            .map_err(|_| CoreError::ValidationFailed {
                message: format!("DHCP range {name} must be an IPv4 address"),
            })
    };
    let start = parse("start", start)?;
    let stop = parse("stop", stop)?;
    if start > stop {
        return Err(CoreError::ValidationFailed {
            message: "DHCP range start must not exceed stop".into(),
        });
    }
    Ok(serde_json::json!({"start": start.to_string(), "stop": stop.to_string()}))
}

/// The network's `ipv4Configuration`, which only gateway- and
/// switch-managed networks carry.
fn ipv4_configuration<'a>(
    extra: &'a mut HashMap<String, Value>,
    field: &str,
) -> Result<&'a mut Map<String, Value>, CoreError> {
    extra
        .get_mut("ipv4Configuration")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| CoreError::ValidationFailed {
            message: format!(
                "{field} needs a network with an IPv4 configuration (gateway or switch managed)"
            ),
        })
}

fn wifi_security_mode_name(mode: WifiSecurityMode) -> &'static str {
    match mode {
        WifiSecurityMode::Open => "OPEN",
        WifiSecurityMode::Wpa2Personal => "WPA2_PERSONAL",
        WifiSecurityMode::Wpa3Personal => "WPA3_PERSONAL",
        WifiSecurityMode::Wpa2Wpa3Personal => "WPA2_WPA3_PERSONAL",
        WifiSecurityMode::Wpa2Enterprise => "WPA2_ENTERPRISE",
        WifiSecurityMode::Wpa3Enterprise => "WPA3_ENTERPRISE",
        WifiSecurityMode::Wpa2Wpa3Enterprise => "WPA2_WPA3_ENTERPRISE",
    }
}

fn wifi_payload_name(name: &str, ssid: &str) -> String {
    if name.is_empty() {
        ssid.to_owned()
    } else {
        name.to_owned()
    }
}

fn wifi_frequency_values(frequencies: &[f32]) -> Vec<serde_json::Value> {
    frequencies
        .iter()
        .map(|frequency| {
            // Parse through the string representation to avoid f32→f64
            // precision artifacts (e.g. 2.4f32 → 2.4000000953674316f64).
            let s = format!("{frequency}");
            serde_json::Number::from_f64(s.parse::<f64>().unwrap_or(f64::from(*frequency)))
                .map_or(serde_json::Value::Null, serde_json::Value::Number)
        })
        .collect()
}

fn ensure_wifi_payload_defaults(
    body: &mut serde_json::Map<String, serde_json::Value>,
    broadcast_type: &str,
) {
    body.entry("clientIsolationEnabled")
        .or_insert(serde_json::Value::Bool(false));
    body.entry("multicastToUnicastConversionEnabled")
        .or_insert(serde_json::Value::Bool(false));
    body.entry("hideName")
        .or_insert(serde_json::Value::Bool(false));
    body.entry("uapsdEnabled")
        .or_insert(serde_json::Value::Bool(true));

    if broadcast_type == "STANDARD" {
        body.entry("broadcastingFrequenciesGHz")
            .or_insert_with(|| serde_json::Value::Array(wifi_frequency_values(&[2.4, 5.0])));
        // A single-band broadcast rejects even an explicit false here.
        if body["broadcastingFrequenciesGHz"]
            .as_array()
            .is_some_and(|bands| bands.len() > 1)
        {
            body.entry("bandSteeringEnabled")
                .or_insert(Value::Bool(false));
        }
        body.entry("arpProxyEnabled")
            .or_insert(serde_json::Value::Bool(false));
        body.entry("bssTransitionEnabled")
            .or_insert(serde_json::Value::Bool(false));
        body.entry("advertiseDeviceName")
            .or_insert(serde_json::Value::Bool(false));
    }
}

pub(in super::super) fn build_create_wifi_broadcast_payload(
    req: &crate::command::CreateWifiBroadcastRequest,
) -> Result<crate::integration_types::WifiBroadcastCreateUpdate, CoreError> {
    let broadcast_type = req
        .broadcast_type
        .clone()
        .unwrap_or_else(|| "STANDARD".into());

    let mut body = serde_json::Map::new();
    let mode_name = wifi_security_mode_name(req.security_mode);
    let mut security_configuration = serde_json::Map::new();
    security_configuration.insert("type".into(), serde_json::Value::String(mode_name.into()));
    if let Some(passphrase) = req.passphrase.clone() {
        security_configuration.insert("passphrase".into(), serde_json::Value::String(passphrase));
    }
    if broadcast_type == "IOT_OPTIMIZED" && req.fast_roaming == Some(true) {
        return Err(CoreError::ValidationFailed {
            message: "IoT WiFi does not support fast roaming".into(),
        });
    }
    if let Some(fast) = req.fast_roaming
        && broadcast_type == "STANDARD"
        && req.security_mode != WifiSecurityMode::Open
    {
        security_configuration.insert("fastRoamingEnabled".into(), Value::Bool(fast));
    }
    wifi::security_defaults(&mut security_configuration, broadcast_type == "STANDARD");
    body.insert(
        "securityConfiguration".into(),
        serde_json::Value::Object(security_configuration),
    );

    if let Some(network_id) = &req.network_id {
        body.insert("network".into(), wifi::binding(network_id)?);
    }
    body.insert("hideName".into(), serde_json::Value::Bool(req.hide_ssid));
    if req.band_steering {
        body.insert("bandSteeringEnabled".into(), serde_json::Value::Bool(true));
    }
    if let Some(fast_roaming) = req.fast_roaming
        && broadcast_type == "STANDARD"
    {
        body.insert(
            "bssTransitionEnabled".into(),
            serde_json::Value::Bool(fast_roaming),
        );
    }
    if let Some(frequencies) = req.frequencies_ghz.as_ref() {
        body.insert(
            "broadcastingFrequenciesGHz".into(),
            serde_json::Value::Array(wifi_frequency_values(frequencies)),
        );
    }
    ensure_wifi_payload_defaults(&mut body, &broadcast_type);

    Ok(crate::integration_types::WifiBroadcastCreateUpdate {
        channel2g_locked_to6: req.channel2g_locked_to6.unwrap_or(false),
        dtim_period2g_locked_to3: req.dtim_period2g_locked_to3.unwrap_or(false),
        name: wifi_payload_name(&req.name, &req.ssid),
        broadcast_type,
        enabled: req.enabled,
        body,
    })
}

/// Whether an SSID authenticates with a preshared key per network instead
/// of one passphrase.
pub(in super::super) fn wifi_uses_preshared_keys(
    existing: &crate::integration_types::WifiBroadcastDetailsResponse,
) -> bool {
    existing
        .security_configuration
        .get("presharedKeys")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|keys| !keys.is_empty())
}

pub(in super::super) fn build_update_wifi_broadcast_payload(
    existing: &crate::integration_types::WifiBroadcastDetailsResponse,
    update: &crate::command::UpdateWifiBroadcastRequest,
) -> Result<crate::integration_types::WifiBroadcastCreateUpdate, CoreError> {
    let mut body: serde_json::Map<String, serde_json::Value> =
        existing.extra.clone().into_iter().collect();

    body.remove("ssid");
    body.remove("hideSsid");
    body.remove("bandSteering");
    body.remove("fastRoaming");
    body.remove("frequencies");

    if let Some(id) = &update.network_id {
        body.insert("network".into(), wifi::binding(id)?);
    } else if let Some(network) = existing.network.clone() {
        body.insert("network".into(), network);
    }
    if let Some(filter) = existing.broadcasting_device_filter.clone() {
        body.insert("broadcastingDeviceFilter".into(), filter);
    }
    if let Some(hidden) = update.hide_ssid {
        body.insert("hideName".into(), serde_json::Value::Bool(hidden));
    }

    let target = update
        .broadcast_type
        .as_deref()
        .unwrap_or(&existing.broadcast_type);
    wifi::update_radio(&mut body, existing, update, target)?;
    let security = wifi::update_security(existing, update, target)?;
    // UniFi returns an explicit false for MLO on eligible broadcasts, but
    // rejects even false when a band or security change makes it inapplicable.
    if (update.security_mode.is_some() || update.frequencies_ghz.is_some())
        && (security["type"] != "WPA3_PERSONAL" && security["type"] != "WPA3_ENTERPRISE"
            || body
                .get("broadcastingFrequenciesGHz")
                .and_then(Value::as_array)
                .is_some_and(|bands| bands.len() < 2))
    {
        body.remove("mloEnabled");
    }
    body.insert("securityConfiguration".into(), security);
    ensure_wifi_payload_defaults(&mut body, target);

    Ok(crate::integration_types::WifiBroadcastCreateUpdate {
        channel2g_locked_to6: update
            .channel2g_locked_to6
            .or(existing.channel2g_locked_to6)
            .unwrap_or(false),
        dtim_period2g_locked_to3: update
            .dtim_period2g_locked_to3
            .or(existing.dtim_period2g_locked_to3)
            .unwrap_or(false),
        name: update
            .name
            .clone()
            .or_else(|| update.ssid.clone())
            .unwrap_or_else(|| existing.name.clone()),
        broadcast_type: target.to_owned(),
        enabled: update.enabled.unwrap_or(existing.enabled),
        body,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::{apply_ipv4_update, build_create_wifi_broadcast_payload, parse_ipv4_cidr};
    use crate::command::{CreateWifiBroadcastRequest, UpdateNetworkRequest};
    use crate::model::WifiSecurityMode;
    use serde_json::json;

    fn relay_network() -> HashMap<String, serde_json::Value> {
        HashMap::from([(
            "ipv4Configuration".to_owned(),
            json!({
                "hostIpAddress": "10.0.50.1",
                "prefixLength": 24,
                "dhcpConfiguration": {
                    "mode": "RELAY",
                    "dhcpServerIpAddresses": ["10.0.0.5"],
                },
            }),
        )])
    }

    #[test]
    fn dhcp_off_leaves_a_relay_untouched() {
        let mut extra = relay_network();
        let update = UpdateNetworkRequest {
            dhcp_enabled: Some(false),
            ..Default::default()
        };

        apply_ipv4_update(&mut extra, "GATEWAY", false, &update).expect("update applies");

        assert_eq!(extra, relay_network());
    }

    #[test]
    fn dhcp_off_uses_null_and_reenable_requires_an_explicit_range() {
        let mut extra = relay_network();
        extra.get_mut("ipv4Configuration").expect("ipv4")["dhcpConfiguration"] = json!({
            "mode": "SERVER", "ipAddressRange": {"start": "10.0.50.100", "stop": "10.0.50.200"}
        });
        let disable = UpdateNetworkRequest {
            dhcp_enabled: Some(false),
            ..Default::default()
        };
        apply_ipv4_update(&mut extra, "GATEWAY", true, &disable).expect("disable server");
        assert!(extra["ipv4Configuration"]["dhcpConfiguration"].is_null());
        assert_eq!(extra["ipv4Configuration"]["hostIpAddress"], "10.0.50.1");
        let enable = UpdateNetworkRequest {
            dhcp_enabled: Some(true),
            ..Default::default()
        };
        assert!(apply_ipv4_update(&mut extra, "GATEWAY", false, &enable).is_err());
        let enable: UpdateNetworkRequest = serde_json::from_value(json!({
            "dhcp_enabled": true, "dhcp": {"range_start": "10.0.50.110", "range_stop": "10.0.50.210"}
        })).expect("enable request");
        apply_ipv4_update(&mut extra, "GATEWAY", false, &enable).expect("enable with range");
        assert_eq!(
            extra["ipv4Configuration"]["dhcpConfiguration"]["mode"],
            "SERVER"
        );
        assert_eq!(
            extra["ipv4Configuration"]["dhcpConfiguration"]["ipAddressRange"]["start"],
            "10.0.50.110"
        );
    }

    #[test]
    fn range_edits_cannot_silently_enable_or_disable_dhcp() {
        for current in [
            json!(null),
            json!({"mode": "RELAY", "dhcpServerIpAddresses": ["10.0.0.5"]}),
        ] {
            let mut extra = relay_network();
            extra.get_mut("ipv4Configuration").expect("ipv4")["dhcpConfiguration"] = current;
            let before = extra.clone();
            let update: UpdateNetworkRequest = serde_json::from_value(json!({
                "dhcp": {"range_start": "10.0.50.100", "range_stop": "10.0.50.200"}
            }))
            .expect("range request");
            assert!(apply_ipv4_update(&mut extra, "GATEWAY", false, &update).is_err());
            assert_eq!(extra, before);
        }
    }

    #[test]
    fn dhcp_on_turns_a_relay_with_a_range_into_a_server_with_dns() {
        let mut extra = relay_network();
        extra.get_mut("ipv4Configuration").expect("ipv4")["dhcpConfiguration"]["ipAddressRange"] =
            json!({"start": "10.0.50.100", "stop": "10.0.50.200"});
        let update: UpdateNetworkRequest = serde_json::from_value(json!({
            "dhcp_enabled": true,
            "dhcp": {"dns_servers": ["1.1.1.1"]},
        }))
        .expect("update deserializes");

        apply_ipv4_update(&mut extra, "GATEWAY", false, &update).expect("update applies");

        assert_eq!(
            extra["ipv4Configuration"]["dhcpConfiguration"],
            json!({
                "mode": "SERVER",
                "ipAddressRange": {"start": "10.0.50.100", "stop": "10.0.50.200"},
                "leaseTimeSeconds": 86400,
                "pingConflictDetectionEnabled": false,
                "dnsServerIpAddressesOverride": ["1.1.1.1"],
            })
        );
    }

    #[test]
    fn dhcp_enable_accepts_a_supplied_range_and_preserves_other_settings() {
        let mut extra = relay_network();
        let update: UpdateNetworkRequest = serde_json::from_value(json!({
            "dhcp_enabled": true,
            "dhcp": {"range_start": "10.0.50.100", "range_stop": "10.0.50.200"}
        }))
        .expect("request");
        apply_ipv4_update(&mut extra, "GATEWAY", false, &update).expect("update");
        let ipv4 = &extra["ipv4Configuration"];
        assert_eq!(ipv4["hostIpAddress"], "10.0.50.1");
        assert_eq!(ipv4["dhcpConfiguration"]["mode"], "SERVER");
        assert_eq!(
            ipv4["dhcpConfiguration"]["ipAddressRange"],
            json!({"start": "10.0.50.100", "stop": "10.0.50.200"})
        );
        assert!(
            ipv4["dhcpConfiguration"]
                .get("dhcpServerIpAddresses")
                .is_none()
        );
    }

    #[test]
    fn dhcp_range_merges_one_changed_bound_and_rejects_invalid_ranges() {
        let mut extra = relay_network();
        extra.get_mut("ipv4Configuration").expect("ipv4")["dhcpConfiguration"]["mode"] =
            json!("SERVER");
        extra.get_mut("ipv4Configuration").expect("ipv4")["dhcpConfiguration"]["ipAddressRange"] =
            json!({"start": "10.0.50.100", "stop": "10.0.50.200"});
        let update: UpdateNetworkRequest = serde_json::from_value(json!({
            "dhcp": {"range_stop": "10.0.50.250"}
        }))
        .expect("request");
        apply_ipv4_update(&mut extra, "GATEWAY", true, &update).expect("update");
        assert_eq!(
            extra["ipv4Configuration"]["dhcpConfiguration"]["ipAddressRange"],
            json!({"start": "10.0.50.100", "stop": "10.0.50.250"})
        );
        let unchanged = extra.clone();
        for start in ["not an IP", "10.0.50.251", "::1"] {
            let update: UpdateNetworkRequest = serde_json::from_value(json!({
                "dhcp": {"range_start": start}
            }))
            .expect("request");
            assert!(apply_ipv4_update(&mut extra, "GATEWAY", true, &update).is_err());
            assert_eq!(extra, unchanged);
        }
    }

    #[test]
    fn dhcp_on_without_a_range_is_refused() {
        let mut extra = relay_network();
        let update = UpdateNetworkRequest {
            dhcp_enabled: Some(true),
            ..Default::default()
        };

        assert!(apply_ipv4_update(&mut extra, "GATEWAY", false, &update).is_err());
        assert_eq!(extra, relay_network());
    }

    #[test]
    fn dhcp_on_with_an_empty_range_is_refused() {
        for range in [json!(null), json!({}), json!({"start": "10.0.50.100"})] {
            let mut extra = relay_network();
            extra.get_mut("ipv4Configuration").expect("ipv4")["dhcpConfiguration"]["ipAddressRange"] =
                range.clone();
            let update = UpdateNetworkRequest {
                dhcp_enabled: Some(true),
                ..Default::default()
            };

            assert!(
                apply_ipv4_update(&mut extra, "GATEWAY", false, &update).is_err(),
                "range {range} was accepted"
            );
        }
    }

    #[test]
    fn dhcp_off_without_a_dhcp_configuration_is_refused() {
        let mut extra = HashMap::from([(
            "ipv4Configuration".to_owned(),
            json!({"dhcp": {"server": {"enabled": true}}}),
        )]);
        let update = UpdateNetworkRequest {
            dhcp_enabled: Some(false),
            ..Default::default()
        };

        assert!(apply_ipv4_update(&mut extra, "GATEWAY", true, &update).is_err());
    }

    #[test]
    fn dhcp_on_needs_an_ipv4_configuration() {
        let mut extra = HashMap::new();
        let update = UpdateNetworkRequest {
            dhcp_enabled: Some(true),
            ..Default::default()
        };

        assert!(apply_ipv4_update(&mut extra, "GATEWAY", false, &update).is_err());
        assert!(extra.is_empty());
    }

    #[test]
    fn parse_ipv4_cidr_accepts_valid_input() {
        let (host, prefix) = parse_ipv4_cidr("192.168.10.1/24").expect("valid CIDR");
        assert_eq!(host.to_string(), "192.168.10.1");
        assert_eq!(prefix, 24);
    }

    #[test]
    fn parse_ipv4_cidr_rejects_invalid_prefix() {
        assert!(parse_ipv4_cidr("192.168.10.1/40").is_err());
    }

    #[test]
    fn parse_ipv4_cidr_rejects_missing_prefix() {
        assert!(parse_ipv4_cidr("192.168.10.1").is_err());
    }

    #[test]
    fn wifi_create_payload_uses_integration_field_names() {
        let payload = build_create_wifi_broadcast_payload(&CreateWifiBroadcastRequest {
            name: "Main".into(),
            ssid: "Main".into(),
            security_mode: WifiSecurityMode::Wpa2Personal,
            passphrase: Some("supersecret".into()),
            enabled: true,
            network_id: None,
            hide_ssid: true,
            broadcast_type: Some("STANDARD".into()),
            frequencies_ghz: Some(vec![2.4, 5.0]),
            band_steering: true,
            fast_roaming: Some(true),
            channel2g_locked_to6: None,
            dtim_period2g_locked_to3: None,
        })
        .expect("Wi-Fi payload");

        assert_eq!(payload.name, "Main");
        assert!(payload.body.get("ssid").is_none());
        assert_eq!(payload.body.get("hideName"), Some(&json!(true)));
        let frequencies = payload
            .body
            .get("broadcastingFrequenciesGHz")
            .and_then(serde_json::Value::as_array)
            .expect("frequencies array");
        assert_eq!(frequencies.len(), 2);
        assert_eq!(frequencies[1], json!(5.0));
        assert_eq!(payload.body.get("bandSteeringEnabled"), Some(&json!(true)));
        assert_eq!(payload.body.get("bssTransitionEnabled"), Some(&json!(true)));
    }

    #[test]
    fn wifi_frequency_values_avoid_f32_precision_artifacts() {
        let payload = build_create_wifi_broadcast_payload(&CreateWifiBroadcastRequest {
            name: "Test".into(),
            ssid: "Test".into(),
            security_mode: WifiSecurityMode::Wpa3Personal,
            passphrase: Some("secret".into()),
            enabled: true,
            network_id: None,
            hide_ssid: false,
            broadcast_type: Some("STANDARD".into()),
            frequencies_ghz: Some(vec![2.4, 5.0, 6.0]),
            band_steering: false,
            fast_roaming: None,
            channel2g_locked_to6: None,
            dtim_period2g_locked_to3: None,
        })
        .expect("Wi-Fi payload");

        let json = serde_json::to_string(&payload).expect("wifi payload should serialize");
        assert!(json.contains("2.4"), "expected 2.4 not f64 artifact");
        assert!(!json.contains("2.400000"), "f32→f64 precision artifact");
    }

    #[test]
    fn iot_creation_rejects_fast_roaming() {
        let request = serde_json::from_value(json!({
            "name": "Sensors", "security_mode": "Wpa2Personal",
            "broadcast_type": "IOT_OPTIMIZED", "fast_roaming": true
        }))
        .expect("create request");
        assert!(build_create_wifi_broadcast_payload(&request).is_err());
    }

    #[test]
    fn open_wifi_creation_omits_inapplicable_mlo_setting() {
        let request = serde_json::from_value(json!({
            "name": "Guest", "security_mode": "Open"
        }))
        .expect("create request");
        let payload = build_create_wifi_broadcast_payload(&request).expect("Wi-Fi payload");
        let body = serde_json::to_value(payload).expect("wire payload");
        assert!(body.get("mloEnabled").is_none());
        assert_eq!(body["channel2gLockedTo6"], false);
        assert_eq!(body["dtimPeriod2gLockedTo3"], false);
    }

    #[test]
    fn wifi_network_binding_uses_native_or_specific_discriminator() {
        for (id, expected) in [
            ("native", json!({"type": "NATIVE"})),
            (
                "00000000-0000-0000-0000-000000000001",
                json!({"type": "SPECIFIC", "networkId": "00000000-0000-0000-0000-000000000001"}),
            ),
        ] {
            let request = serde_json::from_value(json!({
                "name": "Guest", "security_mode": "Open", "network_id": id
            }))
            .expect("create request");
            let payload = build_create_wifi_broadcast_payload(&request).expect("Wi-Fi payload");
            assert_eq!(payload.body.get("network"), Some(&expected));
        }
    }

    #[test]
    fn wifi_update_radio_lock_defaults_apply_only_at_write_boundary() {
        for reported in [None, Some(false), Some(true)] {
            for requested in [None, Some(false), Some(true)] {
                let mut raw = json!({"id": uuid::Uuid::nil(), "name": "WiFi",
                    "type": "STANDARD", "enabled": true, "metadata": {},
                    "securityConfiguration": {"type": "OPEN"}});
                if let Some(value) = reported {
                    raw["channel2gLockedTo6"] = json!(value);
                    raw["dtimPeriod2gLockedTo3"] = json!(value);
                }
                let existing = serde_json::from_value(raw).expect("details");
                let update = crate::command::UpdateWifiBroadcastRequest {
                    channel2g_locked_to6: requested,
                    dtim_period2g_locked_to3: requested,
                    ..Default::default()
                };
                let payload = super::build_update_wifi_broadcast_payload(&existing, &update)
                    .expect("valid WiFi update");
                let expected = requested.or(reported).unwrap_or(false);
                assert_eq!(payload.channel2g_locked_to6, expected);
                assert_eq!(payload.dtim_period2g_locked_to3, expected);
            }
        }
    }

    #[test]
    fn wifi_rename_preserves_network11_radio_locks_and_existing_mlo() {
        let existing = serde_json::from_value(json!({
            "id": "00000000-0000-0000-0000-000000000000", "name": "Before",
            "type": "STANDARD", "enabled": true,
            "securityConfiguration": {"type": "WPA3_PERSONAL"}, "metadata": {},
            "channel2gLockedTo6": true, "dtimPeriod2gLockedTo3": true,
            "mloEnabled": true, "broadcastingFrequenciesGHz": [5,6]
        }))
        .expect("controller detail");
        let update = crate::command::UpdateWifiBroadcastRequest {
            name: Some("After".into()),
            ..Default::default()
        };
        let payload = super::build_update_wifi_broadcast_payload(&existing, &update)
            .expect("valid WiFi update");
        let body = serde_json::to_value(payload).expect("wire payload");
        assert_eq!(body["name"], "After");
        assert_eq!(body["channel2gLockedTo6"], true);
        assert_eq!(body["dtimPeriod2gLockedTo3"], true);
        assert_eq!(body["mloEnabled"], true);
        assert_eq!(body["broadcastingFrequenciesGHz"], json!([5, 6]));
    }
}
