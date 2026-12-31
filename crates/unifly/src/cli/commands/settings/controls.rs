use std::collections::HashSet;
use std::net::IpAddr;
use std::num::NonZeroU16;

use clap::Args;
use secrecy::ExposeSecret;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use unifly_api::Controller;

use crate::cli::args::{
    DnsShieldPatch, GeoPatch, GlobalOpts, InspectionMode, IpsExclusion, IpsPatch, MdnsPatch,
    NetflowPatch, SettingAction, SuppressionPatch, SyslogPatch,
};
use crate::cli::commands::util::read_json_file;
use crate::cli::error::CliError;

pub(super) trait Section: Args + Serialize + DeserializeOwned + Send {
    const KEY: &'static str;

    fn allow_secret_removal(&self) -> bool {
        false
    }

    fn patch(&self, current: &Value) -> Result<Value, CliError>;
}

pub(super) async fn handle<T: Section>(
    controller: &Controller,
    action: SettingAction<T>,
    global: &GlobalOpts,
) -> Result<(), CliError> {
    let current = controller.get_site_setting(T::KEY).await?;
    let SettingAction::Set { fields, from_file } = action else {
        return super::show_section(current, false, global);
    };
    let allow_secret_removal = fields.allow_secret_removal();
    let input = if let Some(file) = from_file {
        let value = read_json_file(&file)?;
        if !value.is_object() || has_null(&value) {
            return Err(invalid(
                "from-file",
                "expected a JSON object without null values",
            ));
        }
        // Serde type errors may include the original value, including a private DNS stamp.
        serde_json::from_value::<T>(value).map_err(|_| {
            invalid(
                "from-file",
                format!("check field names and value types for '{}'", T::KEY),
            )
        })?
    } else {
        fields
    };
    let patch = input.patch(&current)?;
    if T::KEY == MdnsPatch::KEY && patch.get("enabled_for").is_some() {
        return save_mdns(controller, &current, patch, global.quiet).await;
    }
    super::save(
        controller,
        T::KEY,
        &current,
        patch,
        allow_secret_removal,
        global.quiet,
    )
    .await
}

/// The service list and scope have separate endpoints. Confirm the services
/// before changing their reach, then verify the combined result.
async fn save_mdns(
    controller: &Controller,
    current: &Value,
    patch: Value,
    quiet: bool,
) -> Result<(), CliError> {
    let Value::Object(fields) = patch else {
        return Err(invalid("mdns", "expected a settings object"));
    };
    let mut services = fields.clone();
    let scope: String = serde_json::from_value(services.remove("enabled_for").unwrap_or_default())?;
    let ids: Vec<String> = serde_json::from_value(
        services
            .remove("enabled_for_network_ids")
            .unwrap_or_default(),
    )?;
    let mixed = !services.is_empty();
    if mixed {
        super::save(
            controller,
            "mdns",
            current,
            Value::Object(services),
            false,
            true,
        )
        .await?;
    }
    if let Err(error) = controller.update_mdns_scope(&scope, &ids).await {
        if !mixed {
            return Err(error.into());
        }
        return Err(CliError::ApiError {
            code: "partial_mdns_update".into(),
            message: format!(
                "mDNS services were saved, but the scope change failed. Check `unifly settings mdns get` with the same profile, controller and site before retrying. {error}"
            ),
            request_id: None,
        });
    }
    super::verify(controller, "mdns", fields, quiet).await
}

fn has_null(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Object(fields) => fields.values().any(has_null),
        Value::Array(items) => items.iter().any(has_null),
        _ => false,
    }
}

fn invalid(field: &str, reason: impl Into<String>) -> CliError {
    CliError::Validation {
        field: field.into(),
        reason: reason.into(),
    }
}

/// Omitted flags and absent file fields leave controller values intact.
fn fields(input: &impl Serialize) -> Result<Value, CliError> {
    let mut patch = serde_json::to_value(input)?;
    let Some(object) = patch.as_object_mut() else {
        return Err(invalid("set", "expected a JSON object"));
    };
    object.retain(|_, value| !value.is_null());
    if object.is_empty() {
        return Err(invalid("set", "supply at least one setting to change"));
    }
    for (key, value) in object {
        if let Some(items) = value.as_array()
            && items
                .iter()
                .filter_map(Value::as_str)
                .any(|s| s.trim().is_empty())
        {
            return Err(invalid(key, "list entries cannot be blank"));
        }
    }
    Ok(patch)
}

fn populated(current: &Value, patch: &Value, key: &str) -> bool {
    patch
        .get(key)
        .or_else(|| current.get(key))
        .and_then(Value::as_array)
        .is_some_and(|items| !items.is_empty())
}

impl Section for DnsShieldPatch {
    const KEY: &'static str = "doh";

    fn allow_secret_removal(&self) -> bool {
        self.allow_secret_removal
    }

    fn patch(&self, current: &Value) -> Result<Value, CliError> {
        let mut patch = fields(self)?;
        let mut stamps = HashSet::new();
        for (index, server) in self.custom_servers.iter().flatten().enumerate() {
            let stamp = server.sdns_stamp.expose_secret();
            let valid_stamp = stamp.strip_prefix("sdns://").is_some_and(|data| {
                !data.is_empty()
                    && data
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            });
            if server.server_name.trim().is_empty() || !valid_stamp || !stamps.insert(stamp) {
                return Err(invalid(
                    "custom_servers",
                    "provide a name and a unique sdns:// stamp per server",
                ));
            }
            patch["custom_servers"][index]["sdns_stamp"] = json!(stamp);
        }
        let state = patch.get("state").unwrap_or(&current["state"]);
        if state == "manual" && !populated(current, &patch, "server_names") {
            return Err(invalid("server_names", "manual mode requires a server"));
        }
        if state == "custom" {
            let servers = patch
                .get("custom_servers")
                .unwrap_or(&current["custom_servers"]);
            if !servers
                .as_array()
                .is_some_and(|items| items.iter().any(|s| s["enabled"] == true))
            {
                return Err(invalid(
                    "custom_servers",
                    "custom mode requires an enabled resolver in custom_servers",
                ));
            }
        }
        Ok(patch)
    }
}

impl Section for IpsPatch {
    const KEY: &'static str = "ips";

    fn patch(&self, current: &Value) -> Result<Value, CliError> {
        let mut patch = fields(self)?;
        if let Some(mode) = self.ips_mode {
            patch["advanced_filtering_preference"] = json!(match mode {
                InspectionMode::Disabled => "disabled",
                InspectionMode::Ids | InspectionMode::Ips => "manual",
            });
        }
        if let Some(items) = &self.honeypot {
            let mut networks = HashSet::new();
            if items
                .iter()
                .any(|h| h.network_id.trim().is_empty() || !networks.insert(&h.network_id))
            {
                return Err(invalid("honeypot", "provide one address per network ID"));
            }
            patch["honeypot_enabled"] = json!(self.honeypot_enabled.unwrap_or(!items.is_empty()));
        }
        if patch["honeypot_enabled"] == true && !populated(current, &patch, "honeypot") {
            return Err(invalid(
                "honeypot",
                "provide a network ID and IP address before enabling",
            ));
        }
        Ok(patch)
    }
}

impl Section for SuppressionPatch {
    const KEY: &'static str = "ips_suppression";

    fn patch(&self, _: &Value) -> Result<Value, CliError> {
        let mut ids = HashSet::new();
        for alert in self.alerts.iter().flatten() {
            if alert.id == 0 || !ids.insert(alert.id) || alert.signature.trim().is_empty() {
                return Err(invalid(
                    "alerts",
                    "provide a signature and unique positive ID per alert",
                ));
            }
            let tracking = alert.tracking.as_deref().unwrap_or_default();
            match alert.kind.as_str() {
                "all" if tracking.is_empty() => {}
                "track" if !tracking.is_empty() => validate_exclusions(tracking)?,
                _ => {
                    return Err(invalid(
                        "alerts",
                        "use type all without targets or track with tracking entries",
                    ));
                }
            }
        }
        validate_exclusions(self.whitelist.as_deref().unwrap_or_default())?;
        fields(self)
    }
}

fn validate_exclusions(items: &[IpsExclusion]) -> Result<(), CliError> {
    for item in items {
        let valid = match item.mode.as_str() {
            "ip" => item.value.parse::<IpAddr>().is_ok(),
            "network" => !item.value.trim().is_empty(),
            "subnet" => item.value.split_once('/').is_some_and(|(ip, bits)| {
                ip.parse::<IpAddr>().is_ok_and(|addr| {
                    bits.parse::<u8>()
                        .is_ok_and(|n| n <= if addr.is_ipv4() { 32 } else { 128 })
                })
            }),
            _ => false,
        };
        if !valid || !matches!(item.direction.as_str(), "src" | "dest" | "both") {
            return Err(invalid(
                "exclusion",
                "expected src, dest or both with an ip, subnet (CIDR) or network ID",
            ));
        }
    }
    Ok(())
}

impl Section for GeoPatch {
    const KEY: &'static str = "usg_geo";

    fn patch(&self, current: &Value) -> Result<Value, CliError> {
        let filter = &self.ip_filtering;
        let mut changes = fields(filter)?;
        if let Some(codes) = &filter.countries {
            if codes
                .split(',')
                .any(|code| code.len() != 2 || !code.bytes().all(|c| c.is_ascii_alphabetic()))
            {
                return Err(invalid(
                    "countries",
                    "expected comma-separated two-letter country codes",
                ));
            }
            changes["countries"] = json!(codes.to_ascii_uppercase());
        }
        if filter
            .action
            .as_deref()
            .is_some_and(|s| !matches!(s, "allow" | "block"))
            || filter
                .traffic_direction
                .as_deref()
                .is_some_and(|s| !matches!(s, "ingress" | "egress" | "both"))
        {
            return Err(invalid(
                "ip_filtering",
                "use allow or block with ingress, egress or both",
            ));
        }
        let mut merged = current["ip_filtering"]
            .as_object()
            .cloned()
            .unwrap_or_default();
        if let Value::Object(fields) = changes {
            merged.extend(fields);
        }
        if merged.get("enabled") == Some(&Value::Bool(true))
            && !["action", "traffic_direction", "countries"]
                .iter()
                .all(|k| {
                    merged
                        .get(*k)
                        .and_then(Value::as_str)
                        .is_some_and(|s| !s.is_empty())
                })
        {
            return Err(invalid(
                "ip_filtering",
                "enable filtering with an action, direction and countries",
            ));
        }
        Ok(json!({"ip_filtering": merged}))
    }
}

impl Section for MdnsPatch {
    const KEY: &'static str = "mdns";

    fn patch(&self, current: &Value) -> Result<Value, CliError> {
        let mut patch = fields(self)?;
        if self.enabled_for.is_some() || self.enabled_for_network_ids.is_some() {
            let scope = self
                .enabled_for
                .as_deref()
                .or_else(|| current["enabled_for"].as_str());
            match scope {
                Some("some") if populated(current, &patch, "enabled_for_network_ids") => {
                    patch["enabled_for"] = json!("some");
                    if self.enabled_for_network_ids.is_none() {
                        patch["enabled_for_network_ids"] =
                            current["enabled_for_network_ids"].clone();
                    }
                }
                Some("all" | "none")
                    if self
                        .enabled_for_network_ids
                        .as_ref()
                        .is_none_or(Vec::is_empty) =>
                {
                    patch["enabled_for"] = json!(scope);
                    patch["enabled_for_network_ids"] = json!([]);
                }
                _ => {
                    return Err(invalid(
                        "enabled_for",
                        "choose all or none without IDs, or some with network IDs",
                    ));
                }
            }
        }
        if self
            .mode
            .as_deref()
            .is_some_and(|s| !matches!(s, "all" | "custom"))
            || (patch.get("mode").unwrap_or(&current["mode"]) == "custom"
                && !populated(current, &patch, "predefined_services")
                && !populated(current, &patch, "custom_services"))
        {
            return Err(invalid(
                "mode",
                "choose all, or custom with at least one service",
            ));
        }
        if self
            .predefined_services
            .iter()
            .flatten()
            .any(|s| s.code.trim().is_empty())
            || self
                .custom_services
                .iter()
                .flatten()
                .any(|s| s.name.trim().is_empty() || s.address.trim().is_empty())
        {
            return Err(invalid(
                "services",
                "provide a service code or a custom name and address",
            ));
        }
        Ok(patch)
    }
}

impl Section for SyslogPatch {
    const KEY: &'static str = "rsyslogd";

    fn patch(&self, current: &Value) -> Result<Value, CliError> {
        let patch = fields(self)?;
        let remote = patch.get("enabled").unwrap_or(&current["enabled"]) == true
            && patch
                .get("this_controller")
                .unwrap_or(&current["this_controller"])
                != true;
        if remote
            && patch
                .get("ip")
                .unwrap_or(&current["ip"])
                .as_str()
                .is_none_or(str::is_empty)
        {
            return Err(invalid("ip", "remote logging requires a collector address"));
        }
        if self
            .port
            .as_deref()
            .is_some_and(|p| p.parse::<NonZeroU16>().is_err())
            || (remote && self.port.is_none() && current["port"].is_null())
        {
            return Err(invalid("port", "provide a port from 1 to 65535"));
        }
        Ok(patch)
    }
}

impl Section for NetflowPatch {
    const KEY: &'static str = "netflow";

    fn patch(&self, current: &Value) -> Result<Value, CliError> {
        let patch = fields(self)?;
        if self.flow_version.is_some_and(|v| !matches!(v, 5 | 9 | 10)) {
            return Err(invalid("version", "choose 5, 9 or 10"));
        }
        if self.port.is_some_and(|p| p.get() < 1024) {
            return Err(invalid(
                "port",
                "provide a collector port from 1024 to 65535",
            ));
        }
        if self
            .sampling_rate
            .is_some_and(|n| !(2..=16383).contains(&n))
            || self
                .sampling_mode
                .as_deref()
                .is_some_and(|s| !matches!(s, "hash" | "random" | "deterministic" | "off"))
        {
            return Err(invalid(
                "sampling",
                "use hash, random, deterministic or off and a rate from 2 to 16383",
            ));
        }
        let enabled = patch.get("enabled").unwrap_or(&current["enabled"]) == true;
        if self
            .server
            .as_deref()
            .is_some_and(|s| s.parse::<IpAddr>().is_err() && url::Host::parse(s).is_err())
            || enabled
                && patch
                    .get("server")
                    .unwrap_or(&current["server"])
                    .as_str()
                    .is_none_or(str::is_empty)
        {
            return Err(invalid(
                "server",
                "provide a collector hostname or IP address",
            ));
        }
        if enabled && !populated(current, &patch, "network_ids") {
            return Err(invalid(
                "network_ids",
                "select at least one network for flow export",
            ));
        }
        Ok(patch)
    }
}
