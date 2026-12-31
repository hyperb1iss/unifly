use tabled::Tabled;
use unifly_api::Controller;

use super::util;
use crate::cli::args::GlobalOpts;
use crate::cli::args::ap_groups::{ApGroupCommand, WifiApGroupsArgs};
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
    let groups = controller.list_ap_groups().await?;
    let p = output::Painter::new(global);
    let out = match args.command {
        ApGroupCommand::List(list) => {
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
            let group = util::lookup::resolve(&groups, &id)?;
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
    };
    output::print_output(&out, global.quiet)?;
    Ok(())
}
