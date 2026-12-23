use super::util;
use crate::cli::args::GlobalOpts;
use crate::cli::{error::CliError, output};
use serde::Serialize;
use std::sync::Arc;
use tabled::Tabled;
use unifly_api::model::{FirewallAction, FirewallPolicy, FirewallZone, TrafficFilter};
use unifly_api::{Controller, EntityId};

#[derive(Serialize)]
struct Entry {
    source_zone: String,
    destination_zone: String,
    findings: Vec<&'static str>,
    policy: Arc<FirewallPolicy>,
}

#[derive(Tabled)]
struct Row {
    #[tabled(rename = "From")]
    from: String,
    #[tabled(rename = "To")]
    to: String,
    #[tabled(rename = "Index")]
    index: String,
    #[tabled(rename = "Policy")]
    name: String,
    #[tabled(rename = "Action")]
    action: String,
    #[tabled(rename = "Log")]
    log: &'static str,
    #[tabled(rename = "Review")]
    review: String,
}

fn row(entry: &Entry) -> Row {
    let p = &entry.policy;
    Row {
        from: entry.source_zone.clone(),
        to: entry.destination_zone.clone(),
        index: p.index.map_or_else(|| "?".into(), |i| i.to_string()),
        name: p.name.clone(),
        action: format!("{:?}", p.action),
        log: if p.logging_enabled { "on" } else { "off" },
        review: entry.findings.join(", "),
    }
}

fn entry(policy: Arc<FirewallPolicy>, zones: &[Arc<FirewallZone>]) -> Entry {
    let zone = |id: &Option<EntityId>| {
        zones
            .iter()
            .find(|z| Some(&z.id) == id.as_ref())
            .map(|z| z.name.clone())
    };
    let source = zone(&policy.source.zone_id);
    let destination = zone(&policy.destination.zone_id);
    let mut findings = Vec::new();
    if !policy.enabled {
        findings.push("disabled");
    }
    if policy.index.is_none() {
        findings.push("order unknown");
    }
    if source.is_none() || destination.is_none() {
        findings.push("unresolved zone");
    } else if policy.enabled
        && policy.action == FirewallAction::Allow
        && policy.source.zone_id != policy.destination.zone_id
        && policy.source.filter.is_none()
        && policy.destination.filter.is_none()
    {
        findings.push("cross-zone allow without endpoint filters");
    }
    if [&policy.source, &policy.destination]
        .iter()
        .any(|ep| matches!(ep.filter, Some(TrafficFilter::Other { .. })))
    {
        findings.push("unmodeled filter");
    }
    Entry {
        source_zone: source.unwrap_or_else(|| "?".into()),
        destination_zone: destination.unwrap_or_else(|| "?".into()),
        findings,
        policy,
    }
}

pub(super) async fn handle(
    controller: &Controller,
    source: Option<&str>,
    destination: Option<&str>,
    global: &GlobalOpts,
) -> Result<(), CliError> {
    let (policies, zones) = tokio::try_join!(
        controller.fetch_firewall_policies(),
        controller.fetch_firewall_zones()
    )?;
    let resolve = |name| util::lookup::resolve(&zones, name).map(|z| &z.id);
    let from = source.map(resolve).transpose()?;
    let to = destination.map(resolve).transpose()?;
    let entries: Vec<_> = util::order::firewall_policies(&policies, &zones)
        .into_iter()
        .filter(|p| {
            from.is_none_or(|id| p.source.zone_id.as_ref() == Some(id))
                && to.is_none_or(|id| p.destination.zone_id.as_ref() == Some(id))
        })
        .map(|p| entry(p, &zones))
        .collect();
    let out = output::render_list(&global.output, &entries, row, |e| e.policy.id.to_string());
    output::print_output(&out, global.quiet)?;
    Ok(())
}
