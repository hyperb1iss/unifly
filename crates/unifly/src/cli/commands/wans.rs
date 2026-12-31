//! WAN configuration and classic routing records.

use std::sync::Arc;

use serde_json::Value;
use tabled::Tabled;
use unifly_api::Controller;
use unifly_api::controller::{WanIpv6, WanUpdate};

use super::util;
use crate::cli::args::{GlobalOpts, WanChanges, WanIpv6Mode, WansArgs, WansCommand};
use crate::cli::error::CliError;
use crate::cli::output;

mod records;

fn field<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or_default()
}

fn id(row: &Value) -> String {
    field(row, "id").to_owned()
}

struct Record(Value);

impl util::lookup::Lookup for Record {
    const KIND: &'static str = "routing record";
    const LIST: &'static str = "wans --help";

    fn has_id(&self, needle: &str) -> bool {
        ["id", "session_id"]
            .iter()
            .any(|key| field(&self.0, key).eq_ignore_ascii_case(needle))
    }
    fn names(&self) -> Vec<&str> {
        vec![field(&self.0, "name"), field(&self.0, "host_name")]
    }
    fn describe(&self) -> String {
        format!("{} (id {})", self.names().concat(), id(&self.0))
    }
}

fn resolve(rows: Vec<Value>, needle: &str) -> Result<Value, CliError> {
    let rows = rows
        .into_iter()
        .map(|r| Arc::new(Record(r)))
        .collect::<Vec<_>>();
    Ok(util::lookup::resolve(&rows, needle)?.0.clone())
}

fn show(row: &Value, global: &GlobalOpts) -> String {
    output::render_single(&global.output, row, output::render_json_pretty, id)
}

#[derive(Tabled)]
struct WanRow {
    #[tabled(rename = "ID")]
    id: String,
    #[tabled(rename = "Name")]
    name: String,
    #[tabled(rename = "Type")]
    kind: String,
    #[tabled(rename = "IP")]
    ip: String,
    #[tabled(rename = "Gateway")]
    gateway: String,
    #[tabled(rename = "DNS")]
    dns: String,
}

fn wan_row(row: &Value, p: &output::Painter) -> WanRow {
    WanRow {
        id: p.id(field(row, "id")),
        name: p.name(field(row, "name")),
        kind: field(row, "wan_type").to_owned(),
        ip: p.ip(field(row, "ip")),
        gateway: p.ip(field(row, "gateway")),
        dns: row["dns"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|ip| p.ip(ip))
            .collect::<Vec<_>>()
            .join(", "),
    }
}

fn wan_update(args: WanChanges) -> Result<WanUpdate, CliError> {
    let ipv6 = match (
        args.ipv6,
        args.ipv6_address,
        args.ipv6_prefix,
        args.ipv6_gateway,
    ) {
        (None, None, None, None) => None,
        (Some(WanIpv6Mode::Disabled), None, None, None) => Some(WanIpv6::Disabled),
        (Some(WanIpv6Mode::Dhcpv6), None, None, None) => Some(WanIpv6::Dhcpv6),
        (Some(WanIpv6Mode::Slaac), None, None, None) => Some(WanIpv6::Slaac),
        (Some(WanIpv6Mode::Static), Some(address), Some(prefix), Some(gateway)) => {
            Some(WanIpv6::Static {
                address,
                prefix,
                gateway,
            })
        }
        _ => return Err(CliError::Validation {
            field: "ipv6".into(),
            reason:
                "use --ipv6 static with --ipv6-address, --ipv6-prefix and --ipv6-gateway together"
                    .into(),
        }),
    };
    let update = WanUpdate {
        dns: args.dns.or_else(|| args.auto_dns.then(Vec::new)),
        dns_v6: args.dns_v6.or_else(|| args.auto_dns_v6.then(Vec::new)),
        ipv6,
        pd_size: args.pd_size,
    };
    if update.dns.is_none()
        && update.dns_v6.is_none()
        && update.ipv6.is_none()
        && update.pd_size.is_none()
    {
        return Err(CliError::Validation {
            field: "update".into(),
            reason: "supply a DNS or IPv6 change".into(),
        });
    }
    Ok(update)
}

pub async fn handle(
    controller: &Controller,
    args: WansArgs,
    global: &GlobalOpts,
) -> Result<(), CliError> {
    match args.command {
        WansCommand::List(list) => {
            let p = output::Painter::new(global);
            let rows = util::apply_list_args(controller.wan_details().await?, &list, global.quiet);
            let out = output::render_list(&global.output, &rows, |row| wan_row(row, &p), id);
            output::print_output(&out, global.quiet)?;
        }
        WansCommand::Get { id } => {
            let wan = resolve(controller.wan_details().await?, &id)?;
            output::print_output(&show(&wan, global), global.quiet)?;
        }
        WansCommand::Update(args) => {
            util::ensure_session_access(controller, "WAN update").await?;
            let target = args.id.clone();
            let update = wan_update(args)?;
            if util::confirm(
                &format!("Change WAN settings for {target}? Connectivity may be interrupted."),
                global.yes,
            )? {
                let wan = resolve(controller.wan_details().await?, &target)?;
                let session_id =
                    wan["session_id"]
                        .as_str()
                        .ok_or_else(|| CliError::Validation {
                            field: "WAN".into(),
                            reason: "the controller did not return a Session WAN configuration"
                                .into(),
                        })?;
                controller.update_wan(session_id, &update).await?;
                if !global.quiet {
                    eprintln!("WAN updated");
                }
            }
        }
        WansCommand::Routes(command) => {
            util::ensure_session_access(controller, "static routes").await?;
            records::routes(controller, command, global).await?;
        }
        WansCommand::Ddns(command) => {
            util::ensure_session_access(controller, "dynamic DNS").await?;
            records::ddns(controller, command, global).await?;
        }
    }
    Ok(())
}
