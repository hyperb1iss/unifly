//! The console exposes separate collections for classic traffic rules,
//! network objects, and content filters. Never retry a write on a different API.

use serde_json::{Value, json};
use tabled::Tabled;
use unifly_api::Controller;
use unifly_api::controller::{SitePolicy, policy_id};

use super::util;
use crate::cli::args::{
    ContentFields, GlobalOpts, MemberFields, ObjectFields, OutputFormat, PolicyCommand,
    TrafficAction, TrafficFields, TrafficRulesArgs, TrafficRulesCommand,
};
use crate::cli::error::CliError;
use crate::cli::output;

#[derive(Tabled)]
struct RuleRow {
    #[tabled(rename = "ID")]
    id: String,
    #[tabled(rename = "Name")]
    name: String,
    #[tabled(rename = "Enabled")]
    enabled: String,
    #[tabled(rename = "Scope")]
    scope: String,
}

fn label(rule: &Value) -> &str {
    rule["name"]
        .as_str()
        .or_else(|| rule["description"].as_str())
        .unwrap_or("-")
}

fn row(rule: &Value, p: &output::Painter) -> RuleRow {
    let scope = if let Some(categories) = rule["categories"].as_array() {
        categories
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    } else if let Some(members) = rule["members"].as_array() {
        format!("{} members", members.len())
    } else if let Some(action) = rule["action"].as_str() {
        format!(
            "{action} {}",
            rule["matching_target"].as_str().unwrap_or("-")
        )
    } else {
        ["secure", "qos", "route"]
            .into_iter()
            .filter(|k| rule[k]["enabled"] == true)
            .collect::<Vec<_>>()
            .join(", ")
    };
    RuleRow {
        id: p.id(policy_id(rule).unwrap_or("-")),
        name: p.name(label(rule)),
        enabled: rule["enabled"]
            .as_bool()
            .map_or_else(|| p.muted("-"), |v| p.enabled(v)),
        scope,
    }
}

fn record_id(rule: &Value) -> String {
    policy_id(rule).unwrap_or_default().to_owned()
}

fn detail(rule: &Value, global: &GlobalOpts) -> String {
    output::render_single(&global.output, rule, output::render_json_pretty, record_id)
}

pub(super) trait Fields {
    const KIND: SitePolicy;
    fn payload(self, create: bool) -> Result<Value, CliError>;
}

fn named(name: Option<String>, enabled: Option<bool>) -> Value {
    let mut patch = json!({});
    if let Some(name) = name {
        patch["name"] = json!(name);
    }
    if let Some(enabled) = enabled {
        patch["enabled"] = json!(enabled);
    }
    patch
}

fn macs(values: &[String]) -> Result<Vec<String>, CliError> {
    values
        .iter()
        .map(|raw| util::require_mac(raw, "use a client MAC address").map(|v| v.to_string()))
        .collect()
}

impl Fields for ContentFields {
    const KIND: SitePolicy = SitePolicy::ContentFilter;
    fn payload(self, _: bool) -> Result<Value, CliError> {
        if let Some(path) = self.from_file {
            return util::read_json_file(&path);
        }
        let mut body = named(self.name, self.enabled);
        if !self.category.is_empty() {
            body["categories"] = json!(self.category);
        }
        if !self.network.is_empty() {
            body["network_ids"] = json!(self.network);
        }
        if !self.client.is_empty() {
            body["client_macs"] = json!(macs(&self.client)?);
        }
        Ok(body)
    }
}

impl Fields for MemberFields {
    const KIND: SitePolicy = SitePolicy::MemberGroup;
    fn payload(self, _: bool) -> Result<Value, CliError> {
        if let Some(path) = self.from_file {
            return util::read_json_file(&path);
        }
        let mut body = named(self.name, None);
        if !self.client.is_empty() {
            body["type"] = json!("CLIENTS");
            body["members"] = json!(macs(&self.client)?);
        }
        Ok(body)
    }
}

impl Fields for TrafficFields {
    const KIND: SitePolicy = SitePolicy::TrafficRule;
    fn payload(self, create: bool) -> Result<Value, CliError> {
        if let Some(path) = self.from_file {
            return util::read_json_file(&path);
        }
        let mut body = named(None, self.enabled);
        if let Some(name) = self.name {
            body["description"] = json!(name);
        }
        if let Some(action) = self.action {
            body["action"] = json!(match action {
                TrafficAction::Block => "BLOCK",
                TrafficAction::Allow => "ALLOW",
            });
        }
        if !self.app.is_empty() {
            body["matching_target"] = json!("APP");
            body["app_ids"] = json!(self.app);
        } else if self.internet {
            body["matching_target"] = json!("INTERNET");
        } else if create {
            return Err(CliError::Validation {
                field: "target".into(),
                reason: "select --app IDs or explicitly match --internet".into(),
            });
        }
        if !self.client.is_empty() {
            body["target_devices"] = Value::Array(
                macs(&self.client)?
                    .iter()
                    .map(|mac| json!({"type":"CLIENT","client_mac":mac}))
                    .collect(),
            );
        }
        if !self.network.is_empty() {
            body["target_devices"] = Value::Array(
                self.network
                    .iter()
                    .map(|id| json!({"type":"NETWORK","network_id":id}))
                    .collect(),
            );
        }
        if let (Some(down), Some(up)) = (self.download_kbps, self.upload_kbps) {
            body["bandwidth_limit"] =
                json!({"enabled":true,"download_limit_kbps":down,"upload_limit_kbps":up});
        }
        Ok(body)
    }
}

impl Fields for ObjectFields {
    const KIND: SitePolicy = SitePolicy::NetworkObject;
    fn payload(self, _: bool) -> Result<Value, CliError> {
        if let Some(path) = self.from_file {
            return util::read_json_file(&path);
        }
        let mut body = named(self.name, self.enabled);
        let (target, kind, values) = if let Some(group) = self.group {
            ("GROUPS", "NETWORK_GROUP_ID", vec![group])
        } else if !self.network.is_empty() {
            ("NETWORKS", "NETWORK_ID", self.network)
        } else {
            ("CLIENTS", "MAC", macs(&self.client)?)
        };
        if !values.is_empty() {
            body["target_type"] = json!(target);
            body["targets"] = Value::Array(
                values
                    .iter()
                    .map(|v| json!({"type":kind,"value":v}))
                    .collect(),
            );
        }
        if !self.block_app.is_empty() {
            body["secure"] = json!({"enabled":true,"internet":{"mode":"BLOCKLIST","apps":{"enabled":true,"values":self.block_app}}});
        }
        for (field, rate) in [
            ("download_limit", self.download_kbps),
            ("upload_limit", self.upload_kbps),
        ] {
            if let Some(limit) = rate {
                let qos = &mut body["qos"];
                qos["enabled"] = json!(true);
                qos[field] = json!({"enabled":true,"limit":limit});
            }
        }
        Ok(body)
    }
}

pub(super) async fn manage<T: clap::Args + Fields>(
    controller: &Controller,
    cmd: PolicyCommand<T>,
    global: &GlobalOpts,
) -> Result<(), CliError> {
    let kind = T::KIND;
    match cmd {
        PolicyCommand::List(list) => {
            let records = controller.site_policies(kind).await?;
            let selected = util::apply_list_args(records, &list, global.quiet);
            if matches!(global.output, OutputFormat::Plain)
                && selected.iter().any(|v| policy_id(v).is_none())
            {
                return Err(CliError::ApiError {
                    code: "missing_id".into(),
                    message: "A policy has no usable ID. Use -o json to inspect the records."
                        .into(),
                    request_id: None,
                });
            }
            let p = output::Painter::new(global);
            let out = output::render_list(&global.output, &selected, |r| row(r, &p), record_id);
            output::print_output(&out, global.quiet)?;
        }
        PolicyCommand::Get { id } => {
            let saved = controller.site_policy(kind, &id).await?;
            output::print_output(&detail(&saved, global), global.quiet)?;
        }
        PolicyCommand::Create(fields) => {
            let saved = controller
                .save_site_policy(kind, None, &fields.payload(true)?)
                .await?;
            output::print_after_write(&detail(&saved, global), global.quiet);
        }
        PolicyCommand::Update { id, fields } => {
            let saved = controller
                .save_site_policy(kind, Some(&id), &fields.payload(false)?)
                .await?;
            output::print_after_write(&detail(&saved, global), global.quiet);
        }
        PolicyCommand::Delete { id } => {
            let what = match kind {
                SitePolicy::ContentFilter => "content filter",
                SitePolicy::MemberGroup => "member group",
                SitePolicy::NetworkObject => "network object",
                SitePolicy::TrafficRule => "traffic rule",
            };
            if util::confirm(&format!("Delete {what} {id}?"), global.yes)? {
                controller.delete_site_policy(kind, &id).await?;
                if !global.quiet {
                    eprintln!("Deleted {id}");
                }
            }
        }
    }
    Ok(())
}

pub async fn handle(
    controller: &Controller,
    args: TrafficRulesArgs,
    global: &GlobalOpts,
) -> Result<(), CliError> {
    util::ensure_session_access(controller, "traffic-rules").await?;
    match args.command {
        TrafficRulesCommand::Classic(cmd) => manage(controller, cmd, global).await,
        TrafficRulesCommand::Objects(cmd) => manage(controller, cmd, global).await,
        TrafficRulesCommand::Groups(cmd) => manage(controller, cmd, global).await,
    }
}
