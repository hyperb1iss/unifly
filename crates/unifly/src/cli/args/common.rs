use clap::{Args, ValueEnum};

use super::ListFilter;

/// Help heading that keeps a command's own options apart from the shared ones.
const GLOBAL_OPTIONS: &str = "Global options";

/// Controller URL, site, auth, and output options shared by all commands.
#[derive(Debug, Args)]
#[allow(clippy::struct_excessive_bools)]
pub struct GlobalOpts {
    /// Controller profile to use
    #[arg(long, short = 'p', env = "UNIFI_PROFILE", global = true, help_heading = GLOBAL_OPTIONS)]
    pub profile: Option<String>,

    /// Controller URL (overrides profile)
    #[arg(long, short = 'c', env = "UNIFI_URL", global = true, help_heading = GLOBAL_OPTIONS)]
    pub controller: Option<String>,

    /// Site name or UUID
    #[arg(long, short = 's', env = "UNIFI_SITE", global = true, help_heading = GLOBAL_OPTIONS)]
    pub site: Option<String>,

    /// API key: a local controller key, or a Site Manager key for cloud commands
    #[arg(long, env = "UNIFI_API_KEY", global = true, help_heading = GLOBAL_OPTIONS, hide_env_values = true)]
    pub api_key: Option<String>,

    /// Console ID, for reaching a controller through Site Manager
    #[arg(long, env = "UNIFI_HOST_ID", global = true, help_heading = GLOBAL_OPTIONS)]
    pub host_id: Option<String>,

    /// Output format
    #[arg(
        long,
        short = 'o',
        env = "UNIFI_OUTPUT",
        default_value = "table",
        global = true, help_heading = GLOBAL_OPTIONS
    )]
    pub output: OutputFormat,

    /// When to use color output
    #[arg(long, default_value = "auto", global = true, help_heading = GLOBAL_OPTIONS)]
    pub color: ColorMode,

    /// Color theme (e.g., nord, dracula, silkcircuit-neon)
    #[arg(long, env = "UNIFLY_THEME", global = true, help_heading = GLOBAL_OPTIONS)]
    pub theme: Option<String>,

    /// Increase verbosity (-v, -vv, -vvv)
    #[arg(long, short = 'v', action = clap::ArgAction::Count, global = true, help_heading = GLOBAL_OPTIONS)]
    pub verbose: u8,

    /// Suppress non-error output
    #[arg(long, short = 'q', global = true, help_heading = GLOBAL_OPTIONS)]
    pub quiet: bool,

    /// Skip confirmation prompts
    #[arg(long, short = 'y', global = true, help_heading = GLOBAL_OPTIONS)]
    pub yes: bool,

    /// One-time code for a login with MFA (the variable stays out of shell history)
    #[arg(long, env = "UNIFI_TOTP", global = true, help_heading = GLOBAL_OPTIONS, hide_env_values = true)]
    pub totp: Option<String>,

    /// Log in fresh instead of reusing the cached session
    #[arg(long, global = true, help_heading = GLOBAL_OPTIONS)]
    pub no_cache: bool,

    /// Hide SSIDs, MACs, public IPs, and the names listed under [demo] in the TUI
    #[arg(
        long,
        env = "UNIFI_DEMO",
        global = true, help_heading = GLOBAL_OPTIONS,
        value_parser = clap::builder::BoolishValueParser::new()
    )]
    pub demo: bool,

    /// Use the synthetic offline demo fleet instead of a controller (TUI and read-only commands)
    #[arg(
        long,
        env = "UNIFI_DEMO_FLEET",
        global = true, help_heading = GLOBAL_OPTIONS,
        value_parser = clap::builder::BoolishValueParser::new()
    )]
    pub demo_fleet: bool,

    /// Demo fleet seed; the same seed replays the same fleet
    #[arg(long, env = "UNIFI_DEMO_SEED", global = true, help_heading = GLOBAL_OPTIONS, value_name = "SEED")]
    pub demo_seed: Option<u64>,

    /// Accept self-signed TLS certificates (--insecure=false forces verification)
    #[arg(
        long,
        short = 'k',
        env = "UNIFI_INSECURE",
        global = true, help_heading = GLOBAL_OPTIONS,
        num_args = 0..=1,
        default_missing_value = "true",
        require_equals = true,
        value_name = "BOOL",
        value_parser = clap::builder::BoolishValueParser::new()
    )]
    pub insecure: Option<bool>,

    /// Request timeout in seconds (default 30, profiles may override)
    #[arg(long, env = "UNIFI_TIMEOUT", global = true, help_heading = GLOBAL_OPTIONS)]
    pub timeout: Option<u64>,

    /// Turn off TUI animations (also NO_EFFECTS=1)
    #[arg(long, global = true, help_heading = GLOBAL_OPTIONS)]
    pub no_effects: bool,
}

#[derive(Debug, Clone, ValueEnum)]
pub enum OutputFormat {
    /// Pretty table (default, interactive)
    Table,
    /// Pretty-printed JSON
    Json,
    /// Compact single-line JSON
    JsonCompact,
    /// YAML
    Yaml,
    /// Plain text, one value per line (scripting)
    Plain,
}

#[derive(Debug, Clone, ValueEnum)]
pub enum ColorMode {
    /// Auto-detect (color if terminal is interactive)
    Auto,
    /// Always emit color codes
    Always,
    /// Never emit color codes
    Never,
}

/// Shared pagination and filtering arguments for list commands.
#[derive(Debug, Args)]
pub struct ListArgs {
    /// Maximum number of results
    #[arg(long, short = 'l', default_value = "25")]
    pub limit: u32,

    /// Skip this many results
    #[arg(long, default_value = "0")]
    pub offset: u32,

    /// Show all results, ignoring --limit
    #[arg(long, short = 'a')]
    pub all: bool,

    /// Filter expression, evaluated locally on the JSON fields.
    /// Examples: "name.eq('MyNetwork')", "state.in('Online','Offline')"
    #[arg(long, short = 'f', value_parser = ListFilter::parse)]
    pub filter: Option<ListFilter>,
}

/// Arguments for the `tui` subcommand (real-time terminal dashboard).
#[cfg(feature = "tui")]
#[derive(Debug, Args)]
pub struct TuiArgs {
    /// Log file path
    #[arg(long, default_value_os_t = default_tui_log_path())]
    pub log_file: std::path::PathBuf,
}

#[cfg(feature = "tui")]
fn default_tui_log_path() -> std::path::PathBuf {
    std::env::temp_dir().join("unifly-tui.log")
}

/// Shell to generate completions for.
#[derive(Debug, Args)]
pub struct CompletionsArgs {
    /// Shell to write the script for
    pub shell: clap_complete::Shell,
}
