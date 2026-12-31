use std::path::PathBuf;

use clap::{Args, Subcommand};

use super::ListArgs;

#[derive(Debug, Args)]
pub struct NatArgs {
    #[command(subcommand)]
    pub command: NatCommand,
}

#[derive(Debug, Subcommand)]
pub enum NatCommand {
    /// Manage NAT policies
    Policies(Box<NatPoliciesArgs>),
    /// Manage classic port forwarding rules separately from v2 NAT policies
    #[command(subcommand)]
    PortForwards(PortForwardCommand),
}

#[derive(Debug, Args)]
pub struct NatPoliciesArgs {
    #[command(subcommand)]
    pub command: NatPoliciesCommand,
}

#[derive(Debug, Subcommand)]
#[allow(clippy::large_enum_variant)]
pub enum NatPoliciesCommand {
    /// List all NAT policies
    #[command(alias = "ls")]
    List(ListArgs),

    /// Get a specific NAT policy
    Get {
        /// NAT policy ID or name
        id: String,
    },

    /// Create a NAT policy
    Create {
        /// Policy name (the display label)
        #[arg(long, required_unless_present_any = ["from_file", "description"])]
        name: Option<String>,

        /// NAT type: masquerade, source, or destination
        #[arg(long = "type", required_unless_present = "from_file")]
        nat_type: Option<String>,

        /// Network the rule is tied to, usually a WAN: where traffic enters for
        /// destination NAT, where it leaves for the others (name, network UUID,
        /// or Session ID)
        #[arg(long)]
        interface_id: Option<String>,

        /// Protocol: tcp, udp, tcp_udp, or all
        #[arg(long)]
        protocol: Option<String>,

        /// Source IP address or CIDR
        #[arg(long)]
        src_address: Option<String>,

        /// Source port
        #[arg(long)]
        src_port: Option<String>,

        /// Destination IP address or CIDR
        #[arg(long)]
        dst_address: Option<String>,

        /// Destination port
        #[arg(long)]
        dst_port: Option<String>,

        /// Translated (rewritten) IP address
        #[arg(long)]
        translated_address: Option<String>,

        /// Translated (rewritten) port
        #[arg(long)]
        translated_port: Option<String>,

        /// Enable the policy (default: true)
        #[arg(long, default_value = "true", action = clap::ArgAction::Set)]
        enabled: bool,

        /// Another name for --name: a rule has one label
        #[arg(long, conflicts_with = "name")]
        description: Option<String>,

        /// Read the request from a JSON or JSONC file
        #[arg(long, short = 'F', conflicts_with_all = ["name", "nat_type", "interface_id", "protocol", "src_address", "src_port", "dst_address", "dst_port", "translated_address", "translated_port", "enabled", "description"])]
        from_file: Option<PathBuf>,
    },

    /// Update a NAT policy
    Update {
        /// NAT policy ID
        id: String,

        /// Policy name (the display label; mutually exclusive with --description)
        #[arg(long, conflicts_with = "description")]
        name: Option<String>,

        /// NAT type: masquerade, source, or destination
        #[arg(long = "type")]
        nat_type: Option<String>,

        /// Network the rule is tied to, usually a WAN: where traffic enters for
        /// destination NAT, where it leaves for the others (name, network UUID,
        /// or Session ID)
        #[arg(long)]
        interface_id: Option<String>,

        /// Protocol: tcp, udp, tcp_udp, or all
        #[arg(long)]
        protocol: Option<String>,

        /// Source IP address or CIDR
        #[arg(long)]
        src_address: Option<String>,

        /// Source port
        #[arg(long)]
        src_port: Option<String>,

        /// Destination IP address or CIDR
        #[arg(long)]
        dst_address: Option<String>,

        /// Destination port
        #[arg(long)]
        dst_port: Option<String>,

        /// Translated (rewritten) IP address
        #[arg(long)]
        translated_address: Option<String>,

        /// Translated (rewritten) port
        #[arg(long)]
        translated_port: Option<String>,

        /// Enable or disable the policy
        #[arg(long, action = clap::ArgAction::Set)]
        enabled: Option<bool>,

        /// Policy description (the display label; mutually exclusive with --name)
        #[arg(long, conflicts_with = "name")]
        description: Option<String>,

        /// Load full payload from JSON/JSONC file
        #[arg(long, short = 'F', conflicts_with_all = &[
            "name", "nat_type", "interface_id", "protocol",
            "src_address", "src_port", "dst_address", "dst_port",
            "translated_address", "translated_port", "enabled", "description",
        ])]
        from_file: Option<PathBuf>,
    },

    /// Delete a NAT policy
    Delete {
        /// NAT policy ID
        id: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum PortForwardCommand {
    /// List classic port forwarding rules
    #[command(alias = "ls")]
    List(ListArgs),
    /// Get a rule by ID or name
    Get { id: String },
    /// Create a single-port IPv4 forward
    ///
    /// Provide name, enabled, proto (tcp, udp, tcp_udp), pfwd_interface (wan or
    /// wan2), dst_port, fwd and fwd_port. Ports are strings. Optional fields are
    /// src (IPv4 address or CIDR) and log. Omitting src allows any source.
    Create {
        /// Read the rule from a JSON or JSONC file
        #[arg(long, short = 'F')]
        from_file: PathBuf,
    },
    /// Update only the supplied fields on a rule
    Update {
        /// Port forward ID
        id: String,
        /// Read changes from a JSON or JSONC file using create fields
        #[arg(long, short = 'F', required_unless_present_any = ["enable", "disable"], conflicts_with_all = ["enable", "disable"])]
        from_file: Option<PathBuf>,
        /// Enable the rule
        #[arg(long, conflicts_with = "disable")]
        enable: bool,
        /// Disable the rule
        #[arg(long)]
        disable: bool,
    },
    /// Delete a port forwarding rule
    Delete {
        /// Port forward ID
        id: String,
    },
}
