use std::collections::BTreeSet;

use serde_json::Value;
use tabled::Tabled;
use unifly_api::ChangePreview;

use crate::cli::args::{GlobalOpts, OutputFormat};
use crate::cli::output;

#[derive(Tabled)]
struct Change {
    #[tabled(rename = "Field")]
    field: String,
    #[tabled(rename = "Before")]
    before: String,
    #[tabled(rename = "After")]
    after: String,
}

fn changes(path: &str, before: Option<&Value>, after: Option<&Value>, rows: &mut Vec<Change>) {
    if before == after {
        return;
    }
    let old = before.and_then(Value::as_object);
    let new = after.and_then(Value::as_object);
    if (before.is_none() || old.is_some()) && (after.is_none() || new.is_some()) {
        let keys: BTreeSet<_> = old
            .into_iter()
            .chain(new)
            .flat_map(|obj| obj.keys())
            .collect();
        if !keys.is_empty() {
            for key in keys {
                let field = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                changes(
                    &field,
                    old.and_then(|v| v.get(key)),
                    new.and_then(|v| v.get(key)),
                    rows,
                );
            }
            return;
        }
    }
    let display = |v: Option<&Value>| v.map_or_else(|| "(absent)".to_owned(), Value::to_string);
    rows.push(Change {
        field: path.escape_default().to_string(),
        before: display(before),
        after: display(after),
    });
}

pub fn render_change_preview(preview: &ChangePreview, global: &GlobalOpts) -> String {
    match global.output {
        OutputFormat::Json => return output::render_json_pretty(preview),
        OutputFormat::JsonCompact => return output::render_json_compact(preview),
        OutputFormat::Yaml => return output::render_yaml(preview),
        OutputFormat::Table | OutputFormat::Plain => {}
    }
    let mut rows = Vec::new();
    changes("", preview.before.as_ref(), Some(&preview.after), &mut rows);
    if matches!(global.output, OutputFormat::Plain) {
        return rows
            .into_iter()
            .map(|row| row.field)
            .collect::<Vec<_>>()
            .join("\n");
    }
    if rows.is_empty() {
        return "Dry run. No fields would change.".into();
    }
    let painter = output::Painter::new(global);
    for row in &mut rows {
        row.field = painter.name(&row.field);
        row.before = painter.muted(&row.before);
    }
    let operation = if preview.before.is_none() {
        "create"
    } else {
        "update"
    };
    format!(
        "Dry run ({operation}). No changes sent.\n{}",
        output::render_table(&rows)
    )
}

#[cfg(test)]
mod tests {
    use super::changes;
    use serde_json::json;

    #[test]
    fn nested_changes_distinguish_omissions_from_nulls_and_keep_arrays_intact() {
        let before = json!({"enabled":true, "filter":{"ports":[80,443]}, "description":null});
        let after = json!({"enabled":true, "filter":{"ports":[443]}, "schedule":{}});
        let mut rows = Vec::new();
        changes("", Some(&before), Some(&after), &mut rows);
        let values: Vec<_> = rows
            .iter()
            .map(|r| (r.field.as_str(), r.before.as_str(), r.after.as_str()))
            .collect();
        assert_eq!(
            values,
            [
                ("description", "null", "(absent)"),
                ("filter.ports", "[80,443]", "[443]"),
                ("schedule", "(absent)", "{}"),
            ]
        );
    }
}
