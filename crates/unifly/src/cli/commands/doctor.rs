//! One-shot checks using the same effective profile as a regular command.
//! Diagnostics use fixed messages. Upstream errors can contain response
//! bodies, URL credentials and other material unsuitable for a report.

use serde::Serialize;
use unifly_api::{Controller, ControllerConfig, CoreError, TlsVerification};

use super::cloud;
use crate::cli::args::GlobalOpts;
use crate::cli::error::CliError;
use crate::cli::output;
use crate::config::{ConnectionUsage, resolve};

#[derive(Default, Serialize)]
struct Report {
    status: &'static str,
    profile: Option<String>,
    controller: Option<String>,
    auth_mode: Option<String>,
    site: Option<String>,
    tls: Option<&'static str>,
    timeout_secs: Option<u64>,
    capabilities: Capabilities,
    checks: Vec<Check>,
}

/// A missing value means the probe did not run.
#[derive(Default, Serialize)]
struct Capabilities {
    integration: Option<bool>,
    session_http: Option<bool>,
    live_event_cookie: Option<bool>,
    cloud_identity: Option<bool>,
}

#[derive(Serialize)]
struct Check {
    name: &'static str,
    ok: bool,
    message: &'static str,
}

impl Report {
    fn check(&mut self, name: &'static str, result: Result<&'static str, &'static str>) {
        self.checks.push(Check {
            name,
            ok: result.is_ok(),
            message: result.unwrap_or_else(|message| message),
        });
    }

    async fn inspect(&mut self, global: &GlobalOpts) -> Result<(), CliError> {
        let cfg = resolve::load_config()?;
        self.profile = Some(resolve::active_profile_name(global, &cfg));
        let (profile, name) = resolve::connection_profile(&cfg, global)?;
        self.profile = name;
        self.site = Some(profile.site.clone());
        if !matches!(
            profile.auth_mode.as_str(),
            "integration" | "session" | "legacy" | "hybrid" | "cloud"
        ) {
            return Err(CliError::Validation {
                field: "auth_mode".into(),
                reason: "unknown authentication mode".into(),
            });
        }
        self.auth_mode = Some(profile.auth_mode.clone());
        self.timeout_secs = Some(global.timeout_secs(profile.timeout, Some(cfg.defaults.timeout)));
        let is_cloud = profile.auth_mode == "cloud";
        if is_cloud {
            let client = cloud::profile_client(
                &profile,
                self.profile.as_deref().unwrap_or("default"),
                global,
                &cfg.defaults,
            )?;
            let access = client.whoami().await;
            self.capabilities.cloud_identity = Some(access.is_ok());
            self.check(
                "Site Manager",
                access
                    .map(|_| "Key recognized.")
                    .map_err(|error| connection_hint(&error.into())),
            );
        }

        let mut config = resolve::resolve_startup(&cfg, global, ConnectionUsage::Command).await?;
        super::util::require_http_url(config.url.as_str())?;
        self.controller = Some(config.url.origin().ascii_serialization());
        self.tls = Some(if config.url.scheme() == "http" {
            "plain HTTP"
        } else {
            match config.tls {
                TlsVerification::SystemDefaults => "system",
                TlsVerification::CustomCa(_) => "custom CA",
                TlsVerification::DangerAcceptInvalid => "verification disabled",
            }
        });
        // Probe credentials without reusing or writing a cached cookie.
        config.no_session_cache = true;
        config.polling_interval_secs = 0;
        self.probe(config, is_cloud).await;
        Ok(())
    }

    async fn probe(&mut self, config: ControllerConfig, is_cloud: bool) {
        let controller = Controller::new(config);
        if let Err(error) = controller.connect_lightweight().await {
            self.check("Connection", Err(connection_hint(&error)));
            return;
        }
        let integration = controller.has_integration_access().await;
        self.capabilities.integration = Some(integration);
        if integration {
            let name = if is_cloud {
                "Cloud connector"
            } else {
                "Integration API"
            };
            self.check(name, Ok("Site resolved."));
        }
        if !is_cloud {
            let health = if controller.has_session_access().await {
                controller
                    .get_site_health()
                    .await
                    .map(|_| "Site health is readable.")
                    .map_err(|e| connection_hint(&e))
            } else {
                Err("Session login failed. Check your username, password and MFA settings.")
            };
            self.capabilities.session_http = Some(health.is_ok());
            self.check("Session HTTP", health);
        }
        self.capabilities.live_event_cookie = Some(controller.has_live_event_access().await);
        controller.disconnect().await;
    }

    fn describe(&self) -> String {
        let mut lines = vec![format!(
            "Profile {}   {}",
            self.profile.as_deref().unwrap_or("ad hoc"),
            self.status
        )];
        if let (Some(mode), Some(site)) = (&self.auth_mode, &self.site) {
            lines.push(format!("Auth {mode}   Site {site}"));
        }
        if let (Some(origin), Some(tls), Some(timeout)) =
            (&self.controller, self.tls, self.timeout_secs)
        {
            lines.push(format!("{origin}   TLS {tls}   Timeout {timeout}s"));
        }
        for check in &self.checks {
            let mark = if check.ok { "ok" } else { "failed" };
            lines.push(format!("{mark:<7} {:<17} {}", check.name, check.message));
        }
        if let Some(cookie) = self.capabilities.live_event_cookie {
            lines.push(
                if cookie {
                    "Session cookie available for live events."
                } else {
                    "For live events, use a local session or hybrid profile."
                }
                .into(),
            );
        }
        lines.join("\n")
    }
}

pub async fn handle(global: &GlobalOpts) -> Result<(), CliError> {
    let mut report = Report::default();
    if let Err(error) = report.inspect(global).await {
        report.check(
            "Setup",
            Err(setup_hint(&error, report.auth_mode.as_deref())),
        );
    }
    let usable = report.capabilities.integration == Some(true)
        || report.capabilities.session_http == Some(true);
    report.status = if !usable {
        "failed"
    } else if report.checks.iter().any(|c| !c.ok) {
        "partial"
    } else {
        "ok"
    };
    let rendered = output::render_single(&global.output, &report, Report::describe, |r| {
        r.status.to_owned()
    });
    output::print_output(&rendered, global.quiet)?;
    if !usable {
        return Err(CliError::DoctorFailed);
    }
    Ok(())
}

fn setup_hint(error: &CliError, auth_mode: Option<&str>) -> &'static str {
    match error {
        CliError::NoConfig { .. } => {
            "Run unifly config init for a local console or unifly config cloud-setup for Site Manager."
        }
        CliError::NoCredentials { .. } if matches!(auth_mode, Some("session" | "legacy")) => {
            "Check the username and password in this profile or set UNIFI_USERNAME and UNIFI_PASSWORD."
        }
        CliError::NoCredentials { .. } if auth_mode == Some("hybrid") => {
            "Hybrid access needs a local API key, username and password. Run unifly config init."
        }
        CliError::NoCredentials { .. } => {
            "Credentials missing. Check the profile or supply UNIFI_API_KEY for key access."
        }
        CliError::Validation { field, .. } if field == "auth_mode" => {
            "Set auth_mode to integration, session, hybrid or cloud."
        }
        CliError::Validation { field, .. } if field == "host_id" => {
            "Run unifly cloud hosts and select one console with --host-id."
        }
        CliError::InvalidConfig { .. } => "Use the full controller URL, including https://.",
        CliError::Validation { field, .. } if field == "controller" => {
            "Use the full controller URL, including https://."
        }
        CliError::AuthFailed { .. } => "Site Manager rejected the key. Check the cloud profile.",
        CliError::Timeout { .. } => "Console discovery timed out. Check Site Manager connectivity.",
        CliError::ConnectionFailed { .. } | CliError::ApiError { .. } => {
            "Console discovery failed. Check access with unifly cloud hosts."
        }
        _ => "Check config.toml and run unifly config profiles to verify the selected profile.",
    }
}

pub(super) fn connection_hint(error: &CoreError) -> &'static str {
    match error {
        CoreError::SiteNotFound { .. } => {
            "Site not found. Check the key's scope and select a site with --site."
        }
        CoreError::SiteAmbiguous { .. } => {
            "Multiple sites match. Use --site with the slug or UUID."
        }
        CoreError::AuthenticationFailed { message } if message.contains("Two-factor") => {
            "MFA required. Set a fresh UNIFI_TOTP or configure totp_command."
        }
        CoreError::AuthenticationFailed { .. }
        | CoreError::Api {
            status: Some(401 | 403),
            ..
        } => "Access denied. Check credentials and permissions for this site.",
        CoreError::Unsupported { .. } => {
            "Integration API unavailable. Check Settings > Control Plane > Integrations or use a session profile."
        }
        CoreError::Timeout { .. } => "Request timed out. Check connectivity and --timeout.",
        CoreError::ConnectionFailed { reason, .. }
            if reason.contains("certificate") || reason.contains("TLS") =>
        {
            "TLS failed. Check the hostname and configure ca_cert for a private CA."
        }
        CoreError::ConnectionFailed { .. } => {
            "Cannot reach the console. Check the address, DNS and console status."
        }
        CoreError::Api {
            status: Some(429), ..
        } => "Rate limit reached. Try again later.",
        CoreError::Api {
            status: Some(404), ..
        } => "Endpoint unavailable. Check the site and controller version.",
        _ => "Unexpected API response. Check the controller URL and version.",
    }
}
