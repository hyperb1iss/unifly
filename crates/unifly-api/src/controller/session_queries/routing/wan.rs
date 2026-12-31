use std::net::IpAddr;

use serde_json::{Value, json};

use super::{
    WanIpv6, WanUpdate, invalid, private_error, project, unverified_write, valid_id, verify,
};
use crate::controller::support::require_session;
use crate::{Controller, CoreError};

const FIELDS: &[&str] = &[
    "name",
    "enabled",
    "wan_networkgroup",
    "wan_type",
    "wan_ip",
    "wan_gateway",
    "wan_netmask",
    "wan_dns_preference",
    "wan_dns1",
    "wan_dns2",
    "wan_type_v6",
    "wan_ipv6",
    "wan_gateway_v6",
    "wan_prefixlen",
    "wan_ipv6_dns_preference",
    "wan_ipv6_dns1",
    "wan_ipv6_dns2",
    "wan_dhcpv6_pd_size_auto",
    "wan_dhcpv6_pd_size",
    "ipv6_wan_delegation_type",
    "wan_vlan_enabled",
    "wan_vlan",
    "wan_load_balance_type",
    "wan_failover_priority",
    "wan_load_balance_weight",
];

fn addresses(value: &Value) -> Vec<IpAddr> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .chain(std::iter::once(value))
        .filter_map(|v| v.as_str()?.parse().ok())
        .collect()
}

// A gateway reports WAN under wan1, then WAN2 under wan2. Prefer the
// explicit network group on the interface when a port was reassigned.
fn runtime<'a>(group: &str, devices: &'a [Value]) -> Option<&'a Value> {
    let mut matches = devices
        .iter()
        .filter(|d| d["state"] != 0 && d["adopted"] != false)
        .filter_map(Value::as_object)
        .flat_map(|d| d.iter())
        .filter(|(key, value)| {
            key.strip_prefix("wan")
                .is_some_and(|n| n.parse::<u8>().is_ok())
                && value.is_object()
        })
        .filter(|(key, value)| {
            value["networkgroup"].as_str().map_or_else(
                || {
                    if group == "WAN" {
                        *key == "wan1"
                    } else {
                        key.eq_ignore_ascii_case(group)
                    }
                },
                |network| network.eq_ignore_ascii_case(group),
            )
        })
        .map(|(_, value)| value);
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

fn enrich(config: &Value, active: Option<&Value>, base: &Value) -> Result<Value, CoreError> {
    let mut row = project(config, FIELDS)?;
    row["session_id"] = row["id"].take();
    row["id"] = base
        .get("id")
        .or_else(|| {
            config
                .get("external_id")
                .filter(|id| id.as_str().is_some_and(valid_id))
        })
        .unwrap_or(&row["session_id"])
        .clone();
    let link = active.unwrap_or(&Value::Null);
    row["up"] = json!(link["up"].as_bool());
    row["ipv6"] = json!(addresses(&link["ipv6"]));
    let live = if link["up"] == false {
        &Value::Null
    } else {
        link
    };
    for (key, alias, configured) in [
        ("ip", "ip", "wan_ip"),
        ("gateway", "gateways", "wan_gateway"),
    ] {
        let ip = [&live[key], &live[alias], &base[key]]
            .into_iter()
            .find_map(|v| addresses(v).into_iter().next())
            .or_else(|| {
                if config["wan_type"] == "static" {
                    addresses(&config[configured]).into_iter().next()
                } else {
                    None
                }
            });
        row[key] = json!(ip);
    }
    let dns = [&live["dns"], &live["nameservers"], &base["dns"]]
        .into_iter()
        .map(addresses)
        .find(|ips| !ips.is_empty())
        .unwrap_or_else(|| {
            if config["wan_dns_preference"] == "manual" {
                ["wan_dns1", "wan_dns2"]
                    .iter()
                    .flat_map(|key| addresses(&config[key]))
                    .collect()
            } else {
                Vec::new()
            }
        });
    row["dns"] = json!(dns);
    Ok(row)
}

impl Controller {
    /// Join the Integration identity and Session configuration to gateway
    /// telemetry without exposing PPPoE credentials or device records.
    pub async fn wan_details(&self) -> Result<Vec<Value>, CoreError> {
        let session = self.inner.session_client.lock().await.clone();
        let mut base = Vec::new();
        if session.is_none() || self.has_integration_access().await {
            match self.list_wans().await {
                Ok(wans) => base.extend(wans.iter().map(|wan| json!(wan))),
                Err(_) if session.is_some() => {
                    tracing::warn!("Integration WAN inventory unavailable, using Session");
                }
                Err(err) => return Err(err),
            }
        }
        let Some(session) = session else {
            return Ok(base);
        };
        let records = match session.list_network_conf().await {
            Ok(rows) => rows,
            Err(_) if !base.is_empty() => {
                tracing::warn!("Session WAN details unavailable, showing Integration fields only");
                return Ok(base);
            }
            Err(err) => return Err(private_error(err)),
        };
        let configs: Vec<_> = records.iter().filter(|r| r["purpose"] == "wan").collect();
        if configs.is_empty() {
            return Ok(base);
        }
        let devices = session
            .get::<Value>(session.site_url("stat/device"))
            .await
            .unwrap_or_else(|_| {
                tracing::warn!("gateway WAN telemetry unavailable");
                Vec::new()
            });
        let mut out = Vec::new();
        for config in &configs {
            let group = config["wan_networkgroup"]
                .as_str()
                .or((configs.len() == 1).then_some("WAN"));
            let active = group.and_then(|name| runtime(name, &devices));
            let index = base.iter().position(|row| {
                row["id"] == config["external_id"]
                    || (config["external_id"].is_null()
                        && config["name"].is_string()
                        && row["name"] == config["name"]
                        && configs
                            .iter()
                            .filter(|c| c["name"] == config["name"])
                            .count()
                            == 1
                        && base.iter().filter(|r| r["name"] == config["name"]).count() == 1)
            });
            let prior = index.map_or(Value::Null, |i| base.remove(i));
            out.push(enrich(config, active, &prior)?);
        }
        out.extend(base);
        Ok(out)
    }

    /// Only a WAN record can receive this partial PUT. Never round-trip a
    /// masked PPPoE password or send a network's unrelated settings.
    pub async fn update_wan(&self, session_id: &str, changes: &WanUpdate) -> Result<(), CoreError> {
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        let target = |row: &&Value| {
            row["purpose"] == "wan" && row["_id"] == session_id && valid_id(session_id)
        };
        let rows = session.list_network_conf().await.map_err(private_error)?;
        let current = rows
            .iter()
            .find(target)
            .ok_or_else(|| invalid("expected a WAN Session ID"))?;
        let patch = changes.payload(current)?;
        session
            .update_network_conf(session_id, &patch)
            .await
            .map_err(private_error)?;
        let saved = session
            .list_network_conf()
            .await
            .map_err(|_| unverified_write(&format!("wans get {session_id}")))?;
        verify(saved.iter().find(target), &patch)
    }
}

impl WanUpdate {
    fn payload(&self, current: &Value) -> Result<Value, CoreError> {
        let mut patch = json!({});
        match self.ipv6 {
            None => {}
            Some(WanIpv6::Disabled) => {
                patch["wan_type_v6"] = json!("disabled");
                patch["ipv6_wan_delegation_type"] = json!("none");
            }
            Some(WanIpv6::Dhcpv6) => {
                patch["wan_type_v6"] = json!("dhcpv6");
                patch["ipv6_wan_delegation_type"] = json!("pd");
            }
            Some(WanIpv6::Slaac) => patch["wan_type_v6"] = json!("slaac"),
            Some(WanIpv6::Static {
                address,
                prefix,
                gateway,
            }) => {
                if prefix > 128 {
                    return Err(invalid("invalid IPv6 prefix"));
                }
                patch["wan_type_v6"] = json!("static");
                patch["ipv6_wan_delegation_type"] = json!("none");
                patch["wan_ipv6"] = json!(address);
                patch["wan_prefixlen"] = json!(prefix);
                patch["wan_gateway_v6"] = json!(gateway);
            }
        }
        let mode = patch
            .get("wan_type_v6")
            .unwrap_or(&current["wan_type_v6"])
            .as_str();
        if mode == Some("disabled") && self.dns_v6.as_ref().is_some_and(|ips| !ips.is_empty()) {
            return Err(invalid("enable IPv6 before setting IPv6 DNS"));
        }
        if let Some(size) = self.pd_size {
            if !matches!(mode, Some("dhcpv6" | "slaac")) || size > 64 {
                return Err(invalid(
                    "prefix delegation requires DHCPv6 or SLAAC and a size up to 64",
                ));
            }
            patch["ipv6_wan_delegation_type"] = json!("pd");
            patch["wan_dhcpv6_pd_size_auto"] = json!(size == 0);
            if size != 0 {
                patch["wan_dhcpv6_pd_size"] = json!(size);
            }
        }
        if let Some(ips) = &self.dns {
            dns(&mut patch, "wan_dns", ips)?;
        }
        if let Some(ips) = &self.dns_v6 {
            dns(&mut patch, "wan_ipv6_dns", ips)?;
        }
        if patch == json!({}) {
            return Err(invalid("supply a DNS or IPv6 change"));
        }
        Ok(patch)
    }
}

fn dns<T: ToString>(patch: &mut Value, key: &str, ips: &[T]) -> Result<(), CoreError> {
    if ips.len() > 2 {
        return Err(invalid("supply at most two DNS servers per address family"));
    }
    patch[format!("{key}_preference")] = json!(if ips.is_empty() { "auto" } else { "manual" });
    for slot in 1..=2 {
        patch[format!("{key}{slot}")] = json!(
            ips.get(slot - 1)
                .map(ToString::to_string)
                .unwrap_or_default()
        );
    }
    Ok(())
}
