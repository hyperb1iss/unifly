use std::collections::HashSet;
use std::sync::Arc;

use serde_json::{Value, json};

use super::super::common::{unverified_write, valid_id};
use crate::controller::support::require_session;
use crate::session::models::ApGroup;
use crate::{Controller, CoreError, MacAddress};

const INSPECT: &str = "wifi ap-groups list --all";

fn payload(name: &str, members: &[String]) -> Result<Value, CoreError> {
    if name.trim().is_empty() || name.contains(char::is_control) {
        return Err(CoreError::ValidationFailed {
            message: "expected an AP group name".into(),
        });
    }
    let mut seen = HashSet::new();
    let mut macs = Vec::new();
    for member in members {
        let mac = MacAddress::try_new(member).map_err(|_| CoreError::ValidationFailed {
            message: "device_macs must contain AP MAC addresses".into(),
        })?;
        if !seen.insert(mac.clone()) {
            return Err(CoreError::ValidationFailed {
                message: format!("duplicate AP {mac}"),
            });
        }
        macs.push(mac);
    }
    Ok(json!({"name": name, "device_macs": macs}))
}

fn group_path(site: &str, id: &str) -> Result<String, CoreError> {
    if !valid_id(id) {
        return Err(CoreError::ValidationFailed {
            message: "expected an AP group ID".into(),
        });
    }
    Ok(format!("v2/api/site/{site}/apgroups/{id}"))
}

impl Controller {
    /// Create a group with explicit membership. An empty group broadcasts nowhere.
    pub async fn create_ap_group(
        &self,
        name: &str,
        members: &[String],
    ) -> Result<Option<Arc<ApGroup>>, CoreError> {
        let body = payload(name, members)?;
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        let result = session
            .raw_post(&format!("v2/api/site/{}/apgroups", session.site()), &body)
            .await?;
        let Some(id) = result
            .get("_id")
            .or_else(|| result.get("id"))
            .and_then(Value::as_str)
        else {
            return Ok(None);
        };
        self.verify_ap_group(id, &body).await.map(Some)
    }

    /// Replace the group's name and member list.
    pub async fn update_ap_group(
        &self,
        id: &str,
        name: &str,
        members: &[String],
    ) -> Result<Arc<ApGroup>, CoreError> {
        let body = payload(name, members)?;
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        session
            .raw_put(&group_path(session.site(), id)?, &body)
            .await?;
        self.verify_ap_group(id, &body).await
    }

    async fn verify_ap_group(&self, id: &str, body: &Value) -> Result<Arc<ApGroup>, CoreError> {
        let groups = self
            .list_ap_groups()
            .await
            .map_err(|_| unverified_write(INSPECT))?;
        if let Some(group) = groups.into_iter().find(|g| g.id.to_string() == id) {
            let actual: HashSet<_> = group.device_macs.iter().map(MacAddress::new).collect();
            if body["name"] == group.name
                && body["device_macs"].as_array().is_some_and(|wanted| {
                    wanted.len() == actual.len()
                        && wanted.iter().all(|m| {
                            m.as_str()
                                .is_some_and(|s| actual.contains(&MacAddress::new(s)))
                        })
                })
            {
                return Ok(group);
            }
        }
        Err(CoreError::OperationFailed {
            message: "controller accepted the AP group but did not confirm its name and membership. Check wifi ap-groups list with the same profile, controller and site before retrying.".into(),
        })
    }

    pub async fn delete_ap_group(&self, id: &str) -> Result<(), CoreError> {
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        session.raw_delete(&group_path(session.site(), id)?).await?;
        if self
            .list_ap_groups()
            .await
            .map_err(|_| unverified_write(INSPECT))?
            .iter()
            .any(|group| group.id.to_string() == id)
        {
            return Err(CoreError::OperationFailed {
                message: "controller still lists the AP group after deletion".into(),
            });
        }
        Ok(())
    }
}
