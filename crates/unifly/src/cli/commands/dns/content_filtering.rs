use serde_json::Value;
use tabled::Tabled;
use unifly_api::Controller;

use crate::cli::args::{ContentFilteringCommand, GlobalOpts, OutputFormat};
use crate::cli::commands::util;
use crate::cli::error::CliError;
use crate::cli::output;

#[derive(Tabled)]
struct CategoryRow {
    #[tabled(rename = "Category")]
    name: String,
}

#[derive(Tabled)]
struct RuleRow {
    #[tabled(rename = "ID")]
    id: String,
    #[tabled(rename = "Name")]
    name: String,
    #[tabled(rename = "Enabled")]
    enabled: String,
}

fn rule_id(rule: &Value) -> Option<&str> {
    ["id", "_id"].iter().find_map(|key| {
        rule.get(key)?
            .as_str()
            .filter(|value| !value.trim().is_empty() && !value.contains(char::is_control))
    })
}

pub(super) async fn handle(
    controller: &Controller,
    command: ContentFilteringCommand,
    global: &GlobalOpts,
) -> Result<(), CliError> {
    let p = output::Painter::new(global);
    let out = match command {
        ContentFilteringCommand::Categories => {
            let categories = controller.list_content_filter_categories().await?;
            output::render_list(
                &global.output,
                &categories,
                |name| CategoryRow { name: p.name(name) },
                Clone::clone,
            )
        }
        ContentFilteringCommand::List(list) => {
            let rules = controller.list_content_filters().await?;
            let selected = util::apply_list_args(rules, &list, global.quiet);
            if matches!(global.output, OutputFormat::Plain)
                && selected.iter().any(|r| rule_id(r).is_none())
            {
                return Err(CliError::ApiError {
                    code: "missing_id".into(),
                    message: "A content filter has no ID. Use -o json to inspect the rules.".into(),
                    request_id: None,
                });
            }
            output::render_list(
                &global.output,
                &selected,
                |rule| RuleRow {
                    id: p.id(rule_id(rule).unwrap_or("-")),
                    name: p.name(rule.get("name").and_then(Value::as_str).unwrap_or("-")),
                    enabled: rule
                        .get("enabled")
                        .and_then(Value::as_bool)
                        .map_or_else(|| p.muted("-"), |b| p.enabled(b)),
                },
                |rule| rule_id(rule).unwrap_or_default().to_owned(),
            )
        }
    };
    output::print_output(&out, global.quiet)?;
    Ok(())
}
