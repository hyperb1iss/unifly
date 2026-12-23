use std::collections::HashMap;
use std::io::IsTerminal;

use dialoguer::{Confirm, Input, Select};
use opaline::adapters::owo_colors::OwoThemeExt;
use owo_colors::OwoColorize;
use secrecy::{ExposeSecret, SecretString};
use unifly_api::integration_types::SiteResponse;
use unifly_api::site_manager_types::Host;
use unifly_api::{SiteManagerClient, TransportConfig};

use crate::cli::args::{ColorMode, GlobalOpts};
use crate::cli::commands::cloud;
use crate::cli::error::{CliError, shell_quote};
use crate::cli::output;
use crate::config::{Config, Profile, setup_address};

use super::pending_secrets::{PendingSecrets, keyring_error};

enum ApiKeyStorage {
    Env(String),
    Keyring,
    Plaintext,
}

struct CloudApiKeySetup {
    secret: SecretString,
    storage: ApiKeyStorage,
}

struct WizardUi {
    theme: opaline::Theme,
    enabled: bool,
}

impl WizardUi {
    fn new(global: &GlobalOpts) -> Self {
        let enabled = match global.color {
            ColorMode::Always => true,
            ColorMode::Never => false,
            ColorMode::Auto => {
                std::io::stderr().is_terminal() && std::env::var("NO_COLOR").is_err()
            }
        };

        Self {
            theme: output::load_theme(None),
            enabled,
        }
    }

    fn paint(&self, text: &str, token: &str) -> String {
        if self.enabled {
            output::themed(&self.theme, text, token)
        } else {
            text.to_owned()
        }
    }

    fn keyword(&self, text: &str) -> String {
        if self.enabled {
            format!("{}", text.style(self.theme.owo_style("keyword")))
        } else {
            text.to_owned()
        }
    }

    fn accent(&self, text: &str) -> String {
        self.paint(text, "accent.secondary")
    }

    fn muted(&self, text: &str) -> String {
        self.paint(text, "text.muted")
    }

    fn detail_id(&self, text: &str) -> String {
        self.paint(text, "text.dim")
    }

    fn rule(&self) -> String {
        self.muted(&"─".repeat(58))
    }

    fn banner(&self, title: &str, subtitle: &str) {
        eprintln!("{}", self.rule());
        eprintln!("{} {}", self.accent("◆"), self.keyword(title));
        eprintln!("  {}", self.muted(subtitle));
        eprintln!("{}", self.rule());
    }

    fn status(&self, icon: &str, token: &str, message: &str) {
        eprintln!("  {} {}", self.paint(icon, token), message);
    }

    fn step(&self, message: &str) {
        self.status("↻", "accent.secondary", message);
    }

    fn success(&self, message: &str) {
        self.status("✓", "success", message);
    }

    fn warning(&self, message: &str) {
        self.status("!", "warning", message);
    }

    fn meta(&self, label: &str, value: &str) {
        let label = format!("{label:>12}:");
        eprintln!("  {} {}", self.muted(&label), value);
    }
}

fn prompt_err(error: impl std::fmt::Display) -> CliError {
    CliError::Validation {
        field: "interactive".into(),
        reason: format!("prompt failed: {error}"),
    }
}

/// Store a secret through the same keyring path and error classification
/// the TUI uses. The CLI never falls back on its own: when no keyring is
/// usable it says so, and plaintext storage stays an explicit choice.
fn write_keyring_secret(secret: &str, keyring_key: &str, label: &str) -> Result<(), CliError> {
    use crate::config::{OsKeyring, SecretStore};

    OsKeyring
        .set(keyring_key, secret)
        .map_err(|error| keyring_error(label, &error))
}

fn prompt_credentials() -> Result<(String, String), CliError> {
    let user: String = Input::new()
        .with_prompt("Username")
        .interact_text()
        .map_err(prompt_err)?;

    let pass = rpassword::prompt_password("Password: ").map_err(prompt_err)?;

    if user.is_empty() || pass.is_empty() {
        return Err(CliError::Validation {
            field: "credentials".into(),
            reason: "username and password cannot be empty".into(),
        });
    }

    Ok((user, pass))
}

/// Ask where `secret` goes. The keyring choice only holds it in `secrets`,
/// stored once the wizard's last prompt is answered; the plaintext choice
/// returns it for the profile.
fn prompt_keyring_storage(
    secrets: &mut PendingSecrets,
    secret: &str,
    keyring_key: &str,
    prompt: &str,
    label: &'static str,
) -> Result<Option<String>, CliError> {
    let choices = &[
        "Store in system keyring (recommended)",
        "Save to config file (plaintext)",
    ];
    let selection = Select::new()
        .with_prompt(prompt)
        .items(choices)
        .default(0)
        .interact()
        .map_err(prompt_err)?;

    if selection == 0 {
        secrets.add(keyring_key.to_owned(), label, SecretString::from(secret));
        Ok(None)
    } else {
        Ok(Some(secret.to_owned()))
    }
}

fn store_secret(key: &str, label: &str) -> Result<(), CliError> {
    let secret = rpassword::prompt_password(label).map_err(prompt_err)?;
    if secret.is_empty() {
        return Err(CliError::Validation {
            field: "secret".into(),
            reason: "value cannot be empty".into(),
        });
    }
    write_keyring_secret(&secret, key, "secret")
}

/// Guess whether a controller URL points at a LAN device that will present
/// a self-signed certificate: bare IPs, single-label hostnames, and
/// local-only suffixes default the wizard's TLS prompt to "yes", public
/// hostnames to "no". Unparseable input is treated as local.
fn likely_self_signed(controller: &str) -> bool {
    let Ok(url) = url::Url::parse(controller) else {
        return true;
    };

    match url.host() {
        Some(url::Host::Ipv4(_) | url::Host::Ipv6(_)) | None => true,
        Some(url::Host::Domain(domain)) => {
            let domain = domain.trim_end_matches('.').to_ascii_lowercase();
            !domain.contains('.')
                || [".local", ".lan", ".home", ".internal", ".home.arpa"]
                    .iter()
                    .any(|suffix| domain.ends_with(suffix))
        }
    }
}

fn slugify_profile_name(name: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = false;

    for ch in name.chars().flat_map(char::to_lowercase) {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            last_dash = false;
        } else if !slug.is_empty() && !last_dash {
            slug.push('-');
            last_dash = true;
        }
    }

    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "cloud".into()
    } else {
        trimmed.into()
    }
}

fn next_available_profile_name(base: &str, profiles: &HashMap<String, Profile>) -> String {
    let base = slugify_profile_name(base);
    if !profiles.contains_key(&base) {
        return base;
    }

    for index in 2.. {
        let candidate = format!("{base}-{index}");
        if !profiles.contains_key(&candidate) {
            return candidate;
        }
    }

    unreachable!("integer sequence is unbounded")
}

fn host_choice_label(host: &Host) -> String {
    let mut details = Vec::new();
    let model = host.model_name();
    let status = host.status();

    if !model.is_empty() {
        details.push(model);
    }
    if status != "unknown" {
        details.push(status);
    }
    if host.is_owner_host() {
        details.push("owner".into());
    }

    if details.is_empty() {
        host.display_name()
    } else {
        format!("{} [{}]", host.display_name(), details.join(" • "))
    }
}

fn site_choice_label(site: &SiteResponse) -> String {
    if site.name == site.internal_reference {
        site.name.clone()
    } else {
        format!("{} ({})", site.name, site.internal_reference)
    }
}

fn prompt_cloud_api_key() -> Result<CloudApiKeySetup, CliError> {
    if let Ok(api_key) = std::env::var("UNIFI_API_KEY")
        && !api_key.trim().is_empty()
    {
        let selection = Select::new()
            .with_prompt("How should unifly get your Site Manager API key?")
            .items([
                "Use current UNIFI_API_KEY environment variable (recommended)",
                "Paste a different API key",
            ])
            .default(0)
            .interact()
            .map_err(prompt_err)?;

        if selection == 0 {
            return Ok(CloudApiKeySetup {
                secret: SecretString::from(api_key),
                storage: ApiKeyStorage::Env("UNIFI_API_KEY".into()),
            });
        }
    }

    let api_key = rpassword::prompt_password("Site Manager API key: ").map_err(prompt_err)?;
    if api_key.trim().is_empty() {
        return Err(CliError::Validation {
            field: "api_key".into(),
            reason: "API key cannot be empty".into(),
        });
    }

    let storage = match Select::new()
        .with_prompt("Where should unifly store the API key?")
        .items([
            "Store in system keyring (recommended)",
            "Save to config file (plaintext)",
        ])
        .default(0)
        .interact()
        .map_err(prompt_err)?
    {
        0 => ApiKeyStorage::Keyring,
        _ => ApiKeyStorage::Plaintext,
    };

    Ok(CloudApiKeySetup {
        secret: SecretString::from(api_key),
        storage,
    })
}

fn select_host<'a>(ui: &WizardUi, hosts: &'a [Host]) -> Result<&'a Host, CliError> {
    match hosts {
        [] => Err(CliError::Validation {
            field: "api_key".into(),
            reason: "no cloud consoles are accessible with this API key".into(),
        }),
        [host] => {
            ui.success(&format!(
                "Using console {}",
                ui.accent(&host.display_name())
            ));
            Ok(host)
        }
        _ => {
            let choices = hosts.iter().map(host_choice_label).collect::<Vec<_>>();
            let default = hosts.iter().position(Host::is_owner_host).unwrap_or(0);
            let selection = Select::new()
                .with_prompt("Which console should this profile use?")
                .items(&choices)
                .default(default)
                .interact()
                .map_err(prompt_err)?;
            Ok(&hosts[selection])
        }
    }
}

fn select_site_internal_reference(
    ui: &WizardUi,
    sites: &[SiteResponse],
) -> Result<String, CliError> {
    match sites {
        [] => Err(CliError::Validation {
            field: "site".into(),
            reason: "The connector returned no sites. Check the console is online and the key has Network access, then run unifly config cloud-setup again.".into(),
        }),
        [site] => {
            ui.success(&format!(
                "Using site {}",
                ui.accent(&site_choice_label(site))
            ));
            Ok(site.internal_reference.clone())
        }
        _ => {
            let choices = sites.iter().map(site_choice_label).collect::<Vec<_>>();
            let default = sites
                .iter()
                .position(|site| site.internal_reference == "default")
                .unwrap_or(0);
            let selection = Select::new()
                .with_prompt("Which site should this profile target by default?")
                .items(&choices)
                .default(default)
                .interact()
                .map_err(prompt_err)?;
            Ok(sites[selection].internal_reference.clone())
        }
    }
}

fn prompt_profile_name(
    ui: &WizardUi,
    default_name: &str,
    profiles: &HashMap<String, Profile>,
) -> Result<String, CliError> {
    let mut suggested = default_name.to_owned();

    loop {
        let entered: String = Input::new()
            .with_prompt("Profile name")
            .default(suggested.clone())
            .interact_text()
            .map_err(prompt_err)?;
        let entered = entered.trim();

        if entered.is_empty() {
            ui.warning("Profile name cannot be empty");
            continue;
        }

        if !profiles.contains_key(entered) {
            return Ok(entered.into());
        }

        let overwrite = Confirm::new()
            .with_prompt(format!("Profile '{entered}' already exists. Replace it?"))
            .default(false)
            .interact()
            .map_err(prompt_err)?;

        if overwrite {
            return Ok(entered.into());
        }

        suggested = next_available_profile_name(entered, profiles);
        ui.warning(&format!(
            "Keeping the existing profile. Try {} instead.",
            ui.accent(&suggested)
        ));
    }
}

/// Where the profile finds its API key: `(api_key, api_key_env)` for the
/// profile, with a keyring choice held in `secrets` until the wizard ends.
fn persist_cloud_api_key(
    secrets: &mut PendingSecrets,
    profile_name: &str,
    setup: &CloudApiKeySetup,
) -> (Option<String>, Option<String>) {
    match &setup.storage {
        ApiKeyStorage::Env(env_name) => (None, Some(env_name.clone())),
        ApiKeyStorage::Keyring => {
            secrets.add(
                crate::config::api_key_keyring_key(profile_name),
                "API key",
                setup.secret.clone(),
            );
            (None, None)
        }
        ApiKeyStorage::Plaintext => (Some(setup.secret.expose_secret().to_owned()), None),
    }
}

/// Ask whether the profile just set up becomes the default, unless it
/// already is.
fn confirm_make_default(cfg: &Config, profile_name: &str) -> Result<bool, CliError> {
    if cfg.default_profile.as_deref() == Some(profile_name) {
        return Ok(true);
    }
    Confirm::new()
        .with_prompt("Make this your default profile?")
        .default(cfg.profiles.is_empty() || cfg.default_profile.is_none())
        .interact()
        .map_err(prompt_err)
}

/// Put `profile` into `cfg` under `name`, replacing only a profile of that
/// name, and make it the default when `make_default` is set. Every other
/// profile and setting stays as it was.
fn add_profile(cfg: &mut Config, name: &str, profile: Profile, make_default: bool) {
    cfg.profiles.insert(name.to_owned(), profile);
    if make_default {
        cfg.default_profile = Some(name.to_owned());
    }
}

/// Save what a setup wizard collected: `profile` under `profile_name` in
/// the config at `path`, then the held `secrets`, undone if the save fails.
/// Returns the labels of the secrets stored in the keyring.
///
/// The config is loaded again here rather than reused from when the wizard
/// started: it can wait at a prompt for minutes, and a change made from
/// another terminal meanwhile must not be lost.
fn finish_wizard(
    path: &std::path::Path,
    store: &dyn crate::config::SecretStore,
    profile_name: &str,
    profile: Profile,
    make_default: bool,
    secrets: PendingSecrets,
) -> Result<Vec<&'static str>, CliError> {
    let mut cfg = crate::config::load_config_from(path)?;
    add_profile(&mut cfg, profile_name, profile, make_default);
    secrets.commit(store, || {
        crate::config::save_config_to(path, &cfg).map_err(CliError::from)
    })
}

#[allow(clippy::too_many_lines)]
pub(super) fn run_init(global: &GlobalOpts) -> Result<(), CliError> {
    // Load before any prompt, so a config file that cannot be loaded stops
    // the wizard before it asks for anything.
    let cfg = crate::config::load_config()?;
    let mut secrets = PendingSecrets::default();
    let ui = WizardUi::new(global);
    let config_path = crate::config::config_path();
    ui.banner(
        "UniFi CLI • local setup",
        "Connect directly to your controller. For Site Manager, run unifly config cloud-setup.",
    );
    ui.meta(
        "Config path",
        &ui.accent(&config_path.display().to_string()),
    );
    eprintln!();

    let profile_name = prompt_profile_name(&ui, "default", &cfg.profiles)?;

    let address: String = Input::new()
        .with_prompt("Controller address (IP, hostname, or URL)")
        .default("https://192.168.1.1".into())
        .validate_with(|value: &String| setup_address(value).map(|_| ()))
        .interact_text()
        .map_err(prompt_err)?;
    let controller = setup_address(&address).map_err(prompt_err)?;
    if controller != address {
        ui.meta("Controller", &ui.accent(&controller));
    }

    // UDMs/UCGs ship self-signed certs; a profile without `insecure` fails
    // TLS in every surface that doesn't pass -k (issue #25 root cause).
    let insecure = Confirm::new()
        .with_prompt("Does the controller use a self-signed certificate? (skips TLS verification)")
        .default(likely_self_signed(&controller))
        .interact()
        .map_err(prompt_err)?;

    let auth_choices = &[
        "API Key (recommended on UniFi OS)",
        "Username/Password",
        "Hybrid (API key + login for live events)",
    ];
    let auth_selection = Select::new()
        .with_prompt("Authentication method")
        .items(auth_choices)
        .default(0)
        .interact()
        .map_err(prompt_err)?;

    if auth_selection != 1 {
        ui.meta(
            "Create key",
            "UniFi Network > Settings > Control Plane > Integrations",
        );
    }
    let (auth_mode, api_key, username, password) = match auth_selection {
        0 => {
            let key = rpassword::prompt_password("API key: ").map_err(prompt_err)?;

            if key.is_empty() {
                return Err(CliError::Validation {
                    field: "api_key".into(),
                    reason: "API key cannot be empty".into(),
                });
            }

            let api_key_field = prompt_keyring_storage(
                &mut secrets,
                &key,
                &format!("{profile_name}/api-key"),
                "Where to store the API key?",
                "API key",
            )?;

            ("integration".to_string(), api_key_field, None, None)
        }
        1 => {
            let (user, pass) = prompt_credentials()?;

            let password_field = prompt_keyring_storage(
                &mut secrets,
                &pass,
                &format!("{profile_name}/password"),
                "Where to store the password?",
                "Password",
            )?;

            ("session".to_string(), None, Some(user), password_field)
        }
        _ => {
            eprintln!();
            ui.step("Hybrid uses the API key for the Integration API.");
            eprintln!(
                "  {}",
                ui.muted("Your login enables Session HTTP and live events.")
            );
            eprintln!();

            let key = rpassword::prompt_password("API key: ").map_err(prompt_err)?;

            if key.is_empty() {
                return Err(CliError::Validation {
                    field: "api_key".into(),
                    reason: "API key cannot be empty".into(),
                });
            }

            let api_key_field = prompt_keyring_storage(
                &mut secrets,
                &key,
                &format!("{profile_name}/api-key"),
                "Where to store the API key?",
                "API key",
            )?;

            let (user, pass) = prompt_credentials()?;

            let password_field = prompt_keyring_storage(
                &mut secrets,
                &pass,
                &format!("{profile_name}/password"),
                "Where to store the password?",
                "Password",
            )?;

            (
                "hybrid".to_string(),
                api_key_field,
                Some(user),
                password_field,
            )
        }
    };

    let site: String = Input::new()
        .with_prompt("Site (press Enter for the default site)")
        .default("default".into())
        .interact_text()
        .map_err(prompt_err)?;

    let controller_display = controller.clone();
    let site_display = site.clone();

    let profile = Profile {
        controller,
        site,
        auth_mode,
        api_key,
        api_key_env: None,
        host_id: None,
        host_id_env: None,
        username,
        password,
        totp_env: None,
        totp_command: None,
        ca_cert: None,
        insecure: Some(insecure),
        timeout: None,
    };

    let make_default = confirm_make_default(&cfg, &profile_name)?;
    let stored = finish_wizard(
        &config_path,
        &crate::config::OsKeyring,
        &profile_name,
        profile,
        make_default,
        secrets,
    )?;

    eprintln!();
    for label in stored {
        ui.success(&format!("{label} stored in system keyring"));
    }
    ui.success("Configuration written");
    ui.meta("Profile", &ui.accent(&profile_name));
    ui.meta("Controller", &ui.accent(&controller_display));
    ui.meta("Site", &ui.accent(&site_display));
    if insecure {
        ui.meta("TLS", &ui.accent("certificate verification disabled"));
    }
    ui.meta(
        "Config path",
        &ui.accent(&config_path.display().to_string()),
    );
    eprintln!();
    let try_command = if make_default {
        "unifly devices list".to_owned()
    } else {
        format!("unifly -p {profile_name} devices list")
    };
    ui.meta("Try", &ui.keyword(&try_command));

    Ok(())
}

fn cloud_setup_url(controller: Option<&str>) -> Result<&str, CliError> {
    let base = controller
        .unwrap_or(crate::config::DEFAULT_CLOUD_CONTROLLER_URL)
        .trim()
        .trim_end_matches('/');
    if base.contains(['@', '?', '#']) {
        return Err(CliError::InvalidConfig {
            message: "Use the Site Manager API base URL without credentials, query or fragment."
                .into(),
        });
    }
    crate::cli::commands::util::require_http_url(base)?;
    Ok(base
        .strip_suffix("/v1")
        .filter(|prefix| !prefix.ends_with('/'))
        .unwrap_or(base))
}

/// Verify fleet and Network access before prompting for a profile name
/// or touching the keyring.
async fn choose_cloud_profile(
    ui: &WizardUi,
    controller: &str,
    key: &SecretString,
    transport: &TransportConfig,
) -> Result<(String, Profile), CliError> {
    let site_manager =
        SiteManagerClient::from_api_key(controller, key, transport).map_err(cloud::api_error)?;
    ui.step("Checking which consoles this API key can see...");
    let hosts = site_manager.list_hosts().await.map_err(cloud::api_error)?;
    let host = select_host(ui, &hosts)?;
    ui.step(&format!(
        "Reading sites from {}...",
        ui.accent(&host.display_name())
    ));
    let sites = cloud::connector_sites(controller, &host.id, key, transport).await?;
    let site = select_site_internal_reference(ui, &sites)?;
    let profile = Profile {
        controller: controller.into(),
        site,
        auth_mode: "cloud".into(),
        api_key: None,
        api_key_env: None,
        host_id: Some(host.id.clone()),
        host_id_env: None,
        username: None,
        password: None,
        totp_env: None,
        totp_command: None,
        ca_cert: None,
        insecure: None,
        timeout: None,
    };
    Ok((host.display_name(), profile))
}

pub(super) async fn run_cloud_setup(global: &GlobalOpts) -> Result<(), CliError> {
    // Load before any prompt, so a config file that cannot be loaded stops
    // the wizard before it asks for anything.
    let cfg = crate::config::load_config()?;
    let mut secrets = PendingSecrets::default();
    let ui = WizardUi::new(global);
    let config_path = crate::config::config_path();
    let controller = cloud_setup_url(global.controller.as_deref())?;
    let transport = cloud::cloud_transport(global, None, Some(cfg.defaults.timeout));

    ui.banner(
        "UniFi CLI • cloud setup",
        "Validate a Site Manager API key, pick a console, and write a ready-to-use cloud profile.",
    );
    ui.meta(
        "Config path",
        &ui.accent(&config_path.display().to_string()),
    );
    ui.meta("API base", &ui.accent(controller));
    eprintln!();

    let api_key_setup = prompt_cloud_api_key()?;
    let (console, mut profile) =
        choose_cloud_profile(&ui, controller, &api_key_setup.secret, &transport).await?;
    let suggested_profile = next_available_profile_name(&console, &cfg.profiles);
    let profile_name = prompt_profile_name(&ui, &suggested_profile, &cfg.profiles)?;
    (profile.api_key, profile.api_key_env) =
        persist_cloud_api_key(&mut secrets, &profile_name, &api_key_setup);
    let make_default = confirm_make_default(&cfg, &profile_name)?;
    let host_id = profile.host_id.clone().unwrap_or_default();
    let site = profile.site.clone();
    let stored = finish_wizard(
        &config_path,
        &crate::config::OsKeyring,
        &profile_name,
        profile,
        make_default,
        secrets,
    )?;

    eprintln!();
    for label in stored {
        ui.success(&format!("{label} stored in system keyring"));
    }
    ui.success("Cloud profile written");
    ui.meta("Profile", &ui.accent(&profile_name));
    ui.meta("Console", &ui.accent(&console));
    ui.meta("Host ID", &ui.detail_id(&host_id));
    ui.meta("Site", &ui.accent(&site));
    ui.meta(
        "Config path",
        &ui.accent(&config_path.display().to_string()),
    );

    if let ApiKeyStorage::Env(env_name) = &api_key_setup.storage {
        eprintln!();
        ui.warning(&format!(
            "Keep {} exported when using this profile.",
            ui.keyword(env_name)
        ));
    }

    eprintln!();
    let command = format!("unifly -p {}", shell_quote(&profile_name));
    ui.meta("Check", &ui.keyword(&format!("{command} doctor")));
    ui.meta("Try", &ui.keyword(&format!("{command} devices list")));
    ui.meta("Cloud", &ui.keyword(&format!("{command} cloud hosts")));
    #[cfg(feature = "tui")]
    ui.meta("TUI", &ui.keyword(&format!("{command} tui")));

    Ok(())
}

pub(super) fn store_profile_secrets(profile_name: &str, auth_mode: &str) -> Result<(), CliError> {
    match auth_mode {
        "hybrid" => {
            store_secret(&format!("{profile_name}/api-key"), "API key: ")?;
            store_secret(&format!("{profile_name}/password"), "Password: ")?;
        }
        "integration" | "cloud" => {
            store_secret(&format!("{profile_name}/api-key"), "API key: ")?;
        }
        _ => {
            store_secret(&format!("{profile_name}/password"), "Password: ")?;
        }
    }

    eprintln!("✓ Secret(s) stored in system keyring for profile '{profile_name}'");
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::{
        add_profile, cloud_setup_url, finish_wizard, likely_self_signed,
        next_available_profile_name, slugify_profile_name,
    };
    use crate::cli::commands::config_cmd::pending_secrets::PendingSecrets;
    use crate::config::{Config, Profile, SecretStore, SecretStoreError};

    /// A keyring for saves that hold no secrets.
    struct NoSecrets;

    impl SecretStore for NoSecrets {
        fn get(&self, _key: &str) -> Result<Option<String>, SecretStoreError> {
            Ok(None)
        }

        fn set(&self, _key: &str, _secret: &str) -> Result<(), SecretStoreError> {
            Ok(())
        }

        fn delete(&self, _key: &str) -> Result<(), SecretStoreError> {
            Ok(())
        }
    }

    /// A wizard can sit at a prompt for minutes. A profile added from
    /// another terminal meanwhile must survive the wizard's save.
    #[test]
    fn finish_wizard_keeps_changes_made_while_it_ran() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "default_profile = \"work\"\n[profiles.work]\ncontroller = \"https://10.0.0.1\"\n",
        )
        .expect("write config");
        std::fs::write(
            &path,
            "default_profile = \"work\"\n[profiles.work]\ncontroller = \"https://10.0.0.1\"\n\
             [profiles.lab]\ncontroller = \"https://10.0.9.1\"\n",
        )
        .expect("change config from another terminal");

        finish_wizard(
            &path,
            &NoSecrets,
            "home",
            sample_profile(),
            false,
            PendingSecrets::default(),
        )
        .expect("finish");

        let cfg = crate::config::load_config_from(&path).expect("reload");
        assert!(cfg.profiles.contains_key("home"));
        assert!(cfg.profiles.contains_key("work"));
        assert!(cfg.profiles.contains_key("lab"), "the wizard lost a change");
    }

    fn sample_profile() -> Profile {
        Profile {
            controller: String::new(),
            site: "default".into(),
            auth_mode: "cloud".into(),
            api_key: None,
            api_key_env: None,
            host_id: Some("host-1".into()),
            host_id_env: None,
            username: None,
            password: None,
            totp_env: None,
            totp_command: None,
            ca_cert: None,
            insecure: None,
            timeout: None,
        }
    }

    fn two_profile_config() -> Config {
        toml::from_str(
            r#"
            default_profile = "work"

            [defaults]
            timeout = 45

            [profiles.work]
            controller = "https://10.0.0.1"

            [profiles.lab]
            controller = "https://10.0.9.1"

            [demo]
            redact_names = ["Bliss"]
            "#,
        )
        .expect("sample config parses")
    }

    /// `config init` adds a profile next to the others; replacing the whole
    /// file erased every other profile, [defaults], and [demo].
    #[test]
    fn add_profile_keeps_the_rest_of_the_config() {
        let mut cfg = two_profile_config();
        let mut home = sample_profile();
        home.controller = "https://192.168.1.1".into();

        add_profile(&mut cfg, "home", home, false);

        assert_eq!(cfg.default_profile.as_deref(), Some("work"));
        assert_eq!(cfg.profiles["home"].controller, "https://192.168.1.1");
        assert_eq!(cfg.profiles["work"].controller, "https://10.0.0.1");
        assert_eq!(cfg.profiles["lab"].controller, "https://10.0.9.1");
        assert_eq!(cfg.defaults.timeout, 45);
        assert_eq!(cfg.demo.redact_names, ["Bliss"]);
    }

    #[test]
    fn add_profile_replaces_only_the_profile_of_that_name() {
        let mut cfg = two_profile_config();
        let mut lab = sample_profile();
        lab.controller = "https://10.0.9.2".into();

        add_profile(&mut cfg, "lab", lab, true);

        assert_eq!(cfg.default_profile.as_deref(), Some("lab"));
        assert_eq!(cfg.profiles.len(), 2);
        assert_eq!(cfg.profiles["lab"].controller, "https://10.0.9.2");
        assert_eq!(cfg.profiles["work"].controller, "https://10.0.0.1");
    }

    #[test]
    fn slugify_profile_name_normalizes_console_names() {
        assert_eq!(slugify_profile_name("Work UDM-Pro Max"), "work-udm-pro-max");
        assert_eq!(slugify_profile_name("   "), "cloud");
    }

    #[test]
    fn next_available_profile_name_appends_numeric_suffix() {
        let mut profiles = HashMap::new();
        profiles.insert("work".into(), sample_profile());
        profiles.insert("work-2".into(), sample_profile());

        assert_eq!(next_available_profile_name("work", &profiles), "work-3");
    }

    #[test]
    fn likely_self_signed_defaults_yes_for_local_controllers() {
        assert!(likely_self_signed("https://192.168.1.1"));
        assert!(likely_self_signed("https://[fe80::1]:8443"));
        assert!(likely_self_signed("https://udm.local"));
        assert!(likely_self_signed("https://gateway.lan"));
        assert!(likely_self_signed("https://dream-machine"));
        assert!(likely_self_signed("192.168.1.1"));
    }

    #[test]
    fn likely_self_signed_defaults_no_for_public_hostnames() {
        assert!(!likely_self_signed("https://unifi.example.com"));
        assert!(!likely_self_signed("https://controller.example.com:8443"));
    }

    #[tokio::test]
    async fn cloud_wizard_profile_opens_the_selected_site_in_cli_and_dashboard() {
        use clap::{CommandFactory, FromArgMatches};
        use secrecy::SecretString;
        use serde_json::json;
        use unifly_api::{Controller, TlsVerification};
        use wiremock::matchers::{header, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        use super::{
            ApiKeyStorage, CloudApiKeySetup, WizardUi, choose_cloud_profile, cloud,
            persist_cloud_api_key,
        };
        use crate::cli::args::Cli;
        use crate::config::{ConnectionUsage, load_config_from, resolve::resolve_startup};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/hosts"))
            .and(header("X-API-KEY", "fixture-key"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "data":[{"id":"console","name":"My Console"}]
            })))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(
                "/v1/connector/consoles/console/proxy/network/integration/v1/sites",
            ))
            .and(header("X-API-KEY", "fixture-key"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "offset": 0, "limit": 50, "count": 1, "totalCount": 1,
                "data": [{
                    "id": "550e8400-e29b-41d4-a716-446655440000",
                    "internalReference": "branch",
                    "name": "Branch Office"
                }]
            })))
            .expect(3)
            .mount(&server)
            .await;

        let matches = Cli::command()
            .mut_args(|arg| arg.env(None::<&str>))
            .try_get_matches_from(["unifly", "-p", "branch", "devices", "list"])
            .expect("arguments");
        let flags = Cli::from_arg_matches(&matches).expect("CLI").global;
        let ui = WizardUi {
            theme: crate::cli::output::load_theme(Some("silkcircuit-neon")),
            enabled: false,
        };
        let setup = CloudApiKeySetup {
            secret: SecretString::from("fixture-key"),
            storage: ApiKeyStorage::Plaintext,
        };
        let transport = cloud::cloud_transport(&flags, None, Some(5));
        let base = format!("{}/v1/", server.uri());
        let (console, mut profile) = choose_cloud_profile(
            &ui,
            cloud_setup_url(Some(&base)).expect("base"),
            &setup.secret,
            &transport,
        )
        .await
        .expect("selected site");
        assert_eq!(console, "My Console");
        let mut secrets = PendingSecrets::default();
        (profile.api_key, profile.api_key_env) =
            persist_cloud_api_key(&mut secrets, "branch", &setup);
        let dir = tempfile::tempdir().expect("tempdir");
        let config = dir.path().join("config.toml");
        std::fs::write(
            &config,
            "default_profile = 'home'\n[defaults]\ninsecure = true\n\
             [profiles.home]\ncontroller = 'https://home.invalid'\n",
        )
        .expect("fixture");
        finish_wizard(&config, &NoSecrets, "branch", profile, false, secrets).expect("save");
        let cfg = load_config_from(&config).expect("reload");
        assert_eq!(cfg.default_profile.as_deref(), Some("home"));
        assert_eq!(cfg.profiles["branch"].host_id.as_deref(), Some("console"));
        for usage in [ConnectionUsage::Command, ConnectionUsage::Interactive] {
            let connection = resolve_startup(&cfg, &flags, usage).await.expect("resolve");
            assert_eq!(connection.site, "branch");
            assert!(matches!(connection.tls, TlsVerification::SystemDefaults));
            assert!(!connection.websocket_enabled);
            let controller = Controller::new(connection);
            controller.connect_lightweight().await.expect("connector");
            assert!(controller.has_integration_access().await);
            assert!(!controller.has_session_access().await);
            controller.disconnect().await;
        }
        server.verify().await;
    }

    #[test]
    fn cloud_wizard_does_not_invent_a_default_site() {
        let ui = super::WizardUi {
            theme: crate::cli::output::load_theme(Some("silkcircuit-neon")),
            enabled: false,
        };
        let err = super::select_site_internal_reference(&ui, &[]).expect_err("no site");
        assert!(err.to_string().contains("Network access"));
    }

    #[test]
    fn setup_accepts_site_manager_base_and_versioned_urls() {
        assert_eq!(
            cloud_setup_url(None).expect("default"),
            "https://api.ui.com"
        );
        for url in [
            "https://api.ui.com/",
            "https://api.ui.com/v1",
            "https://api.ui.com/v1/",
        ] {
            assert_eq!(
                cloud_setup_url(Some(url)).expect("valid base"),
                "https://api.ui.com"
            );
        }
    }

    #[test]
    fn setup_rejects_credentials_in_the_base_url_before_the_first_prompt() {
        for url in [
            "https://name:fixture-secret@api.ui.com",
            "https://api.ui.com/?key=fixture-secret",
        ] {
            let err = cloud_setup_url(Some(url)).expect_err("secret in URL");
            assert!(!err.to_string().contains("fixture-secret"));
        }
    }
}
