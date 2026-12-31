use serde_json::{Value, json};
use tabled::Tabled;
use unifly_api::{Controller, controller::SwitchPortProfile};

use crate::cli::{
    args::{GlobalOpts, PortProfileCommand, PortProfileFields, ProfileMode},
    commands::util,
    error::CliError,
    output,
};

impl util::lookup::Lookup for SwitchPortProfile {
    const KIND: &'static str = "port profile";
    const LIST: &'static str = "devices port-profiles list";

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
struct ProfileRow {
    #[tabled(rename = "ID")]
    id: String,
    #[tabled(rename = "Name")]
    name: String,
    #[tabled(rename = "Tagged VLANs")]
    tags: String,
    #[tabled(rename = "PoE")]
    poe: String,
}

fn render(profile: &SwitchPortProfile, global: &GlobalOpts) -> String {
    output::render_single(&global.output, profile, output::render_json_pretty, |p| {
        p.id.clone()
    })
}

pub(super) async fn handle(
    controller: &Controller,
    command: PortProfileCommand,
    global: &GlobalOpts,
) -> Result<(), CliError> {
    util::ensure_session_access(controller, "devices port-profiles").await?;
    let p = output::Painter::new(global);
    match command {
        PortProfileCommand::List(list) => {
            let rows =
                util::apply_list_args(controller.list_port_profiles().await?, &list, global.quiet);
            let out = output::render_list(
                &global.output,
                &rows,
                |row| ProfileRow {
                    id: p.id(&row.id),
                    name: p.name(&row.name),
                    tags: match row
                        .fields
                        .get("tagged_vlan_mgmt")
                        .or_else(|| row.fields.get("forward"))
                        .and_then(Value::as_str)
                    {
                        Some("block_all" | "native") => "None",
                        Some("auto" | "all") => "All",
                        Some(other) => other,
                        None => "-",
                    }
                    .into(),
                    poe: row
                        .fields
                        .get("poe_mode")
                        .and_then(Value::as_str)
                        .unwrap_or("-")
                        .into(),
                },
                |row| row.id.clone(),
            );
            output::print_output(&out, global.quiet)?;
        }
        PortProfileCommand::Get { id } => {
            let rows = controller.list_port_profiles().await?;
            let profile = util::lookup::resolve(&rows, &id)?;
            output::print_output(&render(profile, global), global.quiet)?;
        }
        PortProfileCommand::Create(fields) => {
            let body = payload(controller, fields).await?;
            if let Some(saved) = controller.create_port_profile(&body).await? {
                output::print_after_write(&render(&saved, global), global.quiet);
            } else {
                output::warn_unrenderable_create(global.quiet);
            }
        }
        PortProfileCommand::Update { id, fields } => {
            let body = payload(controller, fields).await?;
            let rows = controller.list_port_profiles().await?;
            let profile = util::lookup::resolve(&rows, &id)?;
            if util::confirm(
                &format!(
                    "Update {}? All ports using this profile may lose connectivity.",
                    profile.name
                ),
                global.yes,
            )? {
                let saved = controller.update_port_profile(profile, &body).await?;
                output::print_after_write(&render(&saved, global), global.quiet);
            }
        }
        PortProfileCommand::Delete { id } => {
            if util::confirm(&format!("Delete port profile {id}?"), global.yes)? {
                let rows = controller.list_port_profiles().await?;
                let profile = util::lookup::resolve(&rows, &id)?;
                controller.delete_port_profile(&profile.id).await?;
                if !global.quiet {
                    eprintln!("Deleted port profile {}", profile.name);
                }
            }
        }
    }
    Ok(())
}

async fn payload(controller: &Controller, fields: PortProfileFields) -> Result<Value, CliError> {
    if let Some(path) = fields.from_file {
        return util::read_json_file(&path);
    }
    let mut body = json!({});
    if let Some(name) = fields.name {
        body["name"] = name.into();
    }
    if let Some(poe) = fields.poe {
        body["poe_mode"] = super::handler::port_token(poe).into();
    }
    if let Some(network) = fields.native_vlan {
        body["native_networkconf_id"] = controller
            .resolve_network_session_id(network.trim())
            .await?
            .0
            .into();
    }
    if let Some(tags) = fields.tagged_vlans {
        if matches!(fields.mode, Some(ProfileMode::Access)) {
            return Err(CliError::Validation {
                field: "tagged-vlans".into(),
                reason: "access profiles block tagged VLANs".into(),
            });
        }
        let mut ids = Vec::new();
        for tag in tags {
            ids.push(controller.resolve_network_session_id(tag.trim()).await?.0);
        }
        body["tagged_networkconf_ids"] = json!(ids);
        body["tagged_vlan_mgmt"] = "custom".into();
    } else if let Some(mode) = fields.mode {
        body["tagged_vlan_mgmt"] = match mode {
            ProfileMode::Access => "block_all",
            ProfileMode::Trunk => "auto",
        }
        .into();
    }
    Ok(body)
}
