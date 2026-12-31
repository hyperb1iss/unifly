mod groups;
mod radio;

use std::sync::Arc;

use crate::controller::Controller;
use crate::controller::support::require_session;
use crate::core_error::CoreError;
use crate::session::models::{ApGroup, ChannelAvailability, RogueAp};

impl Controller {
    /// The site's AP groups with their complete membership.
    pub async fn list_ap_groups(&self) -> Result<Vec<Arc<ApGroup>>, CoreError> {
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        let raw = session.get_raw(session.site_url_v2("apgroups")).await?;
        let invalid = || CoreError::Api {
            message: "expected AP groups with an ID, name and list of device MAC addresses".into(),
            code: None,
            status: None,
        };
        let groups: Vec<Arc<ApGroup>> = serde_json::from_value(raw).map_err(|_| invalid())?;
        if groups.iter().any(|group| {
            group
                .id
                .as_legacy()
                .is_some_and(|id| id.trim().is_empty() || id.contains(char::is_control))
                || group.name.trim().is_empty()
                || group.name.contains(char::is_control)
                || group
                    .device_macs
                    .iter()
                    .any(|mac| crate::MacAddress::try_new(mac).is_err())
        }) {
            return Err(invalid());
        }
        Ok(groups)
    }

    pub async fn list_rogue_aps(
        &self,
        within_secs: Option<i64>,
    ) -> Result<Vec<RogueAp>, CoreError> {
        #[cfg(feature = "demo")]
        if let Some(demo) = self.demo_runtime() {
            return Ok(demo.with(|sim| sim.rogue_aps(within_secs)));
        }
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        Ok(session.list_rogue_aps(within_secs).await?)
    }

    pub async fn list_channels(&self) -> Result<Vec<ChannelAvailability>, CoreError> {
        #[cfg(feature = "demo")]
        if self.is_demo() {
            return Ok(crate::demo::sim::Simulation::channels());
        }
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        Ok(session.list_channels().await?)
    }

    pub async fn get_client_roams(
        &self,
        mac: &str,
        limit: Option<u32>,
    ) -> Result<Vec<serde_json::Value>, CoreError> {
        #[cfg(feature = "demo")]
        if let Some(demo) = self.demo_runtime() {
            return demo.with(|sim| sim.client_roams(mac, limit));
        }
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        Ok(session.get_client_roams(mac, limit).await?)
    }

    pub async fn get_client_wifi_experience(
        &self,
        client_ip: &str,
    ) -> Result<serde_json::Value, CoreError> {
        #[cfg(feature = "demo")]
        if let Some(demo) = self.demo_runtime() {
            return demo.with(|sim| sim.client_wifi_experience(client_ip));
        }
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        Ok(session.get_client_wifi_experience(client_ip).await?)
    }
}
