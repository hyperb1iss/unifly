use unifly_api::{
    ApplyPortEntry, ApplyPortsRequest, Command as CoreCommand, Controller, MacAddress,
};

use crate::cli::args::{DevicesArgs, DevicesCommand, GlobalOpts, PoeArg, PortModeArg, SpeedArg};
use crate::cli::commands::util;
use crate::cli::demo_fleet;
use crate::cli::error::CliError;
use crate::cli::output;

use super::render::{
    build_last_seen_markers, detail, device_row, device_tag_identity, device_tag_row,
    enrich_with_connections, enriched_port_row, inject_last_seen_markers, pending_device_identity,
    pending_device_row, port_row, stats_detail,
};

#[allow(clippy::too_many_lines)]
pub(super) async fn handle(
    controller: &Controller,
    args: DevicesArgs,
    global: &GlobalOpts,
) -> Result<(), CliError> {
    let painter = output::Painter::new(global);

    match args.command {
        DevicesCommand::Radio { command } => {
            super::radio::handle(controller, command, global).await
        }
        DevicesCommand::PortProfiles { command } => {
            super::profiles::handle(controller, command, global).await
        }
        DevicesCommand::Lags { command } => {
            super::switching::lags(controller, command, global).await
        }
        DevicesCommand::McLagDomains { command } => {
            super::switching::mc_lag_domains(controller, command, global).await
        }
        DevicesCommand::SwitchStacks { command } => {
            super::switching::switch_stacks(controller, command, global).await
        }
        DevicesCommand::List(list) => {
            let all = controller.devices_snapshot();
            let snapshot = util::apply_list_args(util::order::devices(&all), &list, global.quiet);
            let out = output::render_list(
                &global.output,
                &snapshot,
                |device| device_row(device, &painter),
                |device| device.id.to_string(),
            );
            output::print_output(&out, global.quiet)?;
            Ok(())
        }

        DevicesCommand::Get { device } => {
            let device = util::resolve_device(controller, &device)?;
            let out = output::render_single(&global.output, &device, detail, |device| {
                device.id.to_string()
            });
            output::print_output(&out, global.quiet)?;
            Ok(())
        }

        DevicesCommand::Adopt { mac, ignore_limit } => {
            // A pending device is not in the adopted snapshot yet, so only
            // its MAC can name it.
            let mac = util::require_mac(
                &mac,
                "adopt takes the MAC of a pending device (see `unifly devices pending`)",
            )?;
            controller
                .execute(CoreCommand::AdoptDevice {
                    mac,
                    ignore_device_limit: ignore_limit,
                })
                .await?;
            if !global.quiet {
                eprintln!("Device adoption initiated");
            }
            Ok(())
        }

        DevicesCommand::Remove { device } => remove_device(controller, &device, global).await,

        DevicesCommand::Restart { device } => restart_device(controller, &device, global).await,

        DevicesCommand::Locate { device, on } => {
            locate_device(controller, &device, on, global).await
        }

        DevicesCommand::PortCycle { device, port } => {
            let device_id = util::resolve_device_id(controller, &device)?;
            if !util::confirm(
                &format!("Power-cycle port {port} on {device}? Whatever it powers restarts."),
                global.yes,
            )? {
                return Ok(());
            }
            controller
                .execute(CoreCommand::PowerCyclePort {
                    device_id,
                    port_idx: port,
                })
                .await?;
            if !global.quiet {
                eprintln!("Port {port} power-cycled");
            }
            Ok(())
        }

        DevicesCommand::Stats { device } => {
            let device = util::resolve_device(controller, &device)?;
            let out = output::render_single(&global.output, &device, stats_detail, |device| {
                device.id.to_string()
            });
            output::print_output(&out, global.quiet)?;
            Ok(())
        }

        DevicesCommand::Pending(list) => {
            let pending = util::apply_list_args(
                controller.list_pending_devices().await?,
                &list,
                global.quiet,
            );
            let out = output::render_list(
                &global.output,
                &pending,
                |value| pending_device_row(value, &painter),
                pending_device_identity,
            );
            output::print_output(&out, global.quiet)?;
            Ok(())
        }

        DevicesCommand::Upgrade { device, url } => {
            let mac = util::resolve_device_mac(controller, &device)?;
            if !util::confirm(
                &format!("Upgrade the firmware on {device}? It restarts to finish."),
                global.yes,
            )? {
                return Ok(());
            }
            controller
                .execute(CoreCommand::UpgradeDevice {
                    mac,
                    firmware_url: url,
                })
                .await?;
            if !global.quiet {
                eprintln!("Firmware upgrade initiated");
            }
            Ok(())
        }

        DevicesCommand::Provision { device } => {
            let mac = util::resolve_device_mac(controller, &device)?;
            if !util::confirm(
                &format!("Provision {device} again? Its clients may briefly disconnect."),
                global.yes,
            )? {
                return Ok(());
            }
            controller
                .execute(CoreCommand::ProvisionDevice { mac })
                .await?;
            if !global.quiet {
                eprintln!("Device re-provision initiated");
            }
            Ok(())
        }

        DevicesCommand::Speedtest => {
            controller.execute(CoreCommand::SpeedtestDevice).await?;
            if !global.quiet {
                eprintln!("Speed test initiated");
            }
            Ok(())
        }

        DevicesCommand::Tags(list) => {
            let tags =
                util::apply_list_args(controller.list_device_tags().await?, &list, global.quiet);
            let out = output::render_list(
                &global.output,
                &tags,
                |value| device_tag_row(value, &painter),
                device_tag_identity,
            );
            output::print_output(&out, global.quiet)?;
            Ok(())
        }

        DevicesCommand::Ports {
            device,
            with_clients,
        } => handle_ports(controller, global, &painter, &device, with_clients).await,

        DevicesCommand::PortsExport {
            device,
            all,
            with_clients,
        } => handle_ports_export(controller, &device, all, with_clients).await,

        DevicesCommand::PortSet {
            device,
            port,
            mode,
            native_vlan,
            tagged_vlans,
            name,
            poe,
            speed,
            from_file,
            reset,
            dry_run,
        } => {
            dispatch_port_set(
                controller,
                global,
                device,
                port,
                mode,
                native_vlan,
                tagged_vlans,
                name,
                poe,
                speed,
                from_file,
                reset,
                dry_run,
            )
            .await
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn dispatch_port_set(
    controller: &Controller,
    global: &GlobalOpts,
    device: String,
    port: Option<u32>,
    mode: Option<PortModeArg>,
    native_vlan: Option<String>,
    tagged_vlans: Option<Vec<String>>,
    name: Option<String>,
    poe: Option<PoeArg>,
    speed: Option<SpeedArg>,
    from_file: Option<std::path::PathBuf>,
    reset: bool,
    dry_run: bool,
) -> Result<(), CliError> {
    util::ensure_session_access(controller, "devices port-set").await?;
    let mac = util::resolve_device_mac(controller, &device)?;
    let confirm = from_file.is_some()
        || reset
        || (matches!(mode, Some(PortModeArg::Trunk)) && tagged_vlans.is_none());
    let request: ApplyPortsRequest = if let Some(path) = from_file {
        serde_json::from_value(util::read_json_file(&path)?)?
    } else {
        let index = port.ok_or_else(|| CliError::Validation {
            field: "port-set".into(),
            reason: "PORT_IDX is required (or pass --from-file)".into(),
        })?;
        if !reset
            && mode.is_none()
            && native_vlan.is_none()
            && tagged_vlans.is_none()
            && name.is_none()
            && poe.is_none()
            && speed.is_none()
        {
            return Err(CliError::Validation {
                field: "port-set".into(),
                reason: "specify --mode, --native-vlan, --tagged-vlans, --name, --poe, --speed or --reset".into(),
            });
        }
        let tagged_all =
            (matches!(mode, Some(PortModeArg::Trunk)) && tagged_vlans.is_none()).then_some(true);
        ApplyPortsRequest {
            ports: vec![ApplyPortEntry {
                index,
                name,
                reset,
                tagged_all,
                mode: mode.map(port_token),
                native_network_id: native_vlan,
                tagged_network_ids: tagged_vlans.map(|tags| {
                    tags.iter()
                        .map(|tag| tag.trim())
                        .filter(|tag| !tag.is_empty())
                        .map(str::to_owned)
                        .collect()
                }),
                poe: poe.map(port_token),
                speed: speed.map(port_token),
            }],
        }
    };
    if request.ports.is_empty() {
        return Err(CliError::Validation {
            field: "ports".into(),
            reason: "ports array is empty, nothing to apply".into(),
        });
    }

    let preview = if dry_run || (confirm && !global.yes) {
        let changes = controller.preview_device_ports(&mac, &request).await?;
        let resets = changes
            .iter()
            .filter(|change| change.after.is_none())
            .count();
        let count = changes.len();
        super::preview::show_port_preview(controller, &mac, &changes, global)?;
        if dry_run
            || count == 0
            || !util::confirm(
                &format!("Apply {count} port change(s), including {resets} reset(s), on {device}?"),
                global.yes,
            )?
        {
            return Ok(());
        }
        Some(changes)
    } else {
        None
    };
    let summary = controller
        .apply_device_ports_with_preview(&mac, &request, preview.as_deref())
        .await?;
    if !global.quiet {
        if summary.applied + summary.reset == 0 {
            eprintln!("No port changes on {device}");
        } else {
            eprintln!(
                "Verified {} updated and {} reset on {device}",
                summary.applied, summary.reset
            );
        }
    }
    Ok(())
}

pub(super) fn port_token(value: impl clap::ValueEnum + Copy) -> String {
    value
        .to_possible_value()
        .expect("port options have CLI names")
        .get_name()
        .to_owned()
}

async fn handle_ports(
    controller: &Controller,
    global: &GlobalOpts,
    painter: &output::Painter,
    device: &str,
    with_clients: bool,
) -> Result<(), CliError> {
    util::ensure_session_access(controller, "devices ports").await?;
    let mac = util::resolve_device_mac(controller, device)?;
    let profiles = controller.list_device_ports(&mac).await?;
    if with_clients {
        let clients = controller.clients_snapshot();
        let devices = controller.devices_snapshot();
        let enriched = enrich_with_connections(&profiles, &clients, &devices, &mac);
        let out = output::render_list(
            &global.output,
            &enriched,
            |port| enriched_port_row(port, painter),
            |port| port.profile.index.to_string(),
        );
        output::print_output(&out, global.quiet)?;
    } else {
        let out = output::render_list(
            &global.output,
            &profiles,
            |profile| port_row(profile, painter),
            |profile| profile.index.to_string(),
        );
        output::print_output(&out, global.quiet)?;
    }
    Ok(())
}

async fn handle_ports_export(
    controller: &Controller,
    device: &str,
    all: bool,
    with_clients: bool,
) -> Result<(), CliError> {
    util::ensure_session_access(controller, "devices ports-export").await?;
    let mac = util::resolve_device_mac(controller, device)?;
    let output =
        render_ports_export(controller, &mac, all, with_clients, jiff::Timestamp::now).await?;
    output::write_stdout(&output)?;
    Ok(())
}

/// The JSONC `ports-export` prints. `now` is read after the ports are
/// fetched and stamps the `// last-seen` markers, except on the demo fleet,
/// whose markers carry its fixed observation time so the same seed exports
/// the same bytes on every run.
async fn render_ports_export(
    controller: &Controller,
    mac: &MacAddress,
    all: bool,
    with_clients: bool,
    now: impl FnOnce() -> jiff::Timestamp,
) -> Result<String, CliError> {
    let request = controller.export_device_ports(mac, all).await?;
    let mut json = serde_json::to_string_pretty(&request)?;
    if !with_clients {
        json.push('\n');
        return Ok(json);
    }
    let observed = if controller.is_demo() {
        demo_fleet::observed_at()
    } else {
        now()
    };
    let timestamp = observed.strftime("%Y-%m-%dT%H:%MZ").to_string();
    let clients = controller.clients_snapshot();
    let devices = controller.devices_snapshot();
    let markers = build_last_seen_markers(&clients, &devices, mac, &timestamp);
    Ok(inject_last_seen_markers(&json, &markers))
}

async fn restart_device(
    controller: &Controller,
    device: &str,
    global: &GlobalOpts,
) -> Result<(), CliError> {
    let id = util::resolve_device_id(controller, device)?;
    if util::confirm(
        &format!("Restart {device}? Its clients lose their connection while it boots."),
        global.yes,
    )? {
        controller
            .execute(CoreCommand::RestartDevice { id })
            .await?;
        if !global.quiet {
            eprintln!("Device restart initiated");
        }
    }
    Ok(())
}

async fn remove_device(
    controller: &Controller,
    device: &str,
    global: &GlobalOpts,
) -> Result<(), CliError> {
    let id = util::resolve_device_id(controller, device)?;
    if !util::confirm(&format!("Remove device {device}?"), global.yes)? {
        return Ok(());
    }
    controller.execute(CoreCommand::RemoveDevice { id }).await?;
    if !global.quiet {
        eprintln!("Device removed");
    }
    Ok(())
}

async fn locate_device(
    controller: &Controller,
    device: &str,
    on: bool,
    global: &GlobalOpts,
) -> Result<(), CliError> {
    let mac = util::resolve_device_mac(controller, device)?;
    controller
        .execute(CoreCommand::LocateDevice { mac, enable: on })
        .await?;
    if !global.quiet {
        let state = if on { "enabled" } else { "disabled" };
        eprintln!("Locate LED {state}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use jiff::{SignedDuration, Timestamp};
    use unifly_api::{Controller, DemoFleetOptions};

    use super::render_ports_export;

    /// One `ports-export sw-core --with-clients` run on a fresh demo
    /// controller, with the wall clock reading `now`.
    async fn annotated_export(now: Timestamp) -> String {
        let controller = Controller::demo(DemoFleetOptions::with_seed(7));
        controller.connect().await.expect("connect");
        let core = controller
            .devices_snapshot()
            .iter()
            .find(|device| device.name.as_deref() == Some("sw-core"))
            .map(|device| device.mac.clone())
            .expect("sw-core");
        let output = render_ports_export(&controller, &core, false, true, move || now)
            .await
            .expect("export");
        controller.disconnect().await;
        output
    }

    #[tokio::test]
    async fn demo_markers_ignore_the_clock() {
        let now = Timestamp::now();
        let first = annotated_export(now).await;
        let later = annotated_export(now + SignedDuration::from_mins(61)).await;
        assert_eq!(first, later, "same seed, same bytes, markers included");
        assert!(
            first.contains("// last-seen 2026-03-18T15:30Z: "),
            "{first}"
        );
    }
}
