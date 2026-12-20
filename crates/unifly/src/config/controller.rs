//! One translation from effective profile settings to controller transport.

use std::time::Duration;

use unifly_api::{ControllerConfig, TlsVerification};

use super::{
    ConfigError, DEFAULT_CLOUD_CONTROLLER_URL, Defaults, Profile, redact_url_userinfo,
    resolve_auth, resolve_totp_provider, resolve_totp_token,
};

/// Accept the address people use in the browser. Keep reverse proxy
/// prefixes, but drop known console pages before building API URLs.
#[cfg(any(feature = "cli", test))]
pub(crate) fn setup_address(input: &str) -> Result<String, &'static str> {
    let input = input.trim();
    // URL parsing accepts an empty port, so a second or misspelled
    // scheme can otherwise send credentials to a host named "https".
    let host_and_path = input.split_once("://").map_or(input, |(_, rest)| rest);
    if host_and_path.starts_with('/')
        || host_and_path.split_once(':').is_some_and(|(name, _)| {
            name.eq_ignore_ascii_case("http") || name.eq_ignore_ascii_case("https")
        })
    {
        return Err("Enter just the host or a single URL such as https://192.168.1.1");
    }
    if input.contains(['@', '\\']) || input.chars().any(char::is_control) {
        return Err("Enter the controller address without credentials or special characters.");
    }
    let address = if input.contains("://") {
        input.to_owned()
    } else {
        format!("https://{input}")
    };
    let url = url::Url::parse(&address)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https") && url.has_host())
        .ok_or("The address needs a host, for example 192.168.1.1 or https://unifi.local")?;
    if url
        .host_str()
        .is_some_and(|host| host.trim_end_matches('.') == "unifi.ui.com")
    {
        return Err(
            "Use the local console address or run unifly config cloud-setup for Site Manager.",
        );
    }
    if matches!(
        url.path_segments().and_then(|mut segments| segments.next()),
        Some("network" | "manage" | "login" | "protect" | "access" | "talk" | "consoles" | "setup")
    ) {
        return Ok(url.origin().ascii_serialization());
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err("Enter the controller address without a query or fragment.");
    }
    Ok(address)
}

/// Runtime scheduling differs between a command and a persistent dashboard.
#[derive(Clone, Copy)]
pub enum ConnectionUsage {
    Command,
    Interactive,
}

pub(super) fn build(
    profile: &Profile,
    profile_name: Option<&str>,
    defaults: &Defaults,
    usage: ConnectionUsage,
) -> Result<ControllerConfig, ConfigError> {
    let is_cloud = profile.auth_mode == "cloud";
    let controller_url = if is_cloud && profile.controller.trim().is_empty() {
        DEFAULT_CLOUD_CONTROLLER_URL
    } else {
        profile.controller.as_str()
    };

    let url: url::Url = controller_url
        .parse()
        .map_err(|_| ConfigError::Validation {
            field: "controller".into(),
            reason: format!("invalid URL: {}", redact_url_userinfo(controller_url)),
        })?;

    let auth = resolve_auth(profile, profile_name.unwrap_or("default"))?;

    // Profile insecure > profile ca_cert > defaults insecure: a CA is
    // still verification, so only an explicit insecure=true skips it.
    let tls = if is_cloud {
        TlsVerification::SystemDefaults
    } else if profile.insecure.unwrap_or(false) {
        TlsVerification::DangerAcceptInvalid
    } else if let Some(ref ca_path) = profile.ca_cert {
        TlsVerification::CustomCa(ca_path.clone())
    } else if profile.insecure.unwrap_or(defaults.insecure) {
        TlsVerification::DangerAcceptInvalid
    } else {
        TlsVerification::SystemDefaults
    };

    let timeout = Duration::from_secs(profile.timeout.unwrap_or(defaults.timeout));

    let totp_token = resolve_totp_token(profile);
    let totp_provider = resolve_totp_provider(profile)?;

    let mut config = ControllerConfig {
        url,
        auth,
        site: profile.site.clone(),
        tls,
        timeout,
        refresh_interval_secs: if is_cloud { 60 } else { 10 },
        websocket_enabled: !is_cloud,
        polling_interval_secs: if is_cloud { 30 } else { 10 },
        totp_token,
        totp_provider,
        profile_name: profile_name.map(str::to_owned),
        no_session_cache: is_cloud,
    };
    if matches!(usage, ConnectionUsage::Command) {
        config.refresh_interval_secs = 0;
        config.websocket_enabled = false;
        config.polling_interval_secs = 30;
    }
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::setup_address;

    #[test]
    fn setup_accepts_console_pages_and_keeps_proxy_prefixes() {
        for (typed, expected) in [
            (" 192.168.1.1 ", "https://192.168.1.1"),
            (
                "unifi.local:8443/manage/site/default",
                "https://unifi.local:8443",
            ),
            ("https://[::1]/network/default?tab=1", "https://[::1]"),
            ("http://proxy.local/unifi", "http://proxy.local/unifi"),
        ] {
            assert_eq!(setup_address(typed).as_deref(), Ok(expected));
        }
    }

    #[test]
    fn setup_rejects_invalid_and_cloud_addresses_without_echoing_input() {
        for typed in [
            "",
            "bad host",
            "https:/192.168.1.1",
            "https://https://192.168.1.1",
            "http:controller.local",
            "HTTPS:///controller.local",
            "/network/default",
            "https://user:secret/path@console.local",
            "ftp://console.local",
            "https://unifi.ui.com/consoles/abc",
            "https://user:secret@console.local/network",
            "console.local/?key=secret",
        ] {
            let problem = setup_address(typed).expect_err(typed);
            assert!(!problem.contains("secret"));
        }
    }
}
