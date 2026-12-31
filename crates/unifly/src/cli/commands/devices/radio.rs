use serde_json::{Value, json};
use tabled::Tabled;
use unifly_api::Controller;

use crate::cli::{
    args::{GlobalOpts, RadioCommand},
    commands::util,
    error::CliError,
    output,
};

#[derive(Tabled)]
struct RadioRow {
    #[tabled(rename = "Band (GHz)")]
    band: String,
    #[tabled(rename = "Channel")]
    channel: String,
    #[tabled(rename = "Width (MHz)")]
    width: String,
    #[tabled(rename = "TX power")]
    power: String,
}

fn band(row: &Value) -> &str {
    match row["radio"].as_str().unwrap_or("-") {
        "ng" => "2.4",
        "na" => "5",
        "6e" => "6",
        other => other,
    }
}

fn display(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => "-".into(),
    }
}

pub(super) async fn handle(
    controller: &Controller,
    command: RadioCommand,
    global: &GlobalOpts,
) -> Result<(), CliError> {
    util::ensure_session_access(controller, "devices radio").await?;
    let (rows, write) = match command {
        RadioCommand::Get { device, band } => {
            let mac = util::resolve_device_mac(controller, &device)?;
            (
                controller.get_device_radios(&mac, band.as_deref()).await?,
                false,
            )
        }
        RadioCommand::Set {
            device,
            band,
            channel,
            width,
            power,
            from_file,
        } => {
            let mac = util::resolve_device_mac(controller, &device)?;
            let body = if let Some(path) = from_file {
                util::read_json_file(&path)?
            } else {
                let mut body = json!({"band":band});
                if let Some(channel) = channel {
                    body["channel"] = channel.into();
                }
                if let Some(width) = width {
                    body["width"] = width.into();
                }
                if let Some(power) = power {
                    body["power"] = power.into();
                }
                body
            };
            if !util::confirm(
                &format!("Tune the radio on {device}? Clients may briefly disconnect."),
                global.yes,
            )? {
                return Ok(());
            }
            (vec![controller.set_device_radio(&mac, &body).await?], true)
        }
    };
    let p = output::Painter::new(global);
    let out = output::render_list(
        &global.output,
        &rows,
        |row| RadioRow {
            band: p.name(band(row)),
            channel: p.number(&display(&row["channel"])),
            width: p.number(&display(&row["ht"])),
            power: match row["tx_power_mode"].as_str().unwrap_or("auto") {
                "custom" => format!("{} dBm", display(&row["tx_power"])),
                mode => mode.to_owned(),
            },
        },
        |row| band(row).to_owned(),
    );
    if write {
        output::print_after_write(&out, global.quiet);
    } else {
        output::print_output(&out, global.quiet)?;
    }
    Ok(())
}
