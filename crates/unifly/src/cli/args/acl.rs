use std::path::PathBuf;

use clap::{Args, Subcommand, ValueEnum};
use uuid::Uuid;

use super::ListArgs;

#[derive(Debug, Args)]
pub struct AclArgs {
    #[command(subcommand)]
    pub command: AclCommand,
}

#[derive(Debug, Subcommand)]
pub enum AclCommand {
    /// List ACL rules
    #[command(alias = "ls")]
    List(ListArgs),

    /// Get an ACL rule
    Get {
        /// ACL rule ID (UUID) or name
        id: String,
    },

    /// Create an ACL rule
    ///
    /// An IPv4 rule with no filters matches all IPv4 traffic. Each omitted
    /// endpoint matches any address on that side. Preview with --dry-run.
    Create(AclCreateArgs),

    /// Update an ACL rule
    ///
    /// A port flag keeps the address selector. A PORTS endpoint in a file
    /// replaces that selector. Preview the merged rule with --dry-run -o json.
    Update(AclUpdateArgs),

    /// Delete an ACL rule
    Delete {
        /// ACL rule ID (UUID)
        id: String,
    },

    /// Get or set ACL rule ordering
    Reorder {
        /// Get current ordering
        #[arg(long, conflicts_with = "set")]
        get: bool,

        /// Set ordering from comma-separated rule IDs
        #[arg(long, value_delimiter = ',')]
        set: Option<Vec<String>>,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum AclRuleType {
    /// IPv4 with optional port and protocol filters
    Ipv4,
    /// MAC address-based ACL rule
    Mac,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum AclAction {
    Allow,
    Block,
}

#[derive(Debug, Args)]
pub struct AclCreateArgs {
    /// Rule name
    #[arg(long, required_unless_present = "from_file")]
    pub name: Option<String>,

    /// Rule type
    #[arg(long, required_unless_present = "from_file", value_enum)]
    pub rule_type: Option<AclRuleType>,

    /// Rule action
    #[arg(long, required_unless_present = "from_file", value_enum)]
    pub action: Option<AclAction>,

    #[command(flatten)]
    pub scope: AclScope,

    /// Load a Network ACL create body from JSON
    #[arg(long, short = 'F', conflicts_with_all = ["name", "rule_type", "action", "acl_scope"])]
    pub from_file: Option<PathBuf>,

    /// Show the exact request without writing
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Debug, Args)]
pub struct AclUpdateArgs {
    /// ACL rule ID (UUID)
    pub id: Uuid,

    /// Rule name
    #[arg(long)]
    pub name: Option<String>,

    /// Rule action
    #[arg(long, value_enum)]
    pub action: Option<AclAction>,

    /// Enable or disable the rule
    #[arg(long, action = clap::ArgAction::Set)]
    pub enabled: Option<bool>,

    #[command(flatten)]
    pub scope: AclScope,

    /// Load changes from JSON, keeping unspecified fields
    #[arg(long, short = 'F', conflicts_with_all = ["name", "action", "enabled", "acl_scope"])]
    pub from_file: Option<PathBuf>,

    /// Fetch the rule and preview the replacement without writing
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Debug, Args)]
#[group(id = "acl_scope", multiple = true)]
pub struct AclScope {
    /// Restrict enforcement to switch device UUIDs (comma-separated)
    #[arg(long, value_delimiter = ',')]
    pub device: Option<Vec<Uuid>>,

    /// IPv4 protocols (TCP, UDP or both)
    #[arg(long, value_delimiter = ',', value_parser = ["TCP", "UDP"], ignore_case = true)]
    pub protocol: Option<Vec<String>>,

    /// Source network UUIDs (IPv4)
    #[arg(long, value_delimiter = ',', conflicts_with = "source_ip")]
    pub source_network: Option<Vec<Uuid>>,

    /// Destination network UUIDs (IPv4)
    #[arg(long, value_delimiter = ',', conflicts_with = "destination_ip")]
    pub destination_network: Option<Vec<Uuid>>,

    /// Source IPv4 addresses or CIDR subnets
    #[arg(long, value_delimiter = ',')]
    pub source_ip: Option<Vec<String>>,

    /// Destination IPv4 addresses or CIDR subnets
    #[arg(long, value_delimiter = ',')]
    pub destination_ip: Option<Vec<String>>,

    /// Source ports (comma-separated, 1 to 65535)
    #[arg(long, value_delimiter = ',')]
    pub source_port: Option<Vec<u16>>,

    /// Destination ports (comma-separated, 1 to 65535)
    #[arg(long, value_delimiter = ',')]
    pub destination_port: Option<Vec<u16>>,

    /// Network UUID (required for MAC rules)
    #[arg(long, conflicts_with_all = ["source_ip", "destination_ip", "protocol", "source_port", "destination_port", "source_network", "destination_network"])]
    pub network: Option<Uuid>,

    /// Source MAC addresses
    #[arg(long, value_delimiter = ',', conflicts_with_all = ["source_ip", "source_network", "source_port"])]
    pub source_mac: Option<Vec<String>>,

    /// Destination MAC addresses
    #[arg(long, value_delimiter = ',', conflicts_with_all = ["destination_ip", "destination_network", "destination_port"])]
    pub destination_mac: Option<Vec<String>>,
}
