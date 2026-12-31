//! Classic WAN, static route and dynamic DNS records.

use std::net::{Ipv4Addr, Ipv6Addr};

use secrecy::{ExposeSecret, SecretString};
use serde_json::{Value, json};

use super::common::{private_error, unverified_write, valid_id};
use super::unredacted::ensure_real_secret;
use crate::controller::support::require_session;
use crate::{Controller, CoreError};

mod wan;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoutingTable {
    StaticRoutes,
    DynamicDns,
}

#[derive(Clone, Debug)]
pub enum WanIpv6 {
    Disabled,
    Dhcpv6,
    Slaac,
    Static {
        address: Ipv6Addr,
        prefix: u8,
        gateway: Ipv6Addr,
    },
}

/// Omit a DNS list to keep it, or supply an empty list to return to automatic DNS.
#[derive(Clone, Debug, Default)]
pub struct WanUpdate {
    pub dns: Option<Vec<Ipv4Addr>>,
    pub dns_v6: Option<Vec<Ipv6Addr>>,
    pub ipv6: Option<WanIpv6>,
    /// Prefix delegation size. Zero selects automatic sizing.
    pub pd_size: Option<u8>,
}

fn invalid(message: &str) -> CoreError {
    CoreError::ValidationFailed {
        message: message.into(),
    }
}

fn failed(message: &str) -> CoreError {
    CoreError::OperationFailed {
        message: message.into(),
    }
}

fn project(row: &Value, fields: &[&str]) -> Result<Value, CoreError> {
    let id = row["_id"]
        .as_str()
        .filter(|id| valid_id(id))
        .ok_or_else(|| failed("invalid routing record ID"))?;
    let mut out = json!({"id": id});
    for &key in fields {
        if let Some(value) = row.get(key).filter(|v| !v.is_array() && !v.is_object()) {
            out[key] = value.clone();
        }
    }
    Ok(out)
}

fn verify(row: Option<&Value>, patch: &Value) -> Result<(), CoreError> {
    let row = row.ok_or_else(|| {
        failed("controller accepted the change but the record is missing. Check before retrying")
    })?;
    if let Some(fields) = patch.as_object() {
        for (key, value) in fields {
            // These credentials can be masked or absent on read. UniFi omits cleared DNS slots.
            if !matches!(key.as_str(), "login" | "x_password")
                && row.get(key) != Some(value)
                && !(key.contains("dns") && value == "" && row[key].is_null())
            {
                return Err(failed(&format!(
                    "controller accepted the change but did not confirm {key}. Check before retrying"
                )));
            }
        }
    }
    Ok(())
}

const ROUTE: &[&str] = &[
    "name",
    "enabled",
    "static-route_network",
    "static-route_distance",
    "static-route_type",
    "static-route_nexthop",
    "static-route_interface",
    "gateway_type",
    "gateway_device",
    "managed_by",
    "type",
];
const DDNS: &[&str] = &["service", "interface", "host_name"];

impl RoutingTable {
    fn path(self) -> &'static str {
        match self {
            Self::StaticRoutes => "rest/routing",
            Self::DynamicDns => "rest/dynamicdns",
        }
    }

    fn inspect(self) -> &'static str {
        match self {
            Self::StaticRoutes => "wans routes list --all",
            Self::DynamicDns => "wans ddns list --all",
        }
    }

    fn entry(self, id: &str) -> Result<String, CoreError> {
        if !valid_id(id) {
            return Err(invalid("expected a routing record ID"));
        }
        Ok(format!("{}/{id}", self.path()))
    }

    fn record(self, row: &Value) -> Result<Value, CoreError> {
        let (fields, name) = match self {
            Self::StaticRoutes => (ROUTE, "name"),
            Self::DynamicDns => (DDNS, "host_name"),
        };
        if row[name].as_str().is_none_or(str::is_empty) {
            return Err(failed("missing name in routing record"));
        }
        project(row, fields)
    }
}

impl Controller {
    /// Project only displayable fields. DDNS login, password, server URLs and
    /// provider options can all carry authentication material.
    pub async fn list_routing_records(&self, table: RoutingTable) -> Result<Vec<Value>, CoreError> {
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        let rows: Vec<Value> = session
            .get(session.site_url(table.path()))
            .await
            .map_err(private_error)?;
        rows.iter()
            .filter(|r| table != RoutingTable::StaticRoutes || r["type"] == "static-route")
            .map(|row| table.record(row))
            .collect()
    }

    async fn write_routing_record(
        &self,
        table: RoutingTable,
        id: Option<&str>,
        patch: &Value,
    ) -> Result<Option<Value>, CoreError> {
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        let id = if let Some(id) = id {
            let endpoint = table.entry(id)?;
            // The routing collection may also contain non-static records.
            let current = self.require_record(table, id).await?;
            if table == RoutingTable::DynamicDns
                && patch
                    .get("service")
                    .is_some_and(|v| v != &current["service"])
                && (patch.get("login").is_none() || patch.get("x_password").is_none())
            {
                return Err(invalid(
                    "supply both credentials when changing the dynamic DNS provider",
                ));
            }
            session
                .put::<Value>(session.site_url(&endpoint), patch)
                .await
                .map_err(private_error)?;
            id.to_owned()
        } else {
            let created = session
                .post::<Value>(session.site_url(table.path()), patch)
                .await
                .map_err(private_error)?;
            let Some(id) = created
                .first()
                .and_then(|r| r["_id"].as_str())
                .filter(|id| valid_id(id))
            else {
                return Ok(None);
            };
            id.to_owned()
        };
        let saved = self
            .list_routing_records(table)
            .await
            .map_err(|_| unverified_write(table.inspect()))?
            .into_iter()
            .find(|row| row["id"] == id);
        verify(saved.as_ref(), patch)?;
        Ok(saved)
    }

    async fn require_record(&self, table: RoutingTable, id: &str) -> Result<Value, CoreError> {
        if let Some(row) = self
            .list_routing_records(table)
            .await?
            .into_iter()
            .find(|row| row["id"] == id)
        {
            Ok(row)
        } else {
            Err(CoreError::NotFound {
                entity_type: match table {
                    RoutingTable::StaticRoutes => "static route",
                    RoutingTable::DynamicDns => "dynamic DNS",
                }
                .into(),
                identifier: id.into(),
            })
        }
    }

    pub async fn delete_routing_record(
        &self,
        table: RoutingTable,
        id: &str,
    ) -> Result<(), CoreError> {
        let path = table.entry(id)?;
        self.require_record(table, id).await?;
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        session
            .delete::<Value>(session.site_url(&path))
            .await
            .map_err(private_error)?;
        if self
            .list_routing_records(table)
            .await
            .map_err(|_| unverified_write(table.inspect()))?
            .iter()
            .any(|row| row["id"] == id)
        {
            return Err(failed("controller still reports the deleted record"));
        }
        Ok(())
    }

    /// Create (no ID) or patch a static route. UniFi merges classic PUTs.
    pub async fn write_static_route(
        &self,
        id: Option<&str>,
        fields: &Value,
    ) -> Result<Option<Value>, CoreError> {
        let map = fields
            .as_object()
            .filter(|m| !m.is_empty())
            .ok_or_else(|| invalid("supply route fields"))?;
        for (key, value) in map {
            let text = value.as_str().unwrap_or_default();
            let valid = match key.as_str() {
                "name" => !text.trim().is_empty(),
                "enabled" => value.is_boolean(),
                "static-route_distance" => value.as_u64().is_some_and(|d| (1..=255).contains(&d)),
                "static-route_network" => valid_cidr(text),
                "static-route_type" => {
                    matches!(text, "nexthop-route" | "interface-route" | "blackhole")
                }
                "static-route_nexthop" => text.parse::<std::net::IpAddr>().is_ok(),
                "static-route_interface" => valid_id(text),
                _ => false,
            };
            if !valid {
                return Err(invalid(
                    "invalid static route fields. Check name, destination, distance and next hop",
                ));
            }
        }
        let mut patch = fields.clone();
        if id.is_none() {
            if ![
                "name",
                "enabled",
                "static-route_network",
                "static-route_type",
            ]
            .iter()
            .all(|key| map.contains_key(*key))
            {
                return Err(invalid(
                    "supply name, enabled state, destination and route target",
                ));
            }
            patch["type"] = json!("static-route");
            patch["gateway_type"] = json!("default");
        }
        if let Some(kind) = map.get("static-route_type")
            && ((kind == "nexthop-route") != map.contains_key("static-route_nexthop")
                || (kind == "interface-route") != map.contains_key("static-route_interface"))
        {
            return Err(invalid("route target does not match route type"));
        }
        self.write_routing_record(RoutingTable::StaticRoutes, id, &patch)
            .await
    }

    /// Credentials stay out of read models and command arguments.
    pub async fn write_dynamic_dns(
        &self,
        id: Option<&str>,
        fields: &Value,
        login: Option<&SecretString>,
        password: Option<&SecretString>,
    ) -> Result<Option<Value>, CoreError> {
        let map = fields
            .as_object()
            .ok_or_else(|| invalid("expected dynamic DNS fields"))?;
        if map.iter().any(|(k, v)| {
            !DDNS.contains(&k.as_str()) || v.as_str().is_none_or(|s| s.trim().is_empty())
        }) {
            return Err(invalid("invalid dynamic DNS fields"));
        }
        if id.is_none()
            && (!DDNS.iter().all(|k| map.contains_key(*k)) || login.is_none() || password.is_none())
        {
            return Err(invalid(
                "supply service, interface, hostname and credentials",
            ));
        }
        if map.is_empty() && login.is_none() && password.is_none() {
            return Err(invalid("supply a dynamic DNS change"));
        }
        let mut patch = fields.clone();
        for (key, secret) in [("login", login), ("x_password", password)] {
            if let Some(secret) = secret {
                let secret = secret.expose_secret();
                ensure_real_secret(key, Some(secret))?;
                if secret.trim().is_empty() {
                    return Err(invalid("empty dynamic DNS credential"));
                }
                patch[key] = json!(secret);
            }
        }
        self.write_routing_record(RoutingTable::DynamicDns, id, &patch)
            .await
    }
}

fn valid_cidr(value: &str) -> bool {
    let Some((ip, prefix)) = value.split_once('/') else {
        return false;
    };
    let Ok(prefix) = prefix.parse::<u8>() else {
        return false;
    };
    match ip.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(addr)) => {
            prefix <= 32 && u32::from(addr).trailing_zeros() >= u32::from(32 - prefix)
        }
        Ok(std::net::IpAddr::V6(addr)) => {
            prefix <= 128 && u128::from(addr).trailing_zeros() >= u32::from(128 - prefix)
        }
        Err(_) => false,
    }
}
