use std::sync::Arc;

use serde_json::Value;

use super::common::redact_sensitive_value;
use crate::controller::support::require_session;
use crate::error::from_record;
use crate::session::nat::PortForward;
use crate::{Controller, CoreError};

fn parse_rule(raw: &Value) -> Result<PortForward, CoreError> {
    let rule: PortForward =
        from_record(&redact_sensitive_value(raw)).map_err(|reason| CoreError::Api {
            message: format!("incomplete port forward response: {reason}"),
            code: None,
            status: None,
        })?;
    if rule.id.trim().is_empty() {
        return Err(CoreError::Api {
            message: "missing port forward ID".into(),
            code: None,
            status: None,
        });
    }
    Ok(rule)
}

fn invalid(message: &str) -> CoreError {
    CoreError::ValidationFailed {
        message: format!("invalid port forward: {message}"),
    }
}

fn validate(body: &Value, create: bool) -> Result<(), CoreError> {
    let fields = body
        .as_object()
        .filter(|m| !m.is_empty())
        .ok_or_else(|| invalid("expected a nonempty object"))?;
    if create {
        for key in [
            "name",
            "enabled",
            "proto",
            "dst_port",
            "fwd",
            "fwd_port",
            "pfwd_interface",
        ] {
            if !fields.contains_key(key) {
                return Err(invalid(&format!("missing {key}")));
            }
        }
    }
    for (key, value) in fields {
        let text = value.as_str().unwrap_or_default();
        let valid = match key.as_str() {
            "name" | "src" => !text.trim().is_empty(),
            "enabled" | "log" => value.is_boolean(),
            "proto" => matches!(text, "tcp" | "udp" | "tcp_udp"),
            "dst_port" | "fwd_port" => text.parse::<std::num::NonZeroU16>().is_ok(),
            "fwd" => text.parse::<std::net::Ipv4Addr>().is_ok(),
            "pfwd_interface" => matches!(text, "wan" | "wan2"),
            _ => return Err(invalid(&format!("unknown field {key}"))),
        };
        if !valid {
            return Err(invalid(&format!("check {key}")));
        }
    }
    Ok(())
}

impl Controller {
    pub async fn list_port_forwards(&self) -> Result<Vec<Arc<PortForward>>, CoreError> {
        let session = self.inner.session_client.lock().await.clone();
        let rows = require_session(session.as_ref())?
            .list_port_forwards()
            .await?;
        // An audit must fail if even one active forward is unreadable.
        rows.iter()
            .map(|row| parse_rule(row).map(Arc::new))
            .collect()
    }

    pub async fn create_port_forward(
        &self,
        body: &Value,
    ) -> Result<Option<PortForward>, CoreError> {
        validate(body, true)?;
        let session = self.inner.session_client.lock().await.clone();
        let rows = require_session(session.as_ref())?
            .create_port_forward(body)
            .await?;
        // A successful create with no usable record must not invite a retry.
        Ok(rows.first().and_then(|row| parse_rule(row).ok()))
    }

    pub async fn update_port_forward(&self, id: &str, patch: &Value) -> Result<(), CoreError> {
        validate(patch, false)?;
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        // The classic PUT merges only supplied fields, preserving restrictions.
        session.update_port_forward(id, patch).await?;
        let rows = session.list_port_forwards().await?;
        let saved = rows.iter().find(|row| {
            row.get("_id")
                .or_else(|| row.get("id"))
                .and_then(Value::as_str)
                == Some(id)
        });
        if let Some(fields) = patch.as_object() {
            for (key, value) in fields {
                if saved.and_then(|row| row.get(key)) != Some(value) {
                    return Err(CoreError::OperationFailed {
                        message: format!(
                            "controller accepted the port forward update but did not confirm {key}"
                        ),
                    });
                }
            }
        }
        Ok(())
    }

    pub async fn delete_port_forward(&self, id: &str) -> Result<(), CoreError> {
        let session = self.inner.session_client.lock().await.clone();
        require_session(session.as_ref())?
            .delete_port_forward(id)
            .await?;
        Ok(())
    }
}
