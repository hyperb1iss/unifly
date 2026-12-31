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

fn payload(body: &Value, create: bool) -> Result<Value, CoreError> {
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
            "name" => !text.trim().is_empty(),
            "src" => {
                text.parse::<std::net::Ipv4Addr>().is_ok()
                    || crate::controller::payloads::parse_ipv4_cidr(text).is_ok()
            }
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
    let mut body = body.clone();
    if fields.contains_key("src") {
        body["src_limiting_enabled"] = Value::Bool(true);
        body["src_limiting_type"] = Value::from("ip");
    }
    Ok(body)
}

fn by_id<'a>(rows: &'a [Value], id: &str) -> Option<&'a Value> {
    rows.iter().find(|row| {
        row.get("_id")
            .or_else(|| row.get("id"))
            .and_then(Value::as_str)
            == Some(id)
    })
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
        let body = payload(body, true)?;
        let session = self.inner.session_client.lock().await.clone();
        let rows = require_session(session.as_ref())?
            .create_port_forward(&body)
            .await?;
        if let Some(source) = body.get("src") {
            let created = rows.first();
            if created.and_then(|row| row.get("src")) != Some(source)
                || !created.is_some_and(|row| {
                    row["src_limiting_enabled"] == true && row["src_limiting_type"] == "ip"
                })
            {
                return Err(CoreError::OperationFailed {
                    message: "controller accepted the port forward but did not confirm the source restriction. Check the rule before retrying".into(),
                });
            }
        }
        // A successful create with no usable record must not invite a retry.
        Ok(rows.first().and_then(|row| parse_rule(row).ok()))
    }

    pub async fn update_port_forward(&self, id: &str, patch: &Value) -> Result<(), CoreError> {
        let patch = payload(patch, false)?;
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        if patch.get("src").is_some() {
            let rows = session.list_port_forwards().await?;
            let current = by_id(&rows, id).ok_or_else(|| invalid("unknown rule ID"))?;
            if current["src_firewall_group_id"]
                .as_str()
                .is_some_and(|id| !id.is_empty())
                || current["src_limiting_type"]
                    .as_str()
                    .is_some_and(|kind| kind != "ip")
            {
                return Err(invalid("change source groups in the UniFi console"));
            }
        }
        // The classic PUT merges only supplied fields, preserving restrictions.
        session.update_port_forward(id, &patch).await?;
        let rows = session.list_port_forwards().await?;
        let saved = by_id(&rows, id);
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
