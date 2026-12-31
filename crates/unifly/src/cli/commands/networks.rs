//! Network command handlers.

use std::sync::Arc;

use tabled::Tabled;
use unifly_api::{
    Command as CoreCommand, Controller, CreateNetworkRequest, DhcpUpdate, Network,
    UpdateNetworkRequest,
};

use crate::cli::args::{
    GlobalOpts, NetworkManagement as CliNetworkManagement, NetworksArgs, NetworksCommand,
};
use crate::cli::error::CliError;
use crate::cli::output;

use super::util;

// ── Table row ───────────────────────────────────────────────────────

#[derive(Tabled)]
struct NetworkRow {
    #[tabled(rename = "ID")]
    id: String,
    #[tabled(rename = "Name")]
    name: String,
    #[tabled(rename = "VLAN")]
    vlan: String,
    #[tabled(rename = "Management")]
    management: String,
    #[tabled(rename = "Enabled")]
    enabled: String,
    #[tabled(rename = "Subnet")]
    subnet: String,
    #[tabled(rename = "IPv6")]
    ipv6: String,
}

fn network_row(n: &Arc<Network>, p: &output::Painter) -> NetworkRow {
    NetworkRow {
        id: p.id(&n.id.to_string()),
        name: p.name(&n.name),
        vlan: p.number(&n.vlan_id.map(|v| v.to_string()).unwrap_or_default()),
        management: p.muted(&n.management.map(|m| format!("{m:?}")).unwrap_or_default()),
        enabled: p.enabled(n.enabled),
        subnet: p.ip(&n.subnet.clone().unwrap_or_default()),
        ipv6: match (&n.ipv6_prefix, n.ipv6_enabled) {
            (Some(prefix), _) => p.ip(prefix),
            (None, true) => p.muted(&n.ipv6_mode.map_or_else(|| "on".into(), |m| m.to_string())),
            (None, false) => p.muted("-"),
        },
    }
}

fn detail(n: &Arc<Network>) -> String {
    let mut lines = vec![
        format!("ID:         {}", n.id),
        format!("Name:       {}", n.name),
        format!("Enabled:    {}", n.enabled),
        format!(
            "Management: {}",
            n.management.map_or_else(
                || "-".into(),
                |m: unifly_api::model::NetworkManagement| format!("{m:?}")
            )
        ),
        format!(
            "VLAN:       {}",
            n.vlan_id.map_or_else(|| "-".into(), |v: u16| v.to_string())
        ),
        format!("Subnet:     {}", n.subnet.as_deref().unwrap_or("-")),
        format!(
            "Gateway:    {}",
            n.gateway_ip
                .map_or_else(|| "-".into(), |ip: std::net::Ipv4Addr| ip.to_string())
        ),
        format!("Isolated:   {}", n.isolation_enabled),
        format!("Internet:   {}", n.internet_access_enabled),
    ];
    if let Some(ref dhcp) = n.dhcp {
        lines.push(format!("DHCP:       {}", dhcp.enabled));
        if let Some(start) = dhcp.range_start {
            lines.push(format!("DHCP Start: {start}"));
        }
        if let Some(stop) = dhcp.range_stop {
            lines.push(format!("DHCP Stop:  {stop}"));
        }
    }
    lines.extend(ipv6_detail(n));
    lines.join("\n")
}

/// The detail lines that describe a network's IPv6 setup.
fn ipv6_detail(n: &Network) -> Vec<String> {
    if !n.ipv6_enabled {
        return vec!["IPv6:       off".into()];
    }
    let mut lines = vec![
        format!(
            "IPv6:       {}",
            n.ipv6_mode
                .map_or_else(|| "on".into(), |mode| mode.to_string())
        ),
        format!("Prefix:     {}", n.ipv6_prefix.as_deref().unwrap_or("-")),
    ];
    if !n.ipv6_additional_subnets.is_empty() {
        lines.push(format!(
            "Aliases:    {}",
            n.ipv6_additional_subnets.join(", ")
        ));
    }
    lines.push(format!("SLAAC:      {}", n.slaac_enabled));
    lines.push(format!("DHCPv6:     {}", n.dhcpv6_enabled));
    if let (Some(start), Some(stop)) = (&n.dhcpv6_range_start, &n.dhcpv6_range_stop) {
        lines.push(format!("DHCPv6 Range: {start} to {stop}"));
    }
    lines.push(format!(
        "RA:         {}",
        n.ipv6_ra_priority
            .map_or_else(|| "off".into(), |priority| format!("{priority} priority"))
    ));
    if !n.ipv6_dns_servers.is_empty() {
        let servers: Vec<String> = n.ipv6_dns_servers.iter().map(ToString::to_string).collect();
        lines.push(format!("DNSv6:      {}", servers.join(", ")));
    }
    lines
}

fn map_network_management(value: &CliNetworkManagement) -> unifly_api::model::NetworkManagement {
    match value {
        CliNetworkManagement::Gateway => unifly_api::model::NetworkManagement::Gateway,
        CliNetworkManagement::Switch => unifly_api::model::NetworkManagement::Switch,
        CliNetworkManagement::Unmanaged => unifly_api::model::NetworkManagement::Unmanaged,
    }
}

// ── Handler ─────────────────────────────────────────────────────────

#[allow(clippy::too_many_lines)]
pub async fn handle(
    controller: &Controller,
    args: NetworksArgs,
    global: &GlobalOpts,
) -> Result<(), CliError> {
    util::ensure_integration_access(controller, "networks").await?;

    let p = output::Painter::new(global);

    match args.command {
        NetworksCommand::List(list) => {
            let all = controller.networks_snapshot();
            let snap = util::apply_list_args(util::order::networks(&all), &list, global.quiet);
            let out = output::render_list(
                &global.output,
                &snap,
                |n| network_row(n, &p),
                |n| n.id.to_string(),
            );
            output::print_output(&out, global.quiet)?;
            Ok(())
        }

        NetworksCommand::Get { id } => {
            let snap = controller.networks_snapshot();
            let n = util::lookup::resolve(snap.as_slice(), &id)?;
            let out = output::render_single(&global.output, n, detail, |n| n.id.to_string());
            output::print_output(&out, global.quiet)?;
            Ok(())
        }

        NetworksCommand::Create {
            from_file,
            name,
            management,
            device_id,
            vlan,
            enabled,
            ipv4_host,
            dhcp,
            dhcp_start,
            dhcp_stop,
            dhcp_lease,
            dns_servers,
            zone,
            isolated,
            internet,
        } => {
            let req = if let Some(ref path) = from_file {
                serde_json::from_value(util::read_json_file(path)?)?
            } else {
                CreateNetworkRequest {
                    name: name.unwrap_or_default(),
                    vlan_id: vlan,
                    subnet: ipv4_host,
                    management: management.as_ref().map(map_network_management),
                    device_id: device_id
                        .map(|id| {
                            id.parse().map(unifly_api::EntityId::Uuid).map_err(|_| {
                                CliError::Validation {
                                    field: "device-id".into(),
                                    reason: "expected an L3 switch Integration device UUID".into(),
                                }
                            })
                        })
                        .transpose()?,
                    purpose: None,
                    dhcp_enabled: dhcp,
                    enabled,
                    dhcp_range_start: dhcp_start,
                    dhcp_range_stop: dhcp_stop,
                    dhcp_lease_time: dhcp_lease,
                    dns_servers,
                    firewall_zone_id: zone,
                    isolation_enabled: isolated,
                    internet_access_enabled: internet,
                }
            };

            let result = controller.execute(CoreCommand::CreateNetwork(req)).await?;
            if let unifly_api::CommandResult::Network(network) = result {
                let network = Arc::new(network);
                let out =
                    output::render_single(&global.output, &network, detail, |n| n.id.to_string());
                output::print_after_write(&out, global.quiet);
            } else {
                output::warn_unrenderable_create(global.quiet);
            }
            if !global.quiet {
                eprintln!("Network created");
            }
            Ok(())
        }

        NetworksCommand::Update {
            id,
            dry_run,
            from_file,
            name,
            enabled,
            vlan,
            dhcp,
            dhcp_start,
            dhcp_stop,
            dhcp_lease,
            dns_servers,
            clear_dns,
            zone,
            isolated,
            internet,
            ipv6,
            ipv6_wan,
        } => {
            let update = if let Some(ref path) = from_file {
                let changes = util::read_json_file(path)?;
                if !changes.is_object() {
                    return Err(CliError::Validation {
                        field: "from-file".into(),
                        reason: "expected a JSON object of network changes".into(),
                    });
                }
                serde_json::from_value(changes).map_err(|err| CliError::Validation {
                    field: "from-file".into(),
                    reason: err.to_string(),
                })?
            } else {
                let server = DhcpUpdate {
                    range_start: dhcp_start,
                    range_stop: dhcp_stop,
                    dns_servers: dns_servers.or_else(|| clear_dns.then(Vec::new)),
                };
                UpdateNetworkRequest {
                    name,
                    vlan_id: vlan,
                    enabled,
                    dhcp_enabled: dhcp,
                    dhcp: (server != DhcpUpdate::default()).then_some(server),
                    dhcp_lease_time: dhcp_lease,
                    firewall_zone_id: zone,
                    isolation_enabled: isolated,
                    internet_access_enabled: internet,
                    ipv6_enabled: ipv6,
                    ipv6_wan_id: ipv6_wan
                        .map(|id| {
                            id.parse().map_err(|_| CliError::Validation {
                                field: "ipv6-wan".into(),
                                reason: "expected a WAN UUID from unifly wans list".into(),
                            })
                        })
                        .transpose()?,
                    ..Default::default()
                }
            };
            if update == UpdateNetworkRequest::default()
                || update
                    .dhcp
                    .as_ref()
                    .is_some_and(|dhcp| *dhcp == DhcpUpdate::default())
            {
                return Err(CliError::Validation {
                    field: "update".into(),
                    reason: "provide at least one change and omit empty DHCP settings".into(),
                });
            }
            if update.vlan_id.is_some_and(|id| !(1..=4009).contains(&id)) {
                return Err(CliError::Validation {
                    field: "vlan_id".into(),
                    reason: "expected a VLAN ID from 1 to 4009".into(),
                });
            }

            let snap = controller.networks_snapshot();
            let eid = util::lookup::resolve(&snap, &id)?.id.clone();
            if dry_run {
                let preview = controller.preview_network_update(&eid, update).await?;
                output::print_output(&util::render_change_preview(&preview, global), global.quiet)?;
                return Ok(());
            }
            controller
                .execute(CoreCommand::UpdateNetwork { id: eid, update })
                .await?;
            if !global.quiet {
                eprintln!("Network updated");
            }
            Ok(())
        }

        NetworksCommand::Delete { id, force } => {
            let snap = controller.networks_snapshot();
            let eid = util::lookup::resolve(&snap, &id)?.id.clone();
            if !util::confirm(&format!("Delete network {id}?"), global.yes)? {
                return Ok(());
            }
            controller
                .execute(CoreCommand::DeleteNetwork { id: eid, force })
                .await?;
            if !global.quiet {
                eprintln!("Network deleted");
            }
            Ok(())
        }

        NetworksCommand::Refs { id } => {
            let snap = controller.networks_snapshot();
            let eid = util::lookup::resolve(&snap, &id)?.id.clone();
            let refs = controller.get_network_references(&eid).await?;
            let out = output::render_single(
                &global.output,
                &refs,
                |v| serde_json::to_string_pretty(v).unwrap_or_default(),
                |_| eid.to_string(),
            );
            output::print_output(&out, global.quiet)?;
            Ok(())
        }
    }
}
