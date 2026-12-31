use secrecy::SecretString;
use serde_json::{Value, json};
use tabled::Tabled;
use unifly_api::Controller;
use unifly_api::controller::RoutingTable;

use super::{field, id, resolve, show, util};
use crate::cli::args::{DdnsCommand, DdnsFields, GlobalOpts, RouteCommand, RouteFields};
use crate::cli::error::CliError;
use crate::cli::output;

#[derive(Tabled)]
struct RouteRow {
    #[tabled(rename = "ID")]
    id: String,
    #[tabled(rename = "Name")]
    name: String,
    #[tabled(rename = "Enabled")]
    enabled: String,
    #[tabled(rename = "Destination")]
    destination: String,
    #[tabled(rename = "Target")]
    target: String,
    #[tabled(rename = "Distance")]
    distance: String,
}

fn route_row(row: &Value, p: &output::Painter) -> RouteRow {
    let target = match field(row, "static-route_type") {
        "nexthop-route" => field(row, "static-route_nexthop"),
        "interface-route" => field(row, "static-route_interface"),
        other => other,
    };
    RouteRow {
        id: p.id(field(row, "id")),
        name: p.name(field(row, "name")),
        enabled: row["enabled"]
            .as_bool()
            .map(|v| p.enabled(v))
            .unwrap_or_default(),
        destination: p.ip(field(row, "static-route_network")),
        target: target.into(),
        distance: row["static-route_distance"]
            .as_u64()
            .map(|v| v.to_string())
            .unwrap_or_default(),
    }
}

fn route_patch(fields: RouteFields, create: bool) -> Value {
    let mut patch = json!({});
    if let Some(name) = fields.name {
        patch["name"] = json!(name);
    }
    if let Some(network) = fields.destination {
        patch["static-route_network"] = json!(network);
    }
    if let Some(enabled) = fields.enabled.or(create.then_some(true)) {
        patch["enabled"] = json!(enabled);
    }
    if let Some(distance) = fields.distance.or(create.then_some(1)) {
        patch["static-route_distance"] = json!(distance);
    }
    if let Some(ip) = fields.next_hop {
        patch["static-route_nexthop"] = json!(ip);
        patch["static-route_type"] = json!("nexthop-route");
    } else if let Some(interface) = fields.interface {
        patch["static-route_interface"] = json!(interface);
        patch["static-route_type"] = json!("interface-route");
    } else if fields.blackhole {
        patch["static-route_type"] = json!("blackhole");
    }
    patch
}

fn written(saved: Option<Value>, global: &GlobalOpts) {
    if let Some(row) = saved {
        output::print_after_write(&show(&row, global), global.quiet);
    } else {
        output::warn_unrenderable_create(global.quiet);
    }
}

async fn delete(
    controller: &Controller,
    table: RoutingTable,
    id: &str,
    global: &GlobalOpts,
) -> Result<(), CliError> {
    let label = match table {
        RoutingTable::StaticRoutes => "static route",
        RoutingTable::DynamicDns => "dynamic DNS record",
    };
    if util::confirm(&format!("Delete {label} {id}?"), global.yes)? {
        controller.delete_routing_record(table, id).await?;
        if !global.quiet {
            eprintln!("Deleted {label}");
        }
    }
    Ok(())
}

pub(super) async fn routes(
    controller: &Controller,
    command: RouteCommand,
    global: &GlobalOpts,
) -> Result<(), CliError> {
    let table = RoutingTable::StaticRoutes;
    match command {
        RouteCommand::List(list) => {
            let p = output::Painter::new(global);
            let rows = util::apply_list_args(
                controller.list_routing_records(table).await?,
                &list,
                global.quiet,
            );
            let out = output::render_list(&global.output, &rows, |row| route_row(row, &p), id);
            output::print_output(&out, global.quiet)?;
        }
        RouteCommand::Get { id } => {
            let row = resolve(controller.list_routing_records(table).await?, &id)?;
            output::print_output(&show(&row, global), global.quiet)?;
        }
        RouteCommand::Create(fields) => {
            written(
                controller
                    .write_static_route(None, &route_patch(fields, true))
                    .await?,
                global,
            );
        }
        RouteCommand::Update { id, fields } => {
            written(
                controller
                    .write_static_route(Some(&id), &route_patch(fields, false))
                    .await?,
                global,
            );
        }
        RouteCommand::Delete { id } => delete(controller, table, &id, global).await?,
    }
    Ok(())
}

#[derive(Tabled)]
struct DdnsRow {
    #[tabled(rename = "ID")]
    id: String,
    #[tabled(rename = "Hostname")]
    hostname: String,
    #[tabled(rename = "Service")]
    service: String,
    #[tabled(rename = "WAN")]
    interface: String,
}

fn credential(name: Option<String>) -> Result<Option<SecretString>, CliError> {
    name.map(|key| {
        std::env::var(key)
            .ok()
            .map(SecretString::from)
            .ok_or_else(|| CliError::Validation {
                field: "dynamic DNS".into(),
                reason: "credential environment variable is missing or invalid".into(),
            })
    })
    .transpose()
}

async fn save_ddns(
    controller: &Controller,
    id: Option<&str>,
    fields: DdnsFields,
    global: &GlobalOpts,
) -> Result<(), CliError> {
    let mut patch = json!({});
    for (key, value) in [
        ("host_name", fields.hostname),
        ("service", fields.service),
        ("interface", fields.interface),
    ] {
        if let Some(value) = value {
            patch[key] = json!(value);
        }
    }
    let login = credential(fields.login_env)?;
    let password = credential(fields.password_env)?;
    let saved = controller
        .write_dynamic_dns(id, &patch, login.as_ref(), password.as_ref())
        .await?;
    written(saved, global);
    Ok(())
}

pub(super) async fn ddns(
    controller: &Controller,
    command: DdnsCommand,
    global: &GlobalOpts,
) -> Result<(), CliError> {
    let table = RoutingTable::DynamicDns;
    match command {
        DdnsCommand::List(list) => {
            let p = output::Painter::new(global);
            let rows = util::apply_list_args(
                controller.list_routing_records(table).await?,
                &list,
                global.quiet,
            );
            let out = output::render_list(
                &global.output,
                &rows,
                |row| DdnsRow {
                    id: p.id(field(row, "id")),
                    hostname: p.name(field(row, "host_name")),
                    service: field(row, "service").into(),
                    interface: field(row, "interface").into(),
                },
                id,
            );
            output::print_output(&out, global.quiet)?;
        }
        DdnsCommand::Get { id } => {
            let row = resolve(controller.list_routing_records(table).await?, &id)?;
            output::print_output(&show(&row, global), global.quiet)?;
        }
        DdnsCommand::Create(fields) => save_ddns(controller, None, fields, global).await?,
        DdnsCommand::Update { id, fields } => {
            save_ddns(controller, Some(&id), fields, global).await?;
        }
        DdnsCommand::Delete { id } => delete(controller, table, &id, global).await?,
    }
    Ok(())
}
