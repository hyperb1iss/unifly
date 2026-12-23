//! Port configuration previews share the live port listing's formatting and connections.

use std::io;

use serde::Serialize;
use tabled::Tabled;
use unifly_api::controller::PortChange;
use unifly_api::{Controller, MacAddress};

use super::render::{ConnectionSummary, PortRow, group_connections_by_port, port_row};
use crate::cli::args::{GlobalOpts, OutputFormat};
use crate::cli::output::{self, Painter};

#[derive(Serialize)]
struct Preview<'a> {
    #[serde(flatten)]
    change: &'a PortChange,
    connections: Vec<ConnectionSummary>,
}

#[derive(Tabled)]
struct PreviewRow {
    #[tabled(rename = "Port")]
    port: String,
    #[tabled(rename = "Before")]
    before: String,
    #[tabled(rename = "After")]
    after: String,
    #[tabled(rename = "Connected")]
    connected: String,
}

fn settings(row: &PortRow) -> String {
    format!(
        "{} {}\nNative {}\nTagged {}\nPoE {}  Speed {}",
        row.name, row.mode, row.native, row.tagged, row.poe, row.speed
    )
}

fn preview_row(preview: &Preview<'_>, painter: &Painter) -> PreviewRow {
    let old = port_row(&preview.change.before, painter);
    let before = settings(&old);
    let port = if preview.change.uplink {
        format!("{}\n{}", old.index, painter.warning("UPLINK"))
    } else {
        old.index
    };
    let connected = preview
        .connections
        .iter()
        .map(|connection| connection.name.as_ref().unwrap_or(&connection.mac).as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let after = preview.change.after.as_ref().map_or_else(
        || painter.warning("Reset to defaults"),
        |profile| settings(&port_row(profile, painter)),
    );
    PreviewRow {
        port,
        before,
        after,
        connected,
    }
}

pub(super) fn show_port_preview(
    controller: &Controller,
    mac: &MacAddress,
    changes: &[PortChange],
    global: &GlobalOpts,
) -> io::Result<()> {
    if changes.is_empty() && matches!(global.output, OutputFormat::Table) {
        return output::print_output("No port changes", global.quiet);
    }
    let painter = Painter::new(global);
    let mut connections = group_connections_by_port(
        &controller.clients_snapshot(),
        &controller.devices_snapshot(),
        mac,
    );
    let previews: Vec<_> = changes
        .iter()
        .map(|change| Preview {
            connections: connections.remove(&change.before.index).unwrap_or_default(),
            change,
        })
        .collect();
    let out = output::render_list(
        &global.output,
        &previews,
        |preview| preview_row(preview, &painter),
        |preview| preview.change.before.index.to_string(),
    );
    output::print_output(&out, global.quiet)
}
