use tabled::Tabled;
use unifly_api::Controller;
use unifly_api::session::nat::PortForward;

use super::util;
use crate::cli::args::{GlobalOpts, PortForwardCommand};
use crate::cli::error::CliError;
use crate::cli::output;

impl util::lookup::Lookup for PortForward {
    const KIND: &'static str = "port forward";
    const LIST: &'static str = "nat port-forwards list";

    fn has_id(&self, needle: &str) -> bool {
        self.id.eq_ignore_ascii_case(needle)
    }

    fn names(&self) -> Vec<&str> {
        vec![&self.name]
    }

    fn describe(&self) -> String {
        format!("{} (id {})", self.name, self.id)
    }
}

#[derive(Tabled)]
struct Row {
    #[tabled(rename = "ID")]
    id: String,
    #[tabled(rename = "Name")]
    name: String,
    #[tabled(rename = "Enabled")]
    enabled: String,
    #[tabled(rename = "WAN")]
    wan: String,
    #[tabled(rename = "Protocol")]
    proto: String,
    #[tabled(rename = "Port")]
    port: String,
    #[tabled(rename = "Forward to")]
    target: String,
}

fn row(rule: &PortForward, painter: &output::Painter) -> Row {
    Row {
        id: painter.id(&rule.id),
        name: painter.name(&rule.name),
        enabled: painter.enabled(rule.enabled),
        wan: rule.pfwd_interface.as_deref().unwrap_or("-").into(),
        proto: rule.proto.clone(),
        port: rule.dst_port.clone(),
        target: rule
            .fwd_port
            .as_ref()
            .map_or_else(|| rule.fwd.clone(), |port| format!("{}:{port}", rule.fwd)),
    }
}

fn render(rule: &PortForward, global: &GlobalOpts) -> String {
    output::render_single(&global.output, rule, output::render_json_pretty, |rule| {
        rule.id.clone()
    })
}

pub(super) async fn handle(
    controller: &Controller,
    command: PortForwardCommand,
    global: &GlobalOpts,
    painter: &output::Painter,
) -> Result<(), CliError> {
    match command {
        PortForwardCommand::List(list) => {
            let rows =
                util::apply_list_args(controller.list_port_forwards().await?, &list, global.quiet);
            let out = output::render_list(
                &global.output,
                &rows,
                |rule| row(rule, painter),
                |rule| rule.id.clone(),
            );
            output::print_output(&out, global.quiet)?;
        }
        PortForwardCommand::Get { id } => {
            let rules = controller.list_port_forwards().await?;
            let rule = util::lookup::resolve(&rules, &id)?;
            output::print_output(&render(rule, global), global.quiet)?;
        }
        PortForwardCommand::Create { from_file } => {
            let body = util::read_json_file(&from_file)?;
            if let Some(rule) = controller.create_port_forward(&body).await? {
                output::print_after_write(&render(&rule, global), global.quiet);
                if !global.quiet {
                    eprintln!("Port forward created");
                }
            } else {
                output::warn_unrenderable_create(global.quiet);
            }
        }
        PortForwardCommand::Update {
            id,
            from_file,
            enable,
            ..
        } => {
            let body = if let Some(file) = from_file {
                util::read_json_file(&file)?
            } else {
                serde_json::json!({"enabled":enable})
            };
            controller.update_port_forward(&id, &body).await?;
            if !global.quiet {
                eprintln!("Port forward updated");
            }
        }
        PortForwardCommand::Delete { id } => {
            if util::confirm(&format!("Delete port forward {id}?"), global.yes)? {
                controller.delete_port_forward(&id).await?;
                if !global.quiet {
                    eprintln!("Port forward deleted");
                }
            }
        }
    }
    Ok(())
}
