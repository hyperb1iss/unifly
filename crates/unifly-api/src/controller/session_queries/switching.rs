use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::common::{redact_sensitive_value, unverified_write, valid_id};
use crate::controller::support::require_session;
use crate::{Controller, CoreError};

/// Reusable site profile, distinct from a port's effective configuration.
#[derive(Debug, Serialize, Deserialize)]
pub struct SwitchPortProfile {
    #[serde(alias = "_id")]
    pub id: String,
    pub name: String,
    #[serde(flatten)]
    pub fields: Map<String, Value>,
}

const PROFILES: &str = "rest/portconf";
const INSPECT: &str = "devices port-profiles list --all";

fn invalid(reason: &str) -> CoreError {
    CoreError::ValidationFailed {
        message: format!("invalid switch port profile: {reason}"),
    }
}

fn profile_path(id: &str) -> Result<String, CoreError> {
    if !valid_id(id) {
        return Err(invalid("expected a profile ID"));
    }
    Ok(format!("{PROFILES}/{id}"))
}

fn parse(value: &Value) -> Result<Arc<SwitchPortProfile>, CoreError> {
    serde_json::from_value::<SwitchPortProfile>(redact_sensitive_value(value))
        .ok()
        .filter(|p| {
            valid_id(&p.id) && !p.name.trim().is_empty() && !p.name.contains(char::is_control)
        })
        .map(Arc::new)
        .ok_or_else(|| CoreError::Api {
            message: "expected a switch port profile with an ID and name".into(),
            code: None,
            status: None,
        })
}

fn payload(body: &Value, create: bool) -> Result<&Map<String, Value>, CoreError> {
    let fields = body
        .as_object()
        .filter(|map| !map.is_empty())
        .ok_or_else(|| invalid("expected a nonempty object"))?;
    if create && !fields.contains_key("name") {
        return Err(invalid("name is required"));
    }
    for (key, value) in fields {
        let text = value.as_str().unwrap_or_default();
        let valid = match key.as_str() {
            "name" => !text.trim().is_empty() && !text.contains(char::is_control),
            "native_networkconf_id" => valid_id(text),
            "poe_mode" => matches!(text, "off" | "auto" | "pasv24" | "passthrough"),
            "tagged_vlan_mgmt" => matches!(text, "block_all" | "auto" | "custom"),
            "tagged_networkconf_ids" => value.as_array().is_some_and(|ids| {
                let mut seen = std::collections::HashSet::new();
                !ids.is_empty()
                    && ids.iter().all(|id| {
                        id.as_str().is_some_and(valid_id)
                            && id != &body["native_networkconf_id"]
                            && seen.insert(id)
                    })
            }),
            "isolation" | "stp_port_mode" | "lldpmed_enabled" | "port_security_enabled" => {
                value.is_boolean()
            }
            _ => return Err(invalid(&format!("unknown field {key}"))),
        };
        if !valid {
            return Err(invalid(&format!("check {key}")));
        }
    }
    if (body["tagged_vlan_mgmt"] == "custom") != fields.contains_key("tagged_networkconf_ids") {
        return Err(invalid(
            "supply tagged_networkconf_ids and tagged_vlan_mgmt=custom together",
        ));
    }
    Ok(fields)
}

impl Controller {
    pub async fn list_port_profiles(&self) -> Result<Vec<Arc<SwitchPortProfile>>, CoreError> {
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        let rows = session.get::<Value>(session.site_url(PROFILES)).await?;
        rows.iter().map(parse).collect()
    }

    pub async fn create_port_profile(
        &self,
        body: &Value,
    ) -> Result<Option<Arc<SwitchPortProfile>>, CoreError> {
        let fields = payload(body, true)?;
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        let rows = session
            .post::<Value>(session.site_url(PROFILES), body)
            .await?;
        let Some(profile) = rows.first().and_then(|row| parse(row).ok()) else {
            return Ok(None);
        };
        self.verify_port_profile(&profile.id, fields)
            .await
            .map(Some)
    }

    /// A classic PUT merges fields. Omitted profile settings are left alone.
    pub async fn update_port_profile(
        &self,
        current: &SwitchPortProfile,
        patch: &Value,
    ) -> Result<Arc<SwitchPortProfile>, CoreError> {
        let fields = payload(patch, false)?;
        let id = &current.id;
        let effective = |key: &str| fields.get(key).or_else(|| current.fields.get(key));
        if effective("tagged_vlan_mgmt").and_then(Value::as_str) == Some("custom")
            && let Some(native) = effective("native_networkconf_id")
            && effective("tagged_networkconf_ids")
                .and_then(Value::as_array)
                .is_some_and(|tags| tags.contains(native))
        {
            return Err(invalid("the native VLAN cannot also be tagged"));
        }
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        session
            .put::<Value>(session.site_url(&profile_path(id)?), patch)
            .await?;
        self.verify_port_profile(id, fields).await
    }

    async fn verify_port_profile(
        &self,
        id: &str,
        fields: &Map<String, Value>,
    ) -> Result<Arc<SwitchPortProfile>, CoreError> {
        let profile = self.list_port_profiles().await.map_err(|_| unverified_write(INSPECT))?.into_iter().find(|p| p.id == id)
            .ok_or_else(|| CoreError::OperationFailed {
                message: "controller accepted the port profile but did not return it. Check devices port-profiles list with the same profile, controller and site before retrying.".into(),
            })?;
        for (key, wanted) in fields {
            let saved = profile.fields.get(key);
            let matches = match key.as_str() {
                "name" => wanted == &profile.name,
                "tagged_networkconf_ids" => saved.and_then(Value::as_array).is_some_and(|ids| {
                    wanted.as_array().is_some_and(|w| {
                        w.len() == ids.len() && w.iter().all(|id| ids.contains(id))
                    })
                }),
                _ => saved == Some(wanted),
            };
            if !matches {
                return Err(CoreError::OperationFailed {
                    message: format!(
                        "controller accepted the port profile but did not confirm {key}. Check devices port-profiles list with the same profile, controller and site before retrying."
                    ),
                });
            }
        }
        Ok(profile)
    }

    pub async fn delete_port_profile(&self, id: &str) -> Result<(), CoreError> {
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        session
            .delete::<Value>(session.site_url(&profile_path(id)?))
            .await?;
        if self
            .list_port_profiles()
            .await
            .map_err(|_| unverified_write(INSPECT))?
            .iter()
            .any(|p| p.id == id)
        {
            return Err(CoreError::OperationFailed {
                message: "controller still lists the port profile after deletion".into(),
            });
        }
        Ok(())
    }
}
