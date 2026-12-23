use std::sync::Arc;

use tracing::debug;

use crate::core_error::CoreError;
use crate::model::{Event, HealthSummary};
use crate::store::RefreshSnapshot;

use super::Controller;

mod carry;
mod client_state;
mod events;
mod integration;
mod merge;
mod optional;
mod pending;
mod periodic;
mod poll;
mod prefixes;
mod rules;
mod session;

use events::unseen_events;
pub(super) use periodic::refresh_task;
pub(super) use poll::stats_poll_task;

#[derive(Clone, Copy)]
pub(super) enum RefreshScope {
    All,
    Inventory,
}

impl Controller {
    /// Fetch all data from the controller and update the DataStore.
    ///
    /// Pulls devices, clients, and events from the controller APIs, converts
    /// them to domain types, and applies them to the store. Events are
    /// broadcast through the event channel after snapshot application.
    ///
    /// The demo fleet applies every change to the store as it happens and
    /// has nothing to fetch from, so its store is always current.
    pub async fn full_refresh(&self) -> Result<(), CoreError> {
        #[cfg(feature = "demo")]
        if self.demo_runtime().is_some() {
            return Ok(());
        }
        // One refresh at a time: a snapshot fetched before a write must
        // not be applied after the one fetched to show that write.
        let _one_at_a_time = self.inner.refresh_gate.lock().await;
        let result = self.refresh_with_scope(RefreshScope::All).await;
        if result.is_ok() {
            self.note_refresh_succeeded();
        }
        result
    }

    pub(super) async fn refresh_with_scope(&self, scope: RefreshScope) -> Result<(), CoreError> {
        let integration = self.inner.integration_client.lock().await.clone();
        let site_id = *self.inner.site_id.lock().await;

        if let (Some(integration), Some(site_id)) = (integration, site_id) {
            self.refresh_integration_snapshot(integration, site_id, scope)
                .await?;
        } else {
            self.refresh_session_snapshot(scope).await?;
        }

        debug!(
            devices = self.inner.store.device_count(),
            clients = self.inner.store.client_count(),
            "data refresh complete"
        );

        Ok(())
    }

    async fn refresh_integration_snapshot(
        &self,
        integration: Arc<crate::IntegrationClient>,
        site_id: uuid::Uuid,
        scope: RefreshScope,
    ) -> Result<(), CoreError> {
        let mut integration = integration::fetch(integration, site_id, self.store()).await?;
        let session_client = self.inner.session_client.lock().await.clone();
        let session = session::fetch_optional(session_client, scope).await;

        merge::merge_session_clients(
            &mut integration.clients,
            &integration.devices,
            session.clients.as_deref().unwrap_or_default(),
            session.users.as_deref().unwrap_or_default(),
        );
        merge::merge_session_devices(
            &mut integration.devices,
            session.devices.as_deref().unwrap_or_default(),
        );
        prefixes::merge(
            &mut integration.networks,
            session.devices.as_deref().unwrap_or_default(),
        );

        // A failed session fetch would otherwise store these records without
        // their session-merged fields for a cycle.
        let store = self.store();
        carry::session_client_fields(
            &mut integration.clients,
            &integration.devices,
            session.clients.is_none(),
            session.users.is_none(),
            |mac| store.client_by_mac(mac),
        );
        if session.devices.is_none() {
            carry::session_device_fields(&mut integration.devices, |mac| store.device_by_mac(mac));
            carry::delegated_prefixes(&mut integration.networks, |id| store.network_by_id(id));
        }

        self.keep_health(session.health);

        let fresh_events =
            unseen_events(self.store(), session.events.as_deref().unwrap_or_default());
        self.inner
            .store
            .apply_integration_snapshot(RefreshSnapshot {
                devices: integration.devices,
                clients: integration.clients,
                networks: integration.networks,
                wifi: integration.wifi,
                policies: integration.policies,
                zones: integration.zones,
                acls: integration.acls,
                nat: session.nat,
                dns: integration.dns,
                vouchers: integration.vouchers,
                sites: integration.sites,
                events: session.events,
                traffic_matching_lists: integration.traffic_matching_lists,
                firewall_groups: session.firewall_groups,
            });
        self.publish_events(fresh_events);

        Ok(())
    }

    async fn refresh_session_snapshot(&self, scope: RefreshScope) -> Result<(), CoreError> {
        let session_client = self
            .inner
            .session_client
            .lock()
            .await
            .clone()
            .ok_or(CoreError::ControllerDisconnected)?;
        let session = session::fetch_required(session_client, scope).await?;
        self.keep_health(session.health);
        let fresh_events =
            unseen_events(self.store(), session.events.as_deref().unwrap_or_default());

        // Without the Integration API this connection has no source for the
        // Integration-only collections, so they are authoritatively empty.
        self.inner
            .store
            .apply_integration_snapshot(RefreshSnapshot {
                devices: session.devices,
                clients: session.clients,
                networks: Vec::new(),
                wifi: Vec::new(),
                policies: Some(Vec::new()),
                zones: Some(Vec::new()),
                acls: Some(Vec::new()),
                nat: session.nat,
                dns: Some(Vec::new()),
                vouchers: Some(Vec::new()),
                sites: session.sites,
                events: session.events,
                traffic_matching_lists: Vec::new(),
                firewall_groups: session.firewall_groups,
            });
        self.publish_events(fresh_events);

        Ok(())
    }

    /// Store site health, or keep what is there when it was not read and
    /// say so.
    fn keep_health(&self, health: Option<Vec<HealthSummary>>) {
        let store = &self.inner.store;
        store.site_health_failed.send_replace(health.is_none());
        if let Some(health) = health {
            let _previous = store.site_health.send_replace(Arc::new(health));
        }
    }

    fn publish_events(&self, events: Vec<Event>) {
        for event in events {
            let _ = self.inner.event_tx.send(Arc::new(event));
        }
    }
}
