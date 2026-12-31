//! WiFi broadcast command handlers.

mod ap_groups;

use std::sync::Arc;

use serde::Serialize;
use tabled::Tabled;
use unifly_api::model::{WifiBroadcast, WifiSecurityMode};
use unifly_api::session_models::{ChannelAvailability, RogueAp};
use unifly_api::{
    Command as CoreCommand, Controller, CoreError, CreateWifiBroadcastRequest, EntityId,
    UpdateWifiBroadcastRequest,
};

use crate::cli::args::{
    GlobalOpts, OutputFormat, WifiArgs, WifiBroadcastType, WifiCommand, WifiSecurity,
};
use crate::cli::error::CliError;
use crate::cli::output;

use super::util;

fn map_security(s: &WifiSecurity) -> WifiSecurityMode {
    match s {
        WifiSecurity::Open => WifiSecurityMode::Open,
        WifiSecurity::Wpa2Personal => WifiSecurityMode::Wpa2Personal,
        WifiSecurity::Wpa3Personal => WifiSecurityMode::Wpa3Personal,
        WifiSecurity::Wpa2Wpa3Personal => WifiSecurityMode::Wpa2Wpa3Personal,
        WifiSecurity::Wpa2Enterprise => WifiSecurityMode::Wpa2Enterprise,
        WifiSecurity::Wpa3Enterprise => WifiSecurityMode::Wpa3Enterprise,
        WifiSecurity::Wpa2Wpa3Enterprise => WifiSecurityMode::Wpa2Wpa3Enterprise,
    }
}

fn map_broadcast_type(t: &WifiBroadcastType) -> String {
    match t {
        WifiBroadcastType::Standard => "STANDARD".into(),
        WifiBroadcastType::IotOptimized => "IOT_OPTIMIZED".into(),
    }
}

// ── Table row ───────────────────────────────────────────────────────

#[derive(Tabled)]
struct WifiRow {
    #[tabled(rename = "ID")]
    id: String,
    #[tabled(rename = "SSID")]
    name: String,
    #[tabled(rename = "Type")]
    btype: String,
    #[tabled(rename = "Security")]
    security: String,
    #[tabled(rename = "Enabled")]
    enabled: String,
    #[tabled(rename = "Bands")]
    bands: String,
}

#[derive(Tabled)]
struct NeighborRow {
    #[tabled(rename = "BSSID")]
    bssid: String,
    #[tabled(rename = "SSID")]
    ssid: String,
    #[tabled(rename = "Ch")]
    channel: String,
    #[tabled(rename = "Signal")]
    signal: String,
    #[tabled(rename = "Radio")]
    radio: String,
    #[tabled(rename = "Security")]
    security: String,
    #[tabled(rename = "Observer")]
    observer: String,
}

#[derive(Tabled, Serialize, Clone)]
struct ChannelRow {
    #[tabled(rename = "Band")]
    band: String,
    #[tabled(rename = "Channels")]
    channels: String,
    #[tabled(rename = "Count")]
    count: String,
    /// The table titles each country instead of repeating it per row.
    #[tabled(skip)]
    country: Option<String>,
    #[tabled(skip)]
    country_code: Option<String>,
}

fn wifi_row(w: &Arc<WifiBroadcast>, p: &output::Painter) -> WifiRow {
    WifiRow {
        id: p.id(&w.id.to_string()),
        name: p.name(&w.name),
        btype: p.muted(&format!("{:?}", w.broadcast_type)),
        security: p.muted(&format!("{:?}", w.security)),
        enabled: p.enabled(w.enabled),
        bands: p.number(
            &w.frequencies_ghz
                .iter()
                .map(|f| format!("{f}GHz"))
                .collect::<Vec<_>>()
                .join(", "),
        ),
    }
}

fn neighbor_row(ap: &RogueAp, p: &output::Painter) -> NeighborRow {
    NeighborRow {
        bssid: p.mac(&ap.bssid),
        ssid: p.name(ap.essid.as_deref().unwrap_or("<hidden>")),
        channel: p.number(
            &ap.channel
                .map_or_else(|| "-".into(), |channel| channel.to_string()),
        ),
        signal: p.number(
            &ap.signal
                .map_or_else(|| "-".into(), |signal| format!("{signal} dBm")),
        ),
        radio: p.muted(ap.radio.as_deref().unwrap_or("-")),
        security: p.muted(ap.security.as_deref().unwrap_or("-")),
        observer: p.mac(ap.ap_mac.as_deref().unwrap_or("-")),
    }
}

/// Expand a single regulatory record into per-band rows for table display.
fn channel_rows(record: &ChannelAvailability, p: &output::Painter) -> Vec<ChannelRow> {
    let mut rows = Vec::new();
    let bands: &[(&str, &Option<Vec<i32>>)] = &[
        ("2.4 GHz", &record.channels_ng),
        ("5 GHz", &record.channels_na),
        ("5 GHz DFS", &record.channels_na_dfs),
        ("6 GHz", &record.channels_6e),
    ];
    for &(label, channels) in bands {
        if let Some(chs) = channels
            && !chs.is_empty()
        {
            rows.push(ChannelRow {
                country: record.name.clone().or_else(|| record.key.clone()),
                country_code: record.code.clone(),
                band: p.name(label),
                channels: p.muted(
                    &chs.iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(", "),
                ),
                count: p.number(&chs.len().to_string()),
            });
        }
    }
    rows
}

/// A setting the controller may not have reported for this broadcast.
fn known(value: Option<bool>) -> String {
    value.map_or_else(|| "-".to_owned(), |value| value.to_string())
}

fn detail(w: &Arc<WifiBroadcast>) -> String {
    let mut lines = vec![
        format!("ID:         {}", w.id),
        format!("SSID:       {}", w.name),
        format!("Enabled:    {}", w.enabled),
        format!("Type:       {:?}", w.broadcast_type),
        format!("Security:   {:?}", w.security),
        format!("Hidden:     {}", known(w.hidden)),
        format!("Fast Roam:  {}", known(w.fast_roaming)),
        format!("Band Steer: {}", known(w.band_steering)),
        format!("MLO:        {}", known(w.mlo_enabled)),
        format!("Hotspot:    {}", w.hotspot_enabled),
        format!(
            "Network:    {}",
            w.network_id
                .as_ref()
                .map_or_else(|| "-".into(), ToString::to_string)
        ),
    ];
    if let Some(locked) = w.channel2g_locked_to6 {
        lines.push(format!("2.4 GHz channel locked to 6: {locked}"));
    }
    if let Some(locked) = w.dtim_period2g_locked_to3 {
        lines.push(format!("2.4 GHz DTIM locked to 3: {locked}"));
    }
    lines.join("\n")
}

// ── Handler ─────────────────────────────────────────────────────────

#[allow(clippy::too_many_lines)]
pub async fn handle(
    controller: &Controller,
    args: WifiArgs,
    global: &GlobalOpts,
) -> Result<(), CliError> {
    let p = output::Painter::new(global);

    match args.command {
        WifiCommand::List(list) => {
            util::ensure_integration_access(controller, "wifi").await?;

            let all = controller.wifi_broadcasts_snapshot();
            let snap =
                util::apply_list_args(util::order::wifi_broadcasts(&all), &list, global.quiet);
            let out = output::render_list(
                &global.output,
                &snap,
                |w| wifi_row(w, &p),
                |w| w.id.to_string(),
            );
            output::print_output(&out, global.quiet)?;
            Ok(())
        }

        WifiCommand::ApGroups(args) => ap_groups::handle(controller, args, global).await,

        WifiCommand::Get { id } => handle_get(controller, &id, global).await,

        WifiCommand::Neighbors { within, limit, all } => {
            let aps = controller.list_rogue_aps(within).await?;
            let max = if all { aps.len() } else { limit.unwrap_or(25) };
            let total = aps.len();
            let display: Vec<_> = aps.into_iter().take(max).collect();
            let out = output::render_list(
                &global.output,
                &display,
                |ap| neighbor_row(ap, &p),
                |ap| ap.bssid.clone(),
            );
            output::print_output(&out, global.quiet)?;
            if total > max && !global.quiet {
                eprintln!(
                    "Showing {max} of {total} results. Use --all or --limit <n> to see more."
                );
            }
            Ok(())
        }

        WifiCommand::Channels => {
            let records = controller.list_channels().await?;
            if matches!(global.output, OutputFormat::Table) {
                // A titled table per country reads best on a terminal.
                for record in &records {
                    let country = record
                        .name
                        .as_deref()
                        .or(record.key.as_deref())
                        .unwrap_or("Unknown");
                    let code = record.code.as_deref().unwrap_or("-");
                    if !global.quiet {
                        eprintln!("Country: {country} ({code})");
                    }
                    let rows = channel_rows(record, &p);
                    let out =
                        output::render_list(&global.output, &rows, ChannelRow::clone, |row| {
                            row.band.clone()
                        });
                    output::print_output(&out, global.quiet)?;
                }
            } else {
                // Machine formats need a single document, so every country's
                // rows go out together and carry their country.
                let rows: Vec<ChannelRow> = records
                    .iter()
                    .flat_map(|record| channel_rows(record, &p))
                    .collect();
                let out = output::render_list(&global.output, &rows, ChannelRow::clone, |row| {
                    row.band.clone()
                });
                output::print_output(&out, global.quiet)?;
            }
            Ok(())
        }

        WifiCommand::Create {
            from_file,
            name,
            broadcast_type,
            network,
            security,
            passphrase,
            frequencies,
            hidden,
            band_steering,
            fast_roaming,
            channel2g_locked_to6,
            dtim_period2g_locked_to3,
        } => {
            util::ensure_integration_access(controller, "wifi").await?;

            let req = if let Some(ref path) = from_file {
                serde_json::from_value(util::read_json_file(path)?)?
            } else {
                CreateWifiBroadcastRequest {
                    name: name.clone().unwrap_or_default(),
                    ssid: name.unwrap_or_default(),
                    security_mode: map_security(&security),
                    passphrase,
                    enabled: true,
                    network_id: network.map(EntityId::from),
                    hide_ssid: hidden,
                    broadcast_type: Some(map_broadcast_type(&broadcast_type)),
                    frequencies_ghz: frequencies,
                    band_steering,
                    fast_roaming: fast_roaming.then_some(true),
                    channel2g_locked_to6,
                    dtim_period2g_locked_to3,
                }
            };

            let result = controller
                .execute(CoreCommand::CreateWifiBroadcast(req))
                .await?;
            if let unifly_api::CommandResult::WifiBroadcast(wifi) = result {
                let wifi = Arc::new(wifi);
                let out =
                    output::render_single(&global.output, &wifi, detail, |w| w.id.to_string());
                output::print_after_write(&out, global.quiet);
            } else {
                output::warn_unrenderable_create(global.quiet);
            }
            if !global.quiet {
                eprintln!("WiFi broadcast created");
            }
            Ok(())
        }

        WifiCommand::Update {
            dry_run,
            network,
            security,
            frequencies,
            broadcast_type,
            id,
            from_file,
            name,
            passphrase,
            enabled,
            channel2g_locked_to6,
            dtim_period2g_locked_to3,
        } => {
            util::ensure_integration_access(controller, "wifi").await?;

            let update = if let Some(ref path) = from_file {
                serde_json::from_value(util::read_json_file(path)?)?
            } else {
                UpdateWifiBroadcastRequest {
                    name,
                    ssid: None,
                    security_mode: security.as_ref().map(map_security),
                    network_id: network.map(EntityId::from),
                    frequencies_ghz: frequencies,
                    broadcast_type: broadcast_type.as_ref().map(map_broadcast_type),
                    passphrase,
                    enabled,
                    hide_ssid: None,
                    channel2g_locked_to6,
                    dtim_period2g_locked_to3,
                }
            };

            save_or_preview(controller, global, id, update, dry_run).await
        }

        WifiCommand::Delete { id, force } => {
            util::ensure_integration_access(controller, "wifi").await?;

            let eid = EntityId::from(id.clone());
            if !util::confirm(&format!("Delete WiFi broadcast {id}?"), global.yes)? {
                return Ok(());
            }
            controller
                .execute(CoreCommand::DeleteWifiBroadcast { id: eid, force })
                .await?;
            if !global.quiet {
                eprintln!("WiFi broadcast deleted");
            }
            Ok(())
        }
    }
}

async fn save_or_preview(
    controller: &Controller,
    global: &GlobalOpts,
    id: String,
    update: UpdateWifiBroadcastRequest,
    dry_run: bool,
) -> Result<(), CliError> {
    if update == UpdateWifiBroadcastRequest::default() {
        return Err(CliError::Validation {
            field: "update".into(),
            reason: "provide at least one change through flags or --from-file".into(),
        });
    }
    let eid = EntityId::from(id);
    if dry_run {
        let preview = controller
            .preview_wifi_broadcast_update(&eid, update)
            .await?;
        output::print_output(&util::render_change_preview(&preview, global), global.quiet)?;
        return Ok(());
    }
    controller
        .execute(CoreCommand::UpdateWifiBroadcast { id: eid, update })
        .await?;
    if !global.quiet {
        eprintln!("WiFi broadcast updated");
    }
    Ok(())
}

async fn handle_get(
    controller: &Controller,
    id: &str,
    global: &GlobalOpts,
) -> Result<(), CliError> {
    util::ensure_integration_access(controller, "wifi").await?;

    // Names resolve against the snapshot; a UUID it lacks still goes to the
    // controller, which holds the full broadcast detail. Anything else is a
    // name that matched nothing.
    let snapshot = controller.wifi_broadcasts_snapshot();
    let entity_id = match util::lookup::lookup(snapshot.as_slice(), id)? {
        Some(broadcast) => broadcast.id.clone(),
        None => EntityId::from(id.trim().to_owned()),
    };
    if entity_id.as_uuid().is_none() {
        return Err(util::lookup::not_found::<WifiBroadcast>(id));
    }
    // Only a missing record is "not found"; auth, timeout, and server
    // failures keep their own message and exit code.
    let broadcast = controller
        .get_wifi_broadcast_detail(&entity_id)
        .await
        .map_err(|err| match err {
            CoreError::NotFound { .. }
            | CoreError::Api {
                status: Some(404), ..
            } => util::lookup::not_found::<WifiBroadcast>(id),
            other => CliError::from(other),
        })?;
    let broadcast = Arc::new(broadcast);
    let out = output::render_single(&global.output, &broadcast, detail, |w| w.id.to_string());
    output::print_output(&out, global.quiet)?;
    Ok(())
}
