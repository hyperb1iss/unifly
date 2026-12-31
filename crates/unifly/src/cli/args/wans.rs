use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use super::ListArgs;
use clap::{Args, Subcommand, ValueEnum};

#[derive(Debug, Args)]
pub struct WansArgs {
    #[command(subcommand)]
    pub command: WansCommand,
}

#[derive(Debug, Subcommand)]
pub enum WansCommand {
    /// List WAN interfaces and their current addresses
    #[command(alias = "ls")]
    List(ListArgs),
    /// Show one WAN by name, Integration UUID or Session ID
    Get { id: String },
    /// Change WAN DNS or IPv6 settings
    Update(WanChanges),
    /// Manage static routes
    #[command(subcommand)]
    Routes(RouteCommand),
    /// Manage dynamic DNS providers
    #[command(subcommand)]
    Ddns(DdnsCommand),
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum WanIpv6Mode {
    Disabled,
    Dhcpv6,
    Slaac,
    Static,
}

#[derive(Debug, Args)]
pub struct WanChanges {
    /// WAN name, Integration UUID or Session ID
    pub id: String,
    /// Replace IPv4 DNS with one or two comma-separated servers
    #[arg(long, value_delimiter = ',', conflicts_with = "auto_dns")]
    pub dns: Option<Vec<Ipv4Addr>>,
    /// Restore automatic IPv4 DNS
    #[arg(long)]
    pub auto_dns: bool,
    /// Replace IPv6 DNS with one or two comma-separated servers
    #[arg(long, value_delimiter = ',', conflicts_with = "auto_dns_v6")]
    pub dns_v6: Option<Vec<Ipv6Addr>>,
    /// Restore automatic IPv6 DNS
    #[arg(long)]
    pub auto_dns_v6: bool,
    /// Set IPv6 mode. Static requires address, prefix and gateway
    #[arg(long)]
    pub ipv6: Option<WanIpv6Mode>,
    /// Static IPv6 address
    #[arg(long, required_if_eq("ipv6", "static"))]
    pub ipv6_address: Option<Ipv6Addr>,
    /// Static IPv6 prefix length
    #[arg(long, required_if_eq("ipv6","static"),value_parser = clap::value_parser!(u8).range(0..=128))]
    pub ipv6_prefix: Option<u8>,
    /// Static IPv6 gateway
    #[arg(long, required_if_eq("ipv6", "static"))]
    pub ipv6_gateway: Option<Ipv6Addr>,
    /// Request prefix delegation over DHCPv6 or SLAAC (0 selects automatic size)
    #[arg(long, value_parser = clap::value_parser!(u8).range(0..=64))]
    pub pd_size: Option<u8>,
}

#[derive(Debug, Subcommand)]
pub enum RouteCommand {
    /// List static routes
    #[command(alias = "ls")]
    List(ListArgs),
    /// Show a route by ID or name
    Get { id: String },
    /// Create a route with a name, destination and one target
    Create(RouteFields),
    /// Patch a route by ID
    Update {
        id: String,
        #[command(flatten)]
        fields: RouteFields,
    },
    /// Delete a route by ID
    Delete { id: String },
}

#[derive(Debug, Args)]
pub struct RouteFields {
    /// Route name
    #[arg(long)]
    pub name: Option<String>,
    /// IPv4 or IPv6 network in CIDR notation
    #[arg(long)]
    pub destination: Option<String>,
    /// Forward to a gateway IP address
    #[arg(long, conflicts_with_all=["interface","blackhole"])]
    pub next_hop: Option<IpAddr>,
    /// Forward over a network (Session network ID)
    #[arg(long, conflicts_with = "blackhole")]
    pub interface: Option<String>,
    /// Drop traffic to the destination
    #[arg(long)]
    pub blackhole: bool,
    /// Administrative distance (defaults to 1 on create)
    #[arg(long,value_parser=clap::value_parser!(u8).range(1..))]
    pub distance: Option<u8>,
    /// Enable or disable the route (enabled by default on create)
    #[arg(long,action=clap::ArgAction::Set)]
    pub enabled: Option<bool>,
}

#[derive(Debug, Subcommand)]
pub enum DdnsCommand {
    /// List dynamic DNS records without credentials
    #[command(alias = "ls")]
    List(ListArgs),
    /// Show a record by ID or hostname
    Get { id: String },
    /// Register a hostname with a provider. Supply all five fields
    Create(DdnsFields),
    /// Patch a record by ID, preserving omitted credentials
    Update {
        id: String,
        #[command(flatten)]
        fields: DdnsFields,
    },
    /// Delete a record by ID
    Delete { id: String },
}

#[derive(Debug, Args)]
pub struct DdnsFields {
    /// Provider identifier, e.g. noip or dyndns
    #[arg(long)]
    pub service: Option<String>,
    /// Hostname to publish
    #[arg(long)]
    pub hostname: Option<String>,
    /// WAN interface, e.g. wan or wan2
    #[arg(long)]
    pub interface: Option<String>,
    /// Name of the environment variable holding the provider login
    #[arg(long)]
    pub login_env: Option<String>,
    /// Name of the environment variable holding the provider password or token
    #[arg(long)]
    pub password_env: Option<String>,
}
