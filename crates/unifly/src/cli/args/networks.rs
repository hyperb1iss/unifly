use std::path::PathBuf;

use clap::{Args, Subcommand, ValueEnum};

use super::ListArgs;

#[derive(Debug, Args)]
pub struct NetworksArgs {
    #[command(subcommand)]
    pub command: NetworksCommand,
}

#[derive(Debug, Subcommand)]
pub enum NetworksCommand {
    /// List all networks
    #[command(alias = "ls")]
    List(ListArgs),

    /// Get network details
    Get {
        /// Network ID (UUID) or name
        id: String,
    },

    /// Create a new network
    Create {
        /// Network name
        #[arg(long, required_unless_present = "from_file")]
        name: Option<String>,

        /// Management type: gateway, switch, or unmanaged
        #[arg(long, required_unless_present = "from_file", value_enum)]
        management: Option<NetworkManagement>,

        /// L3 switch Integration device UUID (required for switch management)
        #[arg(long)]
        device_id: Option<String>,

        /// VLAN ID (1-4009)
        #[arg(long, value_parser = clap::value_parser!(u16).range(1..=4009))]
        vlan: Option<u16>,

        /// Enable the network (default: true)
        #[arg(long, default_value = "true", action = clap::ArgAction::Set)]
        enabled: bool,

        /// IPv4 host address with prefix (e.g., 192.168.1.1/24)
        #[arg(long)]
        ipv4_host: Option<String>,

        /// Enable DHCP server
        #[arg(long)]
        dhcp: bool,

        /// DHCP range start
        #[arg(long)]
        dhcp_start: Option<String>,

        /// DHCP range end
        #[arg(long)]
        dhcp_stop: Option<String>,

        /// DHCP lease time in seconds
        #[arg(long)]
        dhcp_lease: Option<u32>,

        /// DNS server override (can be repeated)
        #[arg(long = "dns")]
        dns_servers: Option<Vec<String>>,

        /// Firewall zone ID to assign
        #[arg(long)]
        zone: Option<String>,

        /// Enable network isolation
        #[arg(long)]
        isolated: bool,

        /// Enable internet access (gateway managed only)
        #[arg(long, default_value = "true", action = clap::ArgAction::Set)]
        internet: bool,

        /// Read the request from a JSON or JSONC file
        #[arg(long, short = 'F', conflicts_with_all = ["name", "management", "device_id", "vlan", "enabled", "ipv4_host", "dhcp", "dhcp_start", "dhcp_stop", "dhcp_lease", "dns_servers", "zone", "isolated", "internet"])]
        from_file: Option<PathBuf>,
    },

    /// Update an existing network
    Update {
        /// Network ID (UUID) or name
        id: String,

        /// Read the changes from a JSON or JSONC file
        #[arg(long, short = 'F', conflicts_with_all = &["name", "enabled", "vlan", "ipv6", "ipv6_wan"])]
        from_file: Option<PathBuf>,

        /// Network name
        #[arg(long)]
        name: Option<String>,

        /// Enable/disable the network
        #[arg(long, action = clap::ArgAction::Set)]
        enabled: Option<bool>,

        /// VLAN ID (1-4009)
        #[arg(long, value_parser = clap::value_parser!(u16).range(1..=4009))]
        vlan: Option<u16>,

        /// Enable delegated IPv6 with SLAAC or remove all IPv6 settings
        #[arg(long, action = clap::ArgAction::Set)]
        ipv6: Option<bool>,

        /// Choose the WAN for new IPv6 delegation (UUID from unifly wans list)
        #[arg(long, requires = "ipv6", value_name = "UUID")]
        ipv6_wan: Option<String>,
    },

    /// Delete a network
    Delete {
        /// Network ID (UUID) or name
        id: String,

        /// Force delete even if referenced
        #[arg(long)]
        force: bool,
    },

    /// Show network cross-references (what uses this network)
    Refs {
        /// Network ID (UUID) or name
        id: String,
    },
}

#[derive(Debug, Clone, ValueEnum)]
pub enum NetworkManagement {
    /// Gateway-managed network (full IP/DHCP/NAT)
    Gateway,
    /// Switch-managed (L3 switch) network
    Switch,
    /// Unmanaged (VLAN only, no IP management)
    Unmanaged,
}
