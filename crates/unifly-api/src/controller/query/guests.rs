use super::super::require_uuid;
use super::super::{Controller, integration_site_context};
use crate::core_error::CoreError;
use crate::integration_types::{GuestEndResult, GuestPassword, HotspotGuest};
use crate::model::EntityId;

impl Controller {
    pub async fn fetch_guests(&self, filter: Option<&str>) -> Result<Vec<HotspotGuest>, CoreError> {
        let (client, site) = integration_site_context(self, "fetch_guests").await?;
        Ok(client
            .paginate_complete(200, |o, l| client.list_guests(&site, o, l, filter))
            .await?)
    }

    pub async fn get_guest(&self, id: &EntityId) -> Result<HotspotGuest, CoreError> {
        let (client, site) = integration_site_context(self, "get_guest").await?;
        Ok(client.get_guest(&site, &require_uuid(id)?).await?)
    }

    pub async fn end_guest(&self, id: &EntityId) -> Result<GuestEndResult, CoreError> {
        let (client, site) = integration_site_context(self, "end_guest").await?;
        Ok(client.end_guest(&site, &require_uuid(id)?).await?)
    }

    /// Drain the controller's 500-device batches until no guests match.
    /// The controller re-evaluates the filter for every batch.
    pub async fn end_guests(&self, filter: &str) -> Result<GuestEndResult, CoreError> {
        let (client, site) = integration_site_context(self, "end_guests").await?;
        let mut total = 0_u64;
        loop {
            let batch = match client.end_guests(&site, filter).await {
                Ok(result) => result.unauthorized_guest_device_count,
                Err(error) if total == 0 => return Err(error.into()),
                Err(error) => {
                    return Err(CoreError::OperationFailed {
                        message: format!(
                            "Access ended for {total} guests before a batch failed. Check the remaining guests before retrying. {error}"
                        ),
                    });
                }
            };
            if batch == 0 {
                return Ok(GuestEndResult {
                    unauthorized_guest_device_count: total,
                });
            }
            total = total
                .checked_add(batch)
                .ok_or_else(|| CoreError::OperationFailed {
                    message: "Guest count exceeds the supported range".into(),
                })?;
        }
    }

    pub async fn issue_guest_password(&self, id: &EntityId) -> Result<GuestPassword, CoreError> {
        let (client, site) = integration_site_context(self, "issue_guest_password").await?;
        Ok(client
            .issue_guest_password(&site, &require_uuid(id)?)
            .await?)
    }

    pub async fn revoke_guest_password(&self, id: &EntityId) -> Result<(), CoreError> {
        let (client, site) = integration_site_context(self, "revoke_guest_password").await?;
        Ok(client
            .revoke_guest_password(&site, &require_uuid(id)?)
            .await?)
    }
}
