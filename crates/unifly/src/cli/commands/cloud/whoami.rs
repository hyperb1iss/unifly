use std::fmt::Write as _;

use unifly_api::SiteManagerClient;
use unifly_api::site_manager_types::WhoAmI;

use crate::cli::args::GlobalOpts;
use crate::cli::error::CliError;
use crate::cli::output;

pub async fn handle(client: &SiteManagerClient, global: &GlobalOpts) -> Result<(), CliError> {
    let identity = client.whoami().await.map_err(|error| match error {
        unifly_api::Error::InvalidApiKey | unifly_api::Error::Timeout { .. } => {
            super::api_error(error)
        }
        _ => CliError::ApiError {
            code: "whoami".into(),
            message: super::super::doctor::connection_hint(&error.into()).into(),
            request_id: None,
        },
    })?;
    let rendered = output::render_single(&global.output, &identity, describe, |i| i.key.id.clone());
    output::print_output(&rendered, global.quiet)?;
    Ok(())
}

fn describe(identity: &WhoAmI) -> String {
    let key = &identity.key;
    let mut lines = vec![format!(
        "Key {} ({})   Expires: {}",
        key.id,
        key.key_type,
        key.expires_at.as_deref().unwrap_or("never")
    )];
    for entry in &identity.reach {
        let access = match (entry.allowed, entry.writes) {
            (false, _) => "denied",
            (_, Some(true)) => "read/write",
            (_, Some(false)) => "read only",
            (_, None) => "allowed",
        };
        let apps = entry
            .applications
            .iter()
            .chain(&entry.verbs)
            .cloned()
            .collect::<Vec<_>>();
        let mut line = format!("{:<16} {access}", entry.surface);
        if !apps.is_empty() {
            let _ = write!(line, " ({})", apps.join(", "));
        }
        lines.push(line);
        if let Some(reason) = &entry.reason
            && !reason.is_empty()
        {
            lines.push(format!("                 {reason}"));
        }
    }
    lines.join("\n")
}
