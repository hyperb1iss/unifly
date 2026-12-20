use crate::controller::support::require_session;
use crate::core_error::CoreError;
use crate::model::{
    AclRule, DnsPolicy, EntityId, FirewallGroup, FirewallPolicy, FirewallZone, NatPolicy,
    TrafficMatchingList, Voucher,
};
use std::sync::Arc;

use super::super::{Controller, integration_site_context, require_uuid};

// These reads bypass the background store. A missing or malformed collection
// must propagate to the caller, even if a previous refresh had good data.
macro_rules! collection {
    ($fetch:ident, $snapshot:ident, $item:ty, $list:ident) => {
        pub async fn $fetch(&self) -> Result<Vec<Arc<$item>>, CoreError> {
            #[cfg(feature = "demo")]
            if self.demo_runtime().is_some() {
                return Ok(self.$snapshot().as_ref().clone());
            }
            let (client, site_id) = integration_site_context(self, stringify!($fetch)).await?;
            let rows = client
                .paginate_complete(200, |o, l| client.$list(&site_id, o, l))
                .await?;
            Ok(rows.into_iter().map(<$item>::from).map(Arc::new).collect())
        }
    };
}

fn complete<T>(
    items: impl Iterator<Item = Option<T>>,
    name: &str,
) -> Result<Vec<Arc<T>>, CoreError> {
    items
        .map(|item| {
            item.map(Arc::new)
                .ok_or_else(|| CoreError::ValidationFailed {
                    message: format!("incomplete {name} response: unrecognized record"),
                })
        })
        .collect()
}

impl Controller {
    pub async fn fetch_firewall_policies(&self) -> Result<Vec<Arc<FirewallPolicy>>, CoreError> {
        #[cfg(feature = "demo")]
        if self.demo_runtime().is_some() {
            return Ok(self.firewall_policies_snapshot().as_ref().clone());
        }
        let (client, site_id) = integration_site_context(self, "fetch_firewall_policies").await?;
        let rows = client
            .paginate_complete(200, |o, l| client.list_firewall_policies(&site_id, o, l))
            .await?;
        complete(
            rows.into_iter()
                .map(|row| match row.action["type"].as_str() {
                    Some("ALLOW" | "BLOCK" | "REJECT") => Some(FirewallPolicy::from(row)),
                    _ => None,
                }),
            "firewall policy",
        )
    }

    collection!(
        fetch_firewall_zones,
        firewall_zones_snapshot,
        FirewallZone,
        list_firewall_zones
    );
    collection!(fetch_acl_rules, acl_rules_snapshot, AclRule, list_acl_rules);
    collection!(fetch_vouchers, vouchers_snapshot, Voucher, list_vouchers);
    collection!(
        fetch_traffic_matching_lists,
        traffic_matching_lists_snapshot,
        TrafficMatchingList,
        list_traffic_matching_lists
    );

    pub async fn fetch_dns_policies(&self) -> Result<Vec<Arc<DnsPolicy>>, CoreError> {
        #[cfg(feature = "demo")]
        if self.demo_runtime().is_some() {
            return Ok(self.dns_policies_snapshot().as_ref().clone());
        }
        let (client, site_id) = integration_site_context(self, "fetch_dns_policies").await?;
        let rows = client
            .paginate_complete(200, |o, l| client.list_dns_policies(&site_id, o, l))
            .await?;
        complete(
            rows.into_iter()
                .map(crate::convert::dns_policy_from_integration),
            "DNS",
        )
    }

    pub async fn fetch_nat_policies(&self) -> Result<Vec<Arc<NatPolicy>>, CoreError> {
        #[cfg(feature = "demo")]
        if self.demo_runtime().is_some() {
            return Ok(self.nat_policies_snapshot().as_ref().clone());
        }
        let session = self.inner.session_client.lock().await.clone();
        let rows = require_session(session.as_ref())?.list_nat_rules().await?;
        complete(rows.iter().map(crate::convert::nat_policy_from_v2), "NAT")
    }

    pub async fn fetch_firewall_groups(&self) -> Result<Vec<Arc<FirewallGroup>>, CoreError> {
        #[cfg(feature = "demo")]
        if self.demo_runtime().is_some() {
            return Ok(self.firewall_groups_snapshot().as_ref().clone());
        }
        let session = self.inner.session_client.lock().await.clone();
        let rows = require_session(session.as_ref())?
            .list_firewall_groups()
            .await?;
        complete(
            rows.iter().map(crate::convert::firewall_group_from_session),
            "firewall group",
        )
    }

    pub async fn get_firewall_policy_ordering(
        &self,
        source_zone_id: &EntityId,
        destination_zone_id: &EntityId,
    ) -> Result<crate::integration_types::FirewallPolicyOrdering, CoreError> {
        #[cfg(feature = "demo")]
        if let Some(demo) = self.demo_runtime() {
            return Ok(demo.with(|sim| sim.policy_ordering(source_zone_id, destination_zone_id)));
        }
        let (client, site_id) =
            integration_site_context(self, "get_firewall_policy_ordering").await?;
        let source_zone_uuid = require_uuid(source_zone_id)?;
        let destination_zone_uuid = require_uuid(destination_zone_id)?;
        Ok(client
            .get_firewall_policy_ordering(&site_id, &source_zone_uuid, &destination_zone_uuid)
            .await?)
    }

    pub async fn get_acl_rule_ordering(
        &self,
    ) -> Result<crate::integration_types::AclRuleOrdering, CoreError> {
        let (client, site_id) = integration_site_context(self, "get_acl_rule_ordering").await?;
        Ok(client.get_acl_rule_ordering(&site_id).await?)
    }
}
