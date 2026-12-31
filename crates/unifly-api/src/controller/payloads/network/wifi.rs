use serde_json::{Map, Value, json};

use super::wifi_security_mode_name;
use crate::command::UpdateWifiBroadcastRequest;
use crate::controller::support::require_uuid;
use crate::core_error::CoreError;
use crate::integration_types::WifiBroadcastDetailsResponse;
use crate::model::{EntityId, WifiSecurityMode};

fn invalid(message: &str) -> CoreError {
    CoreError::ValidationFailed {
        message: message.into(),
    }
}

pub(super) fn binding(id: &EntityId) -> Result<Value, CoreError> {
    if id.as_legacy() == Some("native") {
        Ok(json!({"type": "NATIVE"}))
    } else {
        Ok(json!({"type": "SPECIFIC", "networkId": require_uuid(id)?}))
    }
}

pub(super) fn security_defaults(security: &mut Map<String, Value>, standard: bool) {
    let kind = security.get("type").and_then(Value::as_str);
    let mixed = kind == Some("WPA2_WPA3_PERSONAL");
    if mixed || kind == Some("WPA3_PERSONAL") {
        security.entry("saeConfiguration").or_insert_with(|| {
            json!({
                "anticloggingThresholdSeconds": 5, "syncTimeSeconds": 5
            })
        });
    }
    if mixed {
        security.entry("pmfMode").or_insert(json!("OPTIONAL"));
        security
            .entry("wpa3FastRoamingEnabled")
            .or_insert(json!(false));
    }
    if standard && security.get("type").is_some_and(|mode| mode != "OPEN") {
        security.entry("fastRoamingEnabled").or_insert(json!(false));
    }
}

pub(super) fn update_security(
    existing: &WifiBroadcastDetailsResponse,
    update: &UpdateWifiBroadcastRequest,
    target: &str,
) -> Result<Value, CoreError> {
    let mut security = existing
        .security_configuration
        .as_object()
        .cloned()
        .ok_or_else(|| invalid("missing WiFi security configuration"))?;
    let changed_type = target != existing.broadcast_type;
    if let Some(mode) = update.security_mode {
        let kind = wifi_security_mode_name(mode);
        if security.get("type").is_none_or(|current| current != kind) {
            if super::wifi_uses_preshared_keys(existing)
                || security.contains_key("radiusConfiguration")
                || kind.ends_with("_ENTERPRISE")
                || security
                    .get("type")
                    .and_then(Value::as_str)
                    .is_some_and(|old| old.ends_with("_ENTERPRISE"))
            {
                return Err(invalid(
                    "change RADIUS or per-network key security in the UniFi console",
                ));
            }
            if mode != WifiSecurityMode::Open && update.passphrase.is_none() {
                return Err(invalid(
                    "changing to personal security requires a new passphrase",
                ));
            }
            // Roaming and rekey settings apply across personal modes. Rebuild
            // credentials and mode-specific settings for the new security type.
            security.retain(|key, value| {
                !value.is_null()
                    && mode != WifiSecurityMode::Open
                    && match key.as_str() {
                        "fastRoamingEnabled" | "groupRekeyIntervalSeconds" => true,
                        "pmfMode" => mode != WifiSecurityMode::Wpa3Personal,
                        "saeConfiguration" => mode != WifiSecurityMode::Wpa2Personal,
                        _ => false,
                    }
            });
            security.insert("type".into(), json!(kind));
            security_defaults(&mut security, target == "STANDARD");
        }
    }
    if target == "IOT_OPTIMIZED"
        && (changed_type || update.security_mode.is_some())
        && !matches!(
            security.get("type").and_then(Value::as_str),
            Some("OPEN" | "WPA2_PERSONAL" | "WPA2_ENTERPRISE")
        )
    {
        return Err(invalid("IoT WiFi supports only open or WPA2 security"));
    }
    if changed_type {
        if target == "IOT_OPTIMIZED" {
            security.remove("fastRoamingEnabled");
            security.remove("pmfMode");
            security.remove("groupRekeyIntervalSeconds");
        } else {
            security_defaults(&mut security, true);
        }
    }
    if let Some(passphrase) = &update.passphrase {
        if security.get("type").is_some_and(|kind| kind == "OPEN") {
            return Err(invalid("open WiFi does not take a passphrase"));
        }
        security.insert("passphrase".into(), json!(passphrase));
    }
    Ok(Value::Object(security))
}

pub(super) fn update_radio(
    body: &mut Map<String, Value>,
    existing: &WifiBroadcastDetailsResponse,
    update: &UpdateWifiBroadcastRequest,
    target: &str,
) -> Result<(), CoreError> {
    if update.broadcast_type.is_some() && !matches!(target, "STANDARD" | "IOT_OPTIMIZED") {
        return Err(invalid("expected STANDARD or IOT_OPTIMIZED"));
    }
    if target == "IOT_OPTIMIZED" && existing.broadcast_type != target {
        if body
            .get("hotspotConfiguration")
            .is_some_and(|value| !value.is_null())
        {
            return Err(invalid(
                "IoT WiFi cannot preserve a hotspot. Remove the hotspot in the console before changing type",
            ));
        }
        for key in [
            "broadcastingFrequenciesGHz",
            "bandSteeringEnabled",
            "arpProxyEnabled",
            "bssTransitionEnabled",
            "advertiseDeviceName",
            "mloEnabled",
            "dtimPeriodByFrequencyGHzOverride",
            "handoffSuggestionsConfiguration",
            "hotspotConfiguration",
            "dnsAssistanceConfiguration",
        ] {
            body.remove(key);
        }
    }
    if let Some(bands) = &update.frequencies_ghz {
        if target != "STANDARD" {
            return Err(invalid("frequencies require a standard WiFi broadcast"));
        }
        if bands.is_empty()
            || bands
                .iter()
                .enumerate()
                .any(|(i, band)| ![2.4, 5.0, 6.0].contains(band) || bands[..i].contains(band))
        {
            return Err(invalid("choose distinct WiFi bands from 2.4, 5 and 6 GHz"));
        }
        body.insert(
            "broadcastingFrequenciesGHz".into(),
            Value::Array(super::wifi_frequency_values(bands)),
        );
        if bands.len() == 1 {
            body.remove("bandSteeringEnabled");
        }
    }
    Ok(())
}
