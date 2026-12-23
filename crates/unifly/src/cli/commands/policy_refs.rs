//! Scan both endpoints, including disabled policies and negated matches.
//! UniFi's references endpoint only covers networks.

use serde::Serialize;
use tabled::Tabled;
use unifly_api::model::{IpSpec, PolicyEndpoint, PortSpec, TrafficFilter};
use unifly_api::{Controller, EntityId};

use crate::cli::args::{GlobalOpts, OutputFormat};
use crate::cli::{error::CliError, output};

pub(super) enum Target<'a> {
    Zone(&'a EntityId),
    TrafficList(&'a EntityId),
}

#[derive(Serialize)]
struct Reference<'a> {
    id: &'a EntityId,
    name: &'a str,
    enabled: bool,
    uses: Vec<String>,
}

#[derive(Tabled)]
struct Row {
    #[tabled(rename = "Policy ID")]
    id: String,
    #[tabled(rename = "Policy")]
    name: String,
    #[tabled(rename = "Enabled")]
    enabled: &'static str,
    #[tabled(rename = "Referenced by")]
    uses: String,
}

impl Target<'_> {
    fn inspect(
        &self,
        endpoint: &PolicyEndpoint,
        side: &str,
        uses: &mut Vec<String>,
    ) -> Result<(), &'static str> {
        match self {
            Self::Zone(id) => {
                if endpoint.zone_id.as_ref().ok_or("missing zone")? == *id {
                    uses.push(format!("{side}.zone"));
                }
            }
            Self::TrafficList(id) => {
                if let Some(filter) = &endpoint.filter {
                    inspect_filter(filter, id, side, uses)?;
                }
            }
        }
        Ok(())
    }
}

fn inspect_filter(
    filter: &TrafficFilter,
    id: &EntityId,
    side: &str,
    uses: &mut Vec<String>,
) -> Result<(), &'static str> {
    let ports = match filter {
        TrafficFilter::IpAddress {
            addresses, ports, ..
        } => {
            if addresses.is_empty() {
                return Err("empty or unrecognized IP filter");
            }
            if addresses
                .iter()
                .any(|a| matches!(a, IpSpec::MatchingList { list_id } if list_id == id))
            {
                uses.push(format!("{side}.ip"));
            }
            ports.as_ref()
        }
        TrafficFilter::Port { ports } => Some(ports),
        TrafficFilter::Other { raw_type, .. } if raw_type == "UNKNOWN" => {
            return Err("unrecognized traffic filter");
        }
        TrafficFilter::Network { ports, .. }
        | TrafficFilter::MacAddress { ports, .. }
        | TrafficFilter::Region { ports, .. }
        | TrafficFilter::Application { ports, .. }
        | TrafficFilter::ApplicationCategory { ports, .. }
        | TrafficFilter::Domain { ports, .. }
        | TrafficFilter::Other { ports, .. } => ports.as_ref(),
    };
    match ports {
        Some(PortSpec::MatchingList { list_id, .. }) if list_id == id => {
            uses.push(format!("{side}.port"));
        }
        Some(PortSpec::Values { items, .. }) if items.is_empty() => {
            return Err("empty or unrecognized port filter");
        }
        _ => {}
    }
    Ok(())
}

pub(super) async fn show(
    controller: &Controller,
    target: Target<'_>,
    global: &GlobalOpts,
) -> Result<(), CliError> {
    let policies = controller.fetch_firewall_policies().await?;
    let mut refs = Vec::new();
    for p in &policies {
        let mut uses = Vec::new();
        for (side, endpoint) in [("source", &p.source), ("destination", &p.destination)] {
            target
                .inspect(endpoint, side, &mut uses)
                .map_err(|problem| CliError::Validation {
                    field: "firewall policies".into(),
                    reason: format!(
                        "incomplete reference scan for policy {:?} ({side}, {problem})",
                        p.name
                    ),
                })?;
        }
        if !uses.is_empty() {
            refs.push(Reference {
                id: &p.id,
                name: &p.name,
                enabled: p.enabled,
                uses,
            });
        }
    }
    let out = if refs.is_empty() && matches!(global.output, OutputFormat::Table) {
        "No references found in firewall policies.".into()
    } else {
        let painter = output::Painter::new(global);
        output::render_list(
            &global.output,
            &refs,
            |r| Row {
                id: painter.id(&r.id.to_string()),
                name: painter.name(r.name),
                enabled: if r.enabled { "yes" } else { "no" },
                uses: r.uses.join(", "),
            },
            |r| r.id.to_string(),
        )
    };
    output::print_output(&out, global.quiet)?;
    Ok(())
}
