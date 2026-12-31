//! Resolve and validate every entry before sending one device update.

use std::collections::HashSet;

use serde::Serialize;
use serde_json::{Value, json};

use super::{
    ApplyPortEntry, ApplyPortsRequest, ApplyPortsSummary, Controller, CoreError, MacAddress,
    PortMode, PortProfile, apply_update, build_network_lookup, build_profile, entry_is_empty_patch,
    entry_to_update, port_idx, raw_device_id, require_session,
};

/// A changed physical port. A reset removes its override, leaving defaults
/// that only the controller can determine.
#[derive(Debug, Clone, Serialize)]
pub struct PortChange {
    pub before: PortProfile,
    pub after: Option<PortProfile>,
    pub uplink: bool,
}

struct Plan {
    overrides: Vec<Value>,
    changes: Vec<PortChange>,
}

impl Controller {
    /// Resolve a port configuration against the current device without writing it.
    pub async fn preview_device_ports(
        &self,
        mac: &MacAddress,
        request: &ApplyPortsRequest,
    ) -> Result<Vec<PortChange>, CoreError> {
        let (device, networks) = self.port_state(mac).await?;
        Ok(plan(&device, &networks, request)?.changes)
    }

    /// Merge a batch into the current overrides. Skip unchanged ports, write
    /// once, then check the stored settings for each change.
    pub async fn apply_device_ports(
        &self,
        mac: &MacAddress,
        request: &ApplyPortsRequest,
    ) -> Result<ApplyPortsSummary, CoreError> {
        self.apply_device_ports_with_preview(mac, request, None)
            .await
    }

    /// Apply the request only if it still produces the changes the operator
    /// reviewed. The controller must receive a fresh copy of unrelated ports.
    pub async fn apply_device_ports_with_preview(
        &self,
        mac: &MacAddress,
        request: &ApplyPortsRequest,
        preview: Option<&[PortChange]>,
    ) -> Result<ApplyPortsSummary, CoreError> {
        let _write = self.inner.port_writes.acquire(mac).await;
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        let device = session.get_device_raw(mac.as_str()).await?.ok_or_else(|| {
            CoreError::DeviceNotFound {
                identifier: mac.to_string(),
            }
        })?;
        let networks = session.list_network_conf().await?;
        let Plan { overrides, changes } = plan(&device, &networks, request)?;
        if let Some(expected) = preview
            && (expected.len() != changes.len()
                || !expected.iter().zip(&changes).all(|(left, right)| {
                    left.uplink == right.uplink
                        && same_settings(&left.before, &right.before)
                        && match (&left.after, &right.after) {
                            (None, None) => true,
                            (Some(a), Some(b)) => same_settings(a, b),
                            _ => false,
                        }
                }))
        {
            return Err(CoreError::ValidationFailed {
                message: "Port settings changed during confirmation. Preview the changes again."
                    .into(),
            });
        }
        if changes.is_empty() {
            return Ok(ApplyPortsSummary::default());
        }

        let id = raw_device_id(&device, mac)?;
        session.update_device_port_overrides(id, overrides).await?;
        let saved = session
            .get_device_raw(mac.as_str())
            .await
            .map_err(|error| CoreError::OperationFailed {
                message: format!(
                    "Controller accepted the update on {mac} but verification failed: {error}"
                ),
            })?
            .filter(|saved| saved["_id"] == id)
            .ok_or_else(|| CoreError::OperationFailed {
                message: format!(
                    "Controller accepted the update but device {mac} was missing on readback"
                ),
            })?;
        verify(&saved, &networks, &changes)
    }
}

pub(super) fn physical_port(device: &Value, index: u32) -> Result<&Value, CoreError> {
    device["port_table"]
        .as_array()
        .and_then(|table| {
            table
                .iter()
                .find(|row| index != 0 && port_idx(row) == Some(index))
        })
        .ok_or_else(|| CoreError::ValidationFailed {
            message: format!("port {index} does not exist in the device's physical port table"),
        })
}

pub(super) fn overrides(device: &Value) -> Result<Vec<Value>, CoreError> {
    match &device["port_overrides"] {
        Value::Null => Ok(Vec::new()),
        Value::Array(rows) => Ok(rows.clone()),
        _ => Err(CoreError::ValidationFailed {
            message: "Invalid port_overrides on device, expected an array".into(),
        }),
    }
}

fn plan(
    device: &Value,
    networks: &[Value],
    request: &ApplyPortsRequest,
) -> Result<Plan, CoreError> {
    let mut overrides = overrides(device)?;
    let lookup = build_network_lookup(networks);
    let mut changes = Vec::new();
    let mut seen = HashSet::new();
    for entry in &request.ports {
        let index = entry.index;
        let row = physical_port(device, index)?;
        if !seen.insert(index) {
            return Err(CoreError::ValidationFailed {
                message: format!("port {index} appears more than once"),
            });
        }
        if entry_is_empty_patch(entry) {
            continue;
        }

        let current = overrides
            .iter_mut()
            .find(|value| port_idx(value) == Some(index));
        let before = build_profile(index, Some(row), current.as_deref(), &lookup);
        let after = if entry.reset {
            if current.is_none() {
                continue;
            }
            overrides.retain(|value| port_idx(value) != Some(index));
            None
        } else {
            let next = merge(entry, networks, &before, current.as_deref())?;
            let after = build_profile(index, Some(row), Some(&next), &lookup);
            if same_settings(&before, &after) {
                continue;
            }
            match current {
                Some(previous) => *previous = next,
                None => overrides.push(next),
            }
            Some(after)
        };
        changes.push(PortChange {
            before,
            after,
            uplink: row["is_uplink"] == true
                || port_idx(&device["uplink"]) == Some(index)
                || device["uplink_port"] == index,
        });
    }
    Ok(Plan { overrides, changes })
}

fn merge(
    entry: &ApplyPortEntry,
    networks: &[Value],
    before: &PortProfile,
    current: Option<&Value>,
) -> Result<Value, CoreError> {
    let mut update = entry_to_update(entry, networks)?;
    // A JSONC patch never opts into all VLANs by omission. Inline flags
    // explicitly request tagged_all to retain their documented default.
    if update.tagged_network_ids.is_none() && entry.tagged_all != Some(true) {
        if entry.tagged_all == Some(false)
            && before.tagged_all
            && !matches!(update.mode, Some(PortMode::Access | PortMode::Mirror))
        {
            return Err(CoreError::ValidationFailed {
                message: format!(
                    "port {}: specify tagged_network_ids to restrict an all-VLAN trunk",
                    entry.index
                ),
            });
        }
        if update.mode == Some(PortMode::Trunk) {
            if before.mode != PortMode::Trunk {
                return Err(CoreError::ValidationFailed {
                    message: format!(
                        "port {}: specify tagged_network_ids or tagged_all=true for a new trunk",
                        entry.index
                    ),
                });
            }
            update.mode = None;
        }
    }

    let mut next = current
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    next.insert("port_idx".into(), json!(entry.index));
    apply_update(&mut next, &update);
    Ok(Value::Object(next))
}

fn same_settings(left: &PortProfile, right: &PortProfile) -> bool {
    left.index == right.index
        && left.name == right.name
        && left.mode == right.mode
        && left.native_network_id == right.native_network_id
        && left.tagged_all == right.tagged_all
        && left.poe_mode == right.poe_mode
        && left.speed_setting == right.speed_setting
        && left.tagged_network_ids.iter().collect::<HashSet<_>>()
            == right.tagged_network_ids.iter().collect()
}

fn verify(
    device: &Value,
    networks: &[Value],
    changes: &[PortChange],
) -> Result<ApplyPortsSummary, CoreError> {
    let saved = overrides(device)?;
    let lookup = build_network_lookup(networks);
    let mut summary = ApplyPortsSummary::default();
    for change in changes {
        let index = change.before.index;
        let row = physical_port(device, index)?;
        let current = saved.iter().find(|value| port_idx(value) == Some(index));
        match (&change.after, current) {
            (None, None) => summary.reset += 1,
            (Some(expected), Some(raw))
                if same_settings(
                    expected,
                    &build_profile(index, Some(row), Some(raw), &lookup),
                ) =>
            {
                summary.applied += 1;
            }
            _ => {
                return Err(CoreError::OperationFailed {
                    message: format!(
                        "Controller accepted the update but port {index} does not match on readback. Check devices ports with the same profile, controller and site before retrying."
                    ),
                });
            }
        }
    }
    Ok(summary)
}

#[cfg(test)]
mod tests;
