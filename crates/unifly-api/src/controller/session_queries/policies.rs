//! Session v2 policy resources. The console lists collections but writes
//! individual objects. A PUT replaces the policy, including its schedule.

use serde_json::{Value, json};

use super::common::redact_sensitive_value;
use crate::controller::support::require_session;
use crate::{Controller, CoreError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SitePolicy {
    ContentFilter,
    TrafficRule,
    NetworkObject,
    MemberGroup,
}

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::ValidationFailed {
        message: message.into(),
    }
}

fn unconfirmed(what: &str) -> CoreError {
    CoreError::OperationFailed {
        message: format!(
            "controller accepted the change but did not confirm {what}. Inspect the saved policies before retrying"
        ),
    }
}

impl SitePolicy {
    fn collection(self) -> &'static str {
        match self {
            Self::ContentFilter => "content-filtering",
            Self::TrafficRule => "trafficrules",
            Self::NetworkObject => "object-oriented-network-configs",
            Self::MemberGroup => "network-members-groups",
        }
    }

    fn resource(self) -> &'static str {
        match self {
            Self::ContentFilter => "content-filtering",
            Self::TrafficRule => "trafficrules",
            Self::NetworkObject => "object-oriented-network-config",
            Self::MemberGroup => "network-members-group",
        }
    }

    fn create_path(self) -> &'static str {
        if self == Self::ContentFilter {
            "content-filtering/create"
        } else {
            self.resource()
        }
    }

    fn allowed(self) -> &'static [&'static str] {
        match self {
            Self::ContentFilter => &[
                "name",
                "enabled",
                "network_ids",
                "client_macs",
                "categories",
                "safe_search",
                "allow_list",
                "block_list",
                "schedule",
            ],
            Self::TrafficRule => &[
                "description",
                "enabled",
                "action",
                "matching_target",
                "target_devices",
                "app_ids",
                "app_category_ids",
                "bandwidth_limit",
                "ip_addresses",
                "ip_ranges",
                "regions",
                "domains",
                "network_ids",
                "schedule",
                "device_filter",
                "notifications_enabled",
            ],
            Self::NetworkObject => &[
                "name",
                "enabled",
                "target_type",
                "targets",
                "secure",
                "qos",
                "route",
            ],
            Self::MemberGroup => &["name", "type", "members"],
        }
    }

    fn validate(self, body: &Value) -> Result<(), CoreError> {
        let label = if self == Self::TrafficRule {
            "description"
        } else {
            "name"
        };
        if !nonempty(&body[label]) {
            return Err(invalid("a nonempty policy name is required"));
        }
        if self != Self::MemberGroup && !body["enabled"].is_boolean() {
            return Err(invalid("enabled must be a boolean"));
        }
        match self {
            Self::ContentFilter => {
                for key in [
                    "network_ids",
                    "client_macs",
                    "categories",
                    "safe_search",
                    "allow_list",
                    "block_list",
                ] {
                    if let Some(v) = body.get(key)
                        && !v.as_array().is_some_and(|a| a.iter().all(nonempty))
                    {
                        return Err(invalid(format!("{key} must be a list of strings")));
                    }
                }
                if !has_items(&body["client_macs"]) && !has_items(&body["network_ids"]) {
                    return Err(invalid("provide at least one client MAC or network ID"));
                }
                if !body["categories"].is_array() || !nonempty(&body["schedule"]["mode"]) {
                    return Err(invalid("provide categories and a schedule mode"));
                }
            }
            Self::MemberGroup => {
                if !matches!(body["type"].as_str(), Some("CLIENTS" | "USERS"))
                    || !body["members"]
                        .as_array()
                        .is_some_and(|a| !a.is_empty() && a.iter().all(nonempty))
                {
                    return Err(invalid(
                        "provide CLIENTS or USERS and a nonempty list of members",
                    ));
                }
            }
            Self::TrafficRule => {
                if !matches!(body["action"].as_str(), Some("BLOCK" | "ALLOW"))
                    || !nonempty(&body["matching_target"])
                    || !has_items(&body["target_devices"])
                {
                    return Err(invalid(
                        "provide an action (BLOCK or ALLOW), matching_target and target_devices",
                    ));
                }
                if body["bandwidth_limit"]["enabled"] == true && body["action"] != "ALLOW" {
                    return Err(invalid("only ALLOW rules can limit bandwidth"));
                }
                if body["matching_target"] == "APP" && !has_items(&body["app_ids"]) {
                    return Err(invalid("an APP rule needs app_ids"));
                }
            }
            Self::NetworkObject => {
                let kinds: &[&str] = match body["target_type"].as_str() {
                    Some("CLIENTS") => &["MAC"],
                    Some("NETWORKS") => &["NETWORK_ID"],
                    Some("GROUPS") => &["NETWORK_GROUP_ID"],
                    Some("IDENTITIES" | "USERS") => &["ULP_USER_ID", "ULP_USER_GROUP_ID"],
                    _ => return Err(invalid("invalid traffic rule target_type")),
                };
                if !body["targets"].as_array().is_some_and(|targets| {
                    !targets.is_empty()
                        && targets.iter().all(|t| {
                            nonempty(t)
                                || (t["type"].as_str().is_some_and(|k| kinds.contains(&k))
                                    && nonempty(&t["value"]))
                        })
                }) {
                    return Err(invalid("provide targets that match the rule's target_type"));
                }
                for key in ["secure", "qos", "route"] {
                    if body.get(key).is_some_and(|v| !v["enabled"].is_boolean()) {
                        return Err(invalid(format!("{key} needs an enabled flag")));
                    }
                }
            }
        }
        Ok(())
    }
}

fn nonempty(v: &Value) -> bool {
    v.as_str()
        .is_some_and(|s| !s.trim().is_empty() && !s.contains(char::is_control))
}

fn has_items(v: &Value) -> bool {
    v.as_array().is_some_and(|a| !a.is_empty())
}

fn merge(saved: &mut Value, changes: &Value) {
    if let (Some(dst), Some(src)) = (saved.as_object_mut(), changes.as_object()) {
        for (k, v) in src {
            merge(dst.entry(k).or_insert(Value::Null), v);
        }
    } else {
        saved.clone_from(changes);
    }
}

fn matches_fields(saved: &Value, expected: &Value) -> bool {
    match expected {
        Value::Object(fields) => fields
            .iter()
            .all(|(k, v)| saved.get(k).is_some_and(|got| matches_fields(got, v))),
        Value::Array(items) => saved.as_array().is_some_and(|got| {
            let mut left: Vec<_> = got.iter().collect();
            items.len() == left.len()
                && items.iter().all(|item| {
                    if let Some(i) = left.iter().position(|v| *v == item) {
                        left.swap_remove(i);
                        true
                    } else {
                        false
                    }
                })
        }),
        _ => saved == expected,
    }
}

fn checked_id(id: &str) -> Result<&str, CoreError> {
    if !super::common::valid_id(id) {
        return Err(invalid("expected a policy ID"));
    }
    Ok(id)
}

pub fn policy_id(row: &Value) -> Option<&str> {
    row.get("id")
        .or_else(|| row.get("_id"))?
        .as_str()
        .filter(|s| checked_id(s).is_ok())
}

fn prepare_object(saved: &Value, patch: &mut Value) -> Result<(), CoreError> {
    let internet = &saved["secure"]["internet"];
    let changes = &patch["secure"]["internet"];
    if let Some(mode) = internet["mode"].as_str()
        && changes["mode"].as_str().is_some_and(|next| mode != next)
    {
        return Err(invalid(
            "switching an existing policy between allow and block modes would invert its other selectors",
        ));
    }
    if changes["apps"]["enabled"] == true && changes.get("everything").is_none() {
        if internet["everything"] == true {
            return Err(invalid(
                "the policy blocks all internet traffic. To replace that scope, explicitly set everything to false in a file",
            ));
        }
        patch["secure"]["internet"]["everything"] = json!(false);
    }

    let Some(qos) = patch.get_mut("qos") else {
        return Ok(());
    };
    let current = &saved["qos"];
    for key in ["download_limit", "upload_limit"] {
        if qos[key]["enabled"] != true {
            continue;
        }
        let mode = qos
            .get("mode")
            .or_else(|| current.get("mode"))
            .and_then(Value::as_str)
            .unwrap_or("LIMIT");
        if !matches!(mode, "LIMIT" | "LIMIT_AND_PRIORITIZE") {
            return Err(invalid(
                "bandwidth limits require QoS mode LIMIT or LIMIT_AND_PRIORITIZE",
            ));
        }
        qos["mode"] = json!(mode);
        if current.get("all_traffic").is_none()
            && current.get("mode").is_none()
            && qos.get("all_traffic").is_none()
        {
            qos["all_traffic"] = json!(true);
        }
        if qos[key].get("burst").is_none() {
            qos[key]["burst"] = current[key]
                .get("burst")
                .cloned()
                .unwrap_or_else(|| json!("DISABLED"));
        }
    }
    Ok(())
}

impl Controller {
    async fn policy_records(&self, path: &str) -> Result<Vec<Value>, CoreError> {
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        let raw = session.get_raw(session.site_url_v2(path)).await?;
        let rows = raw
            .as_array()
            .filter(|a| {
                a.iter().all(|v| {
                    v.as_object().is_some_and(|o| {
                        !o.is_empty() && !o.contains_key("error") && !o.contains_key("errorCode")
                    })
                })
            })
            .ok_or_else(|| CoreError::Api {
                message: format!("expected a list of {path} records"),
                code: None,
                status: None,
            })?;
        Ok(rows.iter().map(redact_sensitive_value).collect())
    }

    pub async fn site_policies(&self, kind: SitePolicy) -> Result<Vec<Value>, CoreError> {
        self.policy_records(kind.collection()).await
    }

    pub async fn site_policy(&self, kind: SitePolicy, id: &str) -> Result<Value, CoreError> {
        checked_id(id)?;
        self.site_policies(kind)
            .await?
            .into_iter()
            .find(|r| policy_id(r) == Some(id))
            .ok_or_else(|| CoreError::NotFound {
                entity_type: kind.resource().into(),
                identifier: id.into(),
            })
    }

    /// Create disabled by default. Updates merge nested options into the
    /// current record and replace arrays in full.
    pub async fn save_site_policy(
        &self,
        kind: SitePolicy,
        id: Option<&str>,
        changes: &Value,
    ) -> Result<Value, CoreError> {
        let mut patch = changes.clone();
        let fields = patch
            .as_object()
            .filter(|v| !v.is_empty())
            .ok_or_else(|| invalid("supply at least one policy field"))?;
        for key in fields.keys() {
            if !kind.allowed().contains(&key.as_str()) {
                return Err(invalid(format!("unknown {} field {key}", kind.resource())));
            }
        }
        let mut body = if let Some(id) = id {
            self.site_policy(kind, id).await?
        } else {
            match kind {
                SitePolicy::ContentFilter => {
                    json!({"enabled":false,"categories":[],"schedule":{"mode":"ALWAYS"}})
                }
                SitePolicy::TrafficRule => json!({"enabled":false,"schedule":{"mode":"ALWAYS"}}),
                SitePolicy::NetworkObject => json!({"enabled":false}),
                SitePolicy::MemberGroup => json!({"type":"CLIENTS"}),
            }
        };
        if kind == SitePolicy::NetworkObject {
            prepare_object(&body, &mut patch)?;
        }
        merge(&mut body, &patch);
        kind.validate(&body)?;
        if redact_sensitive_value(&body) != body
            || body.to_string().contains(super::common::REDACTED)
        {
            return Err(invalid(
                "refusing to write a policy with secret or redacted fields",
            ));
        }
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        let base = format!("v2/api/site/{}", session.site());
        let created;
        let saved_id = if let Some(id) = id {
            session
                .raw_put(&format!("{base}/{}/{id}", kind.resource()), &body)
                .await?;
            id
        } else {
            created = session
                .raw_post(&format!("{base}/{}", kind.create_path()), &body)
                .await?;
            policy_id(&created).ok_or_else(|| unconfirmed("a new policy ID"))?
        };
        let saved = self
            .site_policy(kind, saved_id)
            .await
            .map_err(|_| unconfirmed("the saved policy"))?;
        for (key, value) in patch
            .as_object()
            .ok_or_else(|| invalid("expected policy fields"))?
        {
            if !saved.get(key).is_some_and(|v| matches_fields(v, value)) {
                return Err(unconfirmed(key));
            }
        }
        if saved.get("enabled") != body.get("enabled") {
            return Err(unconfirmed("enabled"));
        }
        Ok(saved)
    }

    pub async fn delete_site_policy(&self, kind: SitePolicy, id: &str) -> Result<(), CoreError> {
        checked_id(id)?;
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        session
            .raw_delete(&format!(
                "v2/api/site/{}/{}/{id}",
                session.site(),
                kind.resource()
            ))
            .await?;
        let rows = self
            .site_policies(kind)
            .await
            .map_err(|_| unconfirmed("deletion"))?;
        if rows
            .iter()
            .any(|row| policy_id(row).is_none_or(|v| v == id))
        {
            return Err(unconfirmed("deletion"));
        }
        Ok(())
    }
}
