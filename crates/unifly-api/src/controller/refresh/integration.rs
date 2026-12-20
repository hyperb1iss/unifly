use std::sync::Arc;

use futures_util::stream::{self, StreamExt};
use tracing::{info, warn};

use crate::IntegrationClient;
use crate::core_error::CoreError;
use crate::integration_types::NetworkResponse;
use crate::model::{
    AclRule, Client, Device, DnsPolicy, EntityId, FirewallPolicy, FirewallZone, Network, Site,
    TrafficMatchingList, Voucher, WifiBroadcast,
};
use crate::store::DataStore;

use super::super::REFRESH_DETAIL_CONCURRENCY;
use super::optional::keep_on_failure;

/// Integration data for one refresh. `Option` fields come from optional
/// endpoints, where `None` means the fetch failed (see [`keep_on_failure`]).
pub(super) struct IntegrationRefresh {
    pub(super) devices: Vec<Device>,
    pub(super) clients: Vec<Client>,
    pub(super) networks: Vec<Network>,
    pub(super) wifi: Vec<WifiBroadcast>,
    pub(super) policies: Option<Vec<FirewallPolicy>>,
    pub(super) zones: Option<Vec<FirewallZone>>,
    pub(super) acls: Option<Vec<AclRule>>,
    pub(super) dns: Option<Vec<DnsPolicy>>,
    pub(super) vouchers: Option<Vec<Voucher>>,
    pub(super) sites: Vec<Site>,
    pub(super) traffic_matching_lists: Vec<TrafficMatchingList>,
}

pub(super) async fn fetch(
    integration: Arc<IntegrationClient>,
    site_id: uuid::Uuid,
    store: &DataStore,
) -> Result<IntegrationRefresh, CoreError> {
    let page_limit = 200;

    let (devices_res, clients_res, networks_res, wifi_res) = tokio::join!(
        integration.paginate_complete(page_limit, |off, lim| {
            integration.list_devices(&site_id, off, lim)
        }),
        integration.paginate_complete(page_limit, |off, lim| {
            integration.list_clients(&site_id, off, lim)
        }),
        integration.paginate_complete(page_limit, |off, lim| {
            integration.list_networks(&site_id, off, lim)
        }),
        integration.paginate_complete(page_limit, |off, lim| {
            integration.list_wifi_broadcasts(&site_id, off, lim)
        }),
    );

    let (policies_res, zones_res, acls_res, dns_res, vouchers_res) = tokio::join!(
        integration.paginate_complete(page_limit, |off, lim| {
            integration.list_firewall_policies(&site_id, off, lim)
        }),
        integration.paginate_complete(page_limit, |off, lim| {
            integration.list_firewall_zones(&site_id, off, lim)
        }),
        integration.paginate_complete(page_limit, |off, lim| {
            integration.list_acl_rules(&site_id, off, lim)
        }),
        integration.paginate_complete(page_limit, |off, lim| {
            integration.list_dns_policies(&site_id, off, lim)
        }),
        integration.paginate_complete(page_limit, |off, lim| {
            integration.list_vouchers(&site_id, off, lim)
        }),
    );

    let (sites_res, tml_res, pending_res) = tokio::join!(
        integration.paginate_complete(50, |off, lim| integration.list_sites(off, lim)),
        integration.paginate_complete(page_limit, |off, lim| {
            integration.list_traffic_matching_lists(&site_id, off, lim)
        }),
        integration.paginate_complete(page_limit, |off, lim| {
            integration.list_pending_devices(&site_id, off, lim)
        }),
    );

    let devices: Vec<Device> = devices_res?.into_iter().map(Device::from).collect();
    let clients: Vec<Client> = clients_res?.into_iter().map(Client::from).collect();
    let network_summaries = networks_res?;
    info!(
        network_count = network_summaries.len(),
        "fetching network details"
    );
    let networks =
        fetch_network_details(Arc::clone(&integration), site_id, network_summaries, store).await;
    let wifi: Vec<WifiBroadcast> = wifi_res?.into_iter().map(WifiBroadcast::from).collect();
    let sites: Vec<Site> = sites_res?.into_iter().map(Site::from).collect();
    let traffic_matching_lists: Vec<TrafficMatchingList> = tml_res?
        .into_iter()
        .map(TrafficMatchingList::from)
        .collect();

    let policies = optional_list("firewall/policies", policies_res);
    let zones = optional_list("firewall/zones", zones_res);
    let acls = optional_list("acl-rules", acls_res);
    let dns = keep_on_failure("dns/policies", dns_res).and_then(|items| {
        items
            .into_iter()
            .map(crate::convert::dns_policy_from_integration)
            .collect()
    });
    let vouchers = optional_list("hotspot/vouchers", vouchers_res);

    info!(
        device_count = devices.len(),
        "enriching devices with statistics"
    );
    let mut devices = fetch_device_statistics(integration, site_id, devices).await;
    let pending = keep_on_failure("pending-devices", pending_res);
    devices.extend(super::pending::devices(pending, &site_id, &devices, store));

    Ok(IntegrationRefresh {
        devices,
        clients,
        networks,
        wifi,
        policies,
        zones,
        acls,
        dns,
        vouchers,
        sites,
        traffic_matching_lists,
    })
}

/// Fetch each network's detail record concurrently.
///
/// The list endpoint returns summaries without `ipv4Configuration`, so the
/// detail fetch is what fills in subnet, gateway, and DHCP. A network whose
/// detail fetch fails stays in the snapshot instead of being dropped (which
/// would prune it from the store): it keeps its last known stored record,
/// since a summary would blank those fields for a cycle, and falls back to
/// the summary only when the store has never seen it.
async fn fetch_network_details(
    integration: Arc<IntegrationClient>,
    site_id: uuid::Uuid,
    summaries: Vec<NetworkResponse>,
    store: &DataStore,
) -> Vec<Network> {
    stream::iter(summaries.into_iter().map(|summary| {
        let integration = Arc::clone(&integration);
        async move {
            match integration.get_network(&site_id, &summary.id).await {
                Ok(detail) => Network::from(detail),
                Err(error) => {
                    warn!(
                        network_id = %summary.id,
                        error = %error,
                        "network detail fetch failed; keeping last known record"
                    );
                    store
                        .network_by_id(&EntityId::Uuid(summary.id))
                        .map_or_else(|| Network::from(summary), |cached| (*cached).clone())
                }
            }
        }
    }))
    .buffer_unordered(REFRESH_DETAIL_CONCURRENCY)
    .collect::<Vec<_>>()
    .await
}

/// Fetch per-device statistics concurrently, keeping each device's existing
/// fields and filling in only the stats. A device whose fetch fails is
/// returned unchanged rather than dropped.
async fn fetch_device_statistics(
    integration: Arc<IntegrationClient>,
    site_id: uuid::Uuid,
    devices: Vec<Device>,
) -> Vec<Device> {
    stream::iter(devices.into_iter().map(|mut device| {
        let integration = Arc::clone(&integration);
        async move {
            if let EntityId::Uuid(device_uuid) = &device.id {
                match integration
                    .get_device_statistics(&site_id, device_uuid)
                    .await
                {
                    Ok(stats_resp) => {
                        device.stats = crate::convert::device_stats_from_integration(&stats_resp);
                        crate::convert::enrich_radios_from_stats(
                            &mut device.radios,
                            &stats_resp.interfaces,
                        );
                    }
                    Err(error) => {
                        warn!(device = ?device.name, error = %error, "device stats fetch failed");
                    }
                }
            }
            device
        }
    }))
    .buffer_unordered(REFRESH_DETAIL_CONCURRENCY)
    .collect::<Vec<_>>()
    .await
}

/// Convert an optional paginated fetch into its snapshot field, mapping
/// each item into the domain type on success.
fn optional_list<S, D>(endpoint: &str, result: Result<Vec<S>, crate::Error>) -> Option<Vec<D>>
where
    D: From<S>,
{
    keep_on_failure(endpoint, result).map(|items| items.into_iter().map(D::from).collect())
}
