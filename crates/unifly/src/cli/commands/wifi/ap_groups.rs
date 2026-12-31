use tabled::Tabled;
use unifly_api::{Controller, session_models::ApGroup};

use super::util;
use crate::cli::args::GlobalOpts;
use crate::cli::args::ap_groups::{ApGroupCommand, ApGroupFields, WifiApGroupsArgs};
use crate::cli::error::CliError;
use crate::cli::output;

#[derive(Tabled)]
struct GroupRow {
    #[tabled(rename = "ID")]
    id: String,
    #[tabled(rename = "Name")]
    name: String,
    #[tabled(rename = "APs")]
    members: String,
}

pub(super) async fn handle(
    controller: &Controller,
    args: WifiApGroupsArgs,
    global: &GlobalOpts,
) -> Result<(), CliError> {
    util::ensure_session_access(controller, "wifi ap-groups").await?;
    let p = output::Painter::new(global);
    let out = match args.command {
        ApGroupCommand::List(list) => {
            let groups = controller.list_ap_groups().await?;
            let selected = util::apply_list_args(groups, &list, global.quiet);
            output::render_list(
                &global.output,
                &selected,
                |group| GroupRow {
                    id: p.id(&group.id.to_string()),
                    name: p.name(&group.name),
                    members: p.number(&group.device_macs.len().to_string()),
                },
                |group| group.id.to_string(),
            )
        }
        ApGroupCommand::Get { id } => {
            let groups = controller.list_ap_groups().await?;
            render(util::lookup::resolve(&groups, &id)?, global)
        }
        ApGroupCommand::Create(fields) => {
            let fields = changes(fields)?;
            let name = fields.name.ok_or_else(|| CliError::Validation {
                field: "name".into(),
                reason: "supply --name or name in the request file".into(),
            })?;
            let created = controller
                .create_ap_group(&name, &fields.device_macs.unwrap_or_default())
                .await?;
            if let Some(group) = created {
                output::print_after_write(&render(&group, global), global.quiet);
            } else {
                output::warn_unrenderable_create(global.quiet);
            }
            return Ok(());
        }
        ApGroupCommand::Update { id, fields } => {
            let fields = changes(fields)?;
            let groups = controller.list_ap_groups().await?;
            let group = util::lookup::resolve(&groups, &id)?;
            if fields.device_macs.is_some()
                && !util::confirm(
                    &format!(
                        "Replace membership in {}? Clients on removed APs may disconnect.",
                        group.name
                    ),
                    global.yes,
                )?
            {
                return Ok(());
            }
            let saved = controller
                .update_ap_group(
                    &group.id.to_string(),
                    fields.name.as_deref().unwrap_or(&group.name),
                    fields.device_macs.as_deref().unwrap_or(&group.device_macs),
                )
                .await?;
            output::print_after_write(&render(&saved, global), global.quiet);
            return Ok(());
        }
        ApGroupCommand::Delete { id } => {
            if util::confirm(&format!("Delete AP group {id}?"), global.yes)? {
                let groups = controller.list_ap_groups().await?;
                let group = util::lookup::resolve(&groups, &id)?;
                controller.delete_ap_group(&group.id.to_string()).await?;
                if !global.quiet {
                    eprintln!("Deleted AP group {}", group.name);
                }
            }
            return Ok(());
        }
    };
    output::print_output(&out, global.quiet)?;
    Ok(())
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Changes {
    name: Option<String>,
    device_macs: Option<Vec<String>>,
}

fn changes(args: ApGroupFields) -> Result<Changes, CliError> {
    let fields = if let Some(file) = args.from_file {
        serde_json::from_value(util::read_json_file(&file)?).map_err(|err| {
            CliError::Validation {
                field: "from-file".into(),
                reason: err.to_string(),
            }
        })?
    } else {
        Changes {
            name: args.name,
            device_macs: args.device_macs,
        }
    };
    if fields.name.is_none() && fields.device_macs.is_none() {
        return Err(CliError::Validation {
            field: "ap-groups".into(),
            reason: "supply --name, --device-macs or --from-file".into(),
        });
    }
    Ok(fields)
}

fn render(group: &ApGroup, global: &GlobalOpts) -> String {
    let p = output::Painter::new(global);
    output::render_single(
        &global.output,
        group,
        |group| {
            let members = group
                .device_macs
                .iter()
                .map(|mac| p.mac(mac))
                .collect::<Vec<_>>();
            let aps = if members.is_empty() {
                p.muted("None")
            } else {
                members.join("\n      ")
            };
            format!(
                "ID    {}\nName  {}\nAPs   {aps}",
                p.id(&group.id.to_string()),
                p.name(&group.name)
            )
        },
        |group| group.id.to_string(),
    )
}
