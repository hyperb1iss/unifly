use std::net::Ipv4Addr;
use std::num::NonZeroU16;
use std::path::PathBuf;

use clap::{Args, Subcommand, ValueEnum};
use secrecy::SecretString;
use serde::{Deserialize, Serialize};

#[derive(Debug, Args)]
pub struct SettingsArgs {
    #[command(subcommand)]
    pub command: SettingsCommand,
}

#[derive(Debug, Subcommand)]
pub enum SettingsCommand {
    /// List all site setting sections
    #[command(alias = "ls")]
    List {
        /// Include credential fields in JSON/YAML output
        #[arg(long)]
        with_secrets: bool,
    },

    /// Get a specific setting section by key
    Get {
        /// Setting section key (e.g. "ips", "dpi", "usg", "radio_ai")
        key: String,

        /// Show credential fields instead of hiding them
        #[arg(long)]
        with_secrets: bool,
    },

    /// Update a setting section and check the saved fields.
    ///
    /// Exits 1 if the controller returns different values or the check fails.
    /// Some changes may have applied. The check skips credential fields.
    Set(SettingsSetArgs),

    /// Configure encrypted DNS (DNS Shield)
    #[command(subcommand, alias = "doh")]
    DnsShield(SettingAction<DnsShieldPatch>),

    /// Configure intrusion detection, prevention, and honeypots
    #[command(subcommand)]
    Ips(SettingAction<IpsPatch>),

    /// Manage IPS exclusions and signature suppressions
    #[command(subcommand)]
    IpsSuppression(SettingAction<SuppressionPatch>),

    /// Allow or block traffic by country
    #[command(subcommand, alias = "usg-geo")]
    Geo(SettingAction<GeoPatch>),

    /// Select networks and services for mDNS reflection
    #[command(subcommand)]
    Mdns(SettingAction<MdnsPatch>),

    /// Send logs to the controller or a remote syslog collector
    #[command(subcommand, alias = "rsyslogd")]
    Syslog(SettingAction<SyslogPatch>),

    /// Configure NetFlow and IPFIX export
    #[command(subcommand)]
    Netflow(SettingAction<NetflowPatch>),

    /// Export all settings as JSON.
    /// Credential fields are left out unless `--with-secrets`
    /// is given.
    Export {
        /// Include credential fields in the export
        #[arg(long)]
        with_secrets: bool,
    },
}

#[derive(Debug, Args)]
pub struct SettingsSetArgs {
    /// Setting section key (e.g. "dpi", "ips", "usg")
    pub key: String,

    /// Field name within the section
    #[arg(required_unless_present = "data", requires = "value")]
    pub field: Option<String>,

    /// Value: true, false, null, a number, or text
    #[arg(requires = "field")]
    pub value: Option<String>,

    /// Merge a JSON object into the section
    #[arg(long, conflicts_with_all = ["field", "value"])]
    pub data: Option<String>,

    /// Write the update even if it removes stored credential fields
    #[arg(long)]
    pub allow_secret_removal: bool,
}

#[derive(Debug, Subcommand)]
pub enum SettingAction<T: Args> {
    /// Show the saved section without credentials
    Get,

    /// Update and verify selected fields. Supplied lists replace existing lists.
    Set {
        #[command(flatten)]
        fields: T,

        /// JSON or JSONC patch using the controller's field names. Use [] to clear a list.
        #[arg(short = 'F', long)]
        from_file: Option<PathBuf>,
    },
}

#[derive(Debug, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DnsShieldPatch {
    /// Custom mode takes custom_servers from a file (server_name, sdns_stamp, enabled)
    #[arg(long, value_enum, conflicts_with = "from_file")]
    pub state: Option<DnsShieldState>,

    /// Resolver names from the controller's catalog
    #[arg(long = "server", value_delimiter = ',', conflicts_with = "from_file")]
    pub server_names: Option<Vec<String>>,

    #[arg(skip)]
    pub custom_servers: Option<Vec<CustomResolver>>,

    /// Allow an empty custom_servers list in the file to remove saved resolver stamps
    #[arg(long, requires = "from_file", conflicts_with_all = ["state", "server_names"])]
    #[serde(skip)]
    pub allow_secret_removal: bool,
}

#[derive(Debug, ValueEnum, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DnsShieldState {
    Off,
    Auto,
    Manual,
    Custom,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomResolver {
    pub server_name: String,
    #[serde(skip_serializing)]
    pub sdns_stamp: SecretString,
    pub enabled: bool,
}

impl std::fmt::Debug for CustomResolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CustomResolver")
            .field("server_name", &self.server_name)
            .field("sdns_stamp", &self.sdns_stamp)
            .field("enabled", &self.enabled)
            .finish()
    }
}

#[derive(Debug, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IpsPatch {
    /// Detect (ids), detect and block (ips), or disable inspection
    #[arg(long = "mode", value_enum, conflicts_with = "from_file")]
    pub ips_mode: Option<InspectionMode>,

    /// Signature categories, such as emerging-dns,emerging-malware
    #[arg(long = "category", value_delimiter = ',', conflicts_with = "from_file")]
    pub enabled_categories: Option<Vec<String>>,

    /// Session network IDs to inspect
    #[arg(long = "network", value_delimiter = ',', conflicts_with = "from_file")]
    pub enabled_networks: Option<Vec<String>>,

    /// Replace honeypots. Repeat once per network with an unused IPv4 address outside DHCP.
    #[arg(long, value_name = "NETWORK_ID=IP", conflicts_with = "from_file")]
    pub honeypot: Option<Vec<Honeypot>>,

    /// Enable or disable configured honeypots
    #[arg(long, conflicts_with = "from_file")]
    pub honeypot_enabled: Option<bool>,
}

#[derive(Debug, ValueEnum, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InspectionMode {
    Disabled,
    Ids,
    Ips,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Honeypot {
    pub network_id: String,
    pub ip_address: Ipv4Addr,
}

impl std::str::FromStr for Honeypot {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let (network, ip) = value.split_once('=').ok_or("expected NETWORK_ID=IP")?;
        Ok(Self {
            network_id: network.to_owned(),
            ip_address: ip.parse().map_err(|_| "expected an IPv4 address")?,
        })
    }
}

#[derive(Debug, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SuppressionPatch {
    /// Replace exclusions. Use src, dest or both with ip, subnet or network.
    /// To replace signature suppressions supply alerts in a file.
    #[arg(
        long = "allow",
        value_name = "DIRECTION:MODE:VALUE",
        conflicts_with = "from_file"
    )]
    pub whitelist: Option<Vec<IpsExclusion>>,

    #[arg(skip)]
    pub alerts: Option<Vec<SignatureSuppression>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IpsExclusion {
    pub direction: String,
    pub mode: String,
    pub value: String,
}

impl std::str::FromStr for IpsExclusion {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let (direction, rest) = value
            .split_once(':')
            .ok_or("expected DIRECTION:MODE:VALUE")?;
        let (mode, value) = rest
            .split_once(':')
            .ok_or("expected DIRECTION:MODE:VALUE")?;
        Ok(Self {
            direction: direction.into(),
            mode: mode.into(),
            value: value.into(),
        })
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignatureSuppression {
    pub id: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gid: Option<u32>,
    pub signature: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tracking: Option<Vec<IpsExclusion>>,
}

#[derive(Debug, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeoPatch {
    #[command(flatten)]
    pub ip_filtering: CountryFilter,
}

#[derive(Debug, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CountryFilter {
    /// Apply the country restrictions
    #[arg(long, conflicts_with = "from_file")]
    pub enabled: Option<bool>,

    /// Allow only the selected countries, or block them
    #[arg(long, value_parser = ["allow", "block"], conflicts_with = "from_file")]
    pub action: Option<String>,

    /// Traffic direction relative to this site
    #[arg(long = "direction", value_parser = ["ingress", "egress", "both"], conflicts_with = "from_file")]
    pub traffic_direction: Option<String>,

    /// Comma-separated two-letter country codes (e.g. CA,GB)
    #[arg(long, conflicts_with = "from_file")]
    pub countries: Option<String>,
}

#[derive(Debug, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MdnsPatch {
    /// Which networks participate in mDNS reflection
    #[arg(long, value_parser = ["all", "some", "none"], conflicts_with = "from_file")]
    pub enabled_for: Option<String>,

    /// Session network IDs for --enabled-for some
    #[arg(long = "network", value_delimiter = ',', conflicts_with = "from_file")]
    pub enabled_for_network_ids: Option<Vec<String>>,

    /// Reflect all services or select specific services
    #[arg(long, value_parser = ["all", "custom"], conflicts_with = "from_file")]
    pub mode: Option<String>,

    /// Predefined service codes such as apple_airPlay
    #[arg(long = "service", value_delimiter = ',', conflicts_with = "from_file")]
    pub predefined_services: Option<Vec<MdnsService>>,

    #[arg(skip)]
    pub custom_services: Option<Vec<CustomService>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MdnsService {
    pub code: String,
}

impl From<String> for MdnsService {
    fn from(code: String) -> Self {
        Self { code }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomService {
    pub name: String,
    pub address: String,
}

#[derive(Debug, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SyslogPatch {
    /// Enable logging
    #[arg(long, conflicts_with = "from_file")]
    pub enabled: Option<bool>,

    /// Log to this controller (true) or a remote server (false)
    #[arg(long, conflicts_with = "from_file")]
    pub this_controller: Option<bool>,

    /// Remote collector IPv4 address
    #[arg(long, conflicts_with = "from_file")]
    pub ip: Option<Ipv4Addr>,

    /// Remote collector port
    #[arg(long, conflicts_with = "from_file")]
    pub port: Option<String>,

    /// Include all log categories
    #[arg(long, conflicts_with = "from_file")]
    pub log_all_contents: Option<bool>,
}

#[derive(Debug, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetflowPatch {
    /// Enable flow export
    #[arg(long, conflicts_with = "from_file")]
    pub enabled: Option<bool>,

    /// Collector hostname or IP address
    #[arg(long, conflicts_with = "from_file")]
    pub server: Option<String>,

    /// Collector port (1024 to 65535)
    #[arg(long, conflicts_with = "from_file")]
    pub port: Option<NonZeroU16>,

    /// NetFlow version 5 or 9, or 10 for IPFIX
    #[arg(long = "flow-version", conflicts_with = "from_file")]
    #[serde(rename = "version")]
    pub flow_version: Option<u8>,

    /// Session network IDs to monitor
    #[arg(long = "network", value_delimiter = ',', conflicts_with = "from_file")]
    pub network_ids: Option<Vec<String>>,

    /// Packet sampling method
    #[arg(long, value_parser = ["hash", "random", "deterministic", "off"], conflicts_with = "from_file")]
    pub sampling_mode: Option<String>,

    /// Sample one packet in this many (2 to 16383)
    #[arg(long, conflicts_with = "from_file")]
    pub sampling_rate: Option<u16>,
}
