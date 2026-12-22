use std::path::PathBuf;

use clap::{Args, Subcommand, ValueEnum};

use super::ListArgs;

#[derive(Debug, Args)]
pub struct VpnArgs {
    #[command(subcommand)]
    pub command: VpnCommand,
}

#[derive(Debug, Subcommand)]
pub enum VpnCommand {
    /// List VPN servers, or show one
    Servers(VpnServersArgs),

    /// List site-to-site tunnels, or show one
    Tunnels(VpnTunnelsArgs),

    /// Show live IPsec tunnel status
    Status,

    /// Show VPN subsystem health
    Health,

    /// Manage site-to-site VPNs
    #[command(alias = "s2s")]
    SiteToSite(SiteToSiteVpnArgs),

    /// Manage remote-access VPN servers
    #[command(alias = "ra")]
    RemoteAccess(RemoteAccessVpnArgs),

    /// Manage VPN client profiles
    Clients(VpnClientsArgs),

    /// View and restart VPN client connections
    Connections(VpnConnectionsArgs),

    /// Manage WireGuard peers on remote-access servers
    #[command(alias = "peer")]
    Peers(VpnPeersArgs),

    /// View magic site-to-site VPN configs
    #[command(alias = "magic-site-to-site-vpn", alias = "magic-s2s")]
    MagicSiteToSite(MagicSiteToSiteVpnArgs),

    /// Manage VPN-related site settings
    Settings(VpnSettingsArgs),
}

#[derive(Debug, Args)]
pub struct VpnServersArgs {
    #[command(subcommand)]
    pub command: Option<VpnServersCommand>,

    #[command(flatten)]
    pub list: ListArgs,
}

#[derive(Debug, Subcommand)]
pub enum VpnServersCommand {
    /// List VPN servers (the default)
    #[command(alias = "ls")]
    List(ListArgs),

    /// Get full details of a VPN server
    Get {
        /// VPN server ID (UUID)
        id: String,
    },
}

#[derive(Debug, Args)]
pub struct VpnTunnelsArgs {
    #[command(subcommand)]
    pub command: Option<VpnTunnelsCommand>,

    #[command(flatten)]
    pub list: ListArgs,
}

#[derive(Debug, Subcommand)]
pub enum VpnTunnelsCommand {
    /// List site-to-site VPN tunnels (the default)
    #[command(alias = "ls")]
    List(ListArgs),

    /// Get full details of a site-to-site VPN tunnel
    Get {
        /// VPN tunnel ID (UUID)
        id: String,
    },
}

#[derive(Debug, Args)]
pub struct SiteToSiteVpnArgs {
    #[command(subcommand)]
    pub command: SiteToSiteVpnCommand,
}

#[derive(Debug, Subcommand)]
pub enum SiteToSiteVpnCommand {
    /// List site-to-site VPN records
    #[command(alias = "ls")]
    List(ListArgs),

    /// Get a site-to-site VPN record
    Get {
        /// Site-to-site VPN ID
        id: String,
    },

    /// Create a site-to-site VPN from a JSON file
    Create {
        /// JSON or JSONC file to read the request from
        #[arg(long, short = 'F')]
        from_file: PathBuf,
    },

    /// Update a site-to-site VPN from a JSON file
    Update {
        /// Site-to-site VPN ID
        id: String,

        /// JSON or JSONC file to read the request from
        #[arg(long, short = 'F')]
        from_file: PathBuf,
    },

    /// Delete a site-to-site VPN record
    Delete {
        /// Site-to-site VPN ID
        id: String,
    },
}

#[derive(Debug, Args)]
pub struct RemoteAccessVpnArgs {
    #[command(subcommand)]
    pub command: RemoteAccessVpnCommand,
}

#[derive(Debug, Subcommand)]
pub enum RemoteAccessVpnCommand {
    /// List remote-access VPN server records
    #[command(alias = "ls")]
    List(ListArgs),

    /// Get a remote-access VPN server record
    Get {
        /// Remote-access server ID
        id: String,
    },

    /// Create a remote-access VPN server from a JSON file
    Create {
        /// JSON or JSONC file to read the request from
        #[arg(long, short = 'F')]
        from_file: PathBuf,
    },

    /// Update a remote-access VPN server from a JSON file
    Update {
        /// Remote-access server ID
        id: String,

        /// JSON or JSONC file to read the request from
        #[arg(long, short = 'F')]
        from_file: PathBuf,
    },

    /// Suggest available OpenVPN ports for a remote-access server
    SuggestPort,

    /// Download an OpenVPN client configuration for a remote-access server
    DownloadConfig {
        /// Remote-access server ID
        id: String,

        /// Where to save the archive
        #[arg(long = "path")]
        path: Option<PathBuf>,
    },

    /// Delete a remote-access VPN server record
    Delete {
        /// Remote-access server ID
        id: String,
    },
}

#[derive(Debug, Args)]
pub struct VpnClientsArgs {
    #[command(subcommand)]
    pub command: VpnClientsCommand,
}

#[derive(Debug, Subcommand)]
pub enum VpnClientsCommand {
    /// List configured VPN client records
    #[command(alias = "ls")]
    List(ListArgs),

    /// Get a configured VPN client record
    Get {
        /// VPN client ID
        id: String,
    },

    /// Create a configured VPN client from a JSON file
    Create {
        /// JSON or JSONC file to read the request from
        #[arg(long, short = 'F')]
        from_file: PathBuf,
    },

    /// Update a configured VPN client from a JSON file
    Update {
        /// VPN client ID
        id: String,

        /// JSON or JSONC file to read the request from
        #[arg(long, short = 'F')]
        from_file: PathBuf,
    },

    /// Delete a configured VPN client record
    Delete {
        /// VPN client ID
        id: String,
    },
}

#[derive(Debug, Args)]
pub struct VpnConnectionsArgs {
    #[command(subcommand)]
    pub command: VpnConnectionsCommand,
}

#[derive(Debug, Subcommand)]
pub enum VpnConnectionsCommand {
    /// List VPN client connections
    #[command(alias = "ls")]
    List(ListArgs),

    /// Get a VPN client connection
    Get {
        /// Connection ID
        id: String,
    },

    /// Restart a VPN client connection
    Restart {
        /// Connection ID
        id: String,
    },
}

#[derive(Debug, Args)]
pub struct VpnPeersArgs {
    #[command(subcommand)]
    pub command: VpnPeersCommand,
}

#[derive(Debug, Subcommand)]
pub enum VpnPeersCommand {
    /// List WireGuard peers, optionally scoped to one server
    #[command(alias = "ls")]
    List {
        /// Only this remote-access server
        server_id: Option<String>,

        #[command(flatten)]
        list: ListArgs,
    },

    /// Get a WireGuard peer from a remote-access server
    Get {
        /// Remote-access server ID
        server_id: String,
        /// WireGuard peer ID
        id: String,
    },

    /// Create a WireGuard peer from a JSON file
    Create {
        /// Remote-access server ID
        server_id: String,

        /// JSON or JSONC file to read the request from
        #[arg(long, short = 'F')]
        from_file: PathBuf,
    },

    /// Update a WireGuard peer from a JSON file
    Update {
        /// Remote-access server ID
        server_id: String,
        /// WireGuard peer ID
        id: String,

        /// JSON or JSONC file to read the request from
        #[arg(long, short = 'F')]
        from_file: PathBuf,
    },

    /// Delete a WireGuard peer from a remote-access server
    Delete {
        /// Remote-access server ID
        server_id: String,
        /// WireGuard peer ID
        id: String,
    },

    /// List subnets already consumed by WireGuard peers
    #[command(alias = "existing-subnets")]
    Subnets,
}

#[derive(Debug, Args)]
pub struct MagicSiteToSiteVpnArgs {
    #[command(subcommand)]
    pub command: MagicSiteToSiteVpnCommand,
}

#[derive(Debug, Subcommand)]
pub enum MagicSiteToSiteVpnCommand {
    /// List magic site-to-site VPN configs
    #[command(alias = "ls")]
    List(ListArgs),

    /// Get a magic site-to-site VPN config
    Get {
        /// Config ID
        id: String,
    },
}

#[derive(Debug, Args)]
pub struct VpnSettingsArgs {
    #[command(subcommand)]
    pub command: VpnSettingsCommand,
}

#[derive(Debug, Subcommand)]
pub enum VpnSettingsCommand {
    /// List discovered VPN-related site settings
    #[command(alias = "ls")]
    List(ListArgs),

    /// Get a specific VPN setting
    Get {
        /// Setting to use
        #[arg(value_enum)]
        key: VpnSettingKey,
    },

    /// Turn a VPN setting on or off
    Set {
        /// Setting to use
        #[arg(value_enum)]
        key: VpnSettingKey,

        /// true or false
        #[arg(long, action = clap::ArgAction::Set)]
        enabled: bool,
    },

    /// Patch a VPN setting from a JSON file
    Patch {
        /// Setting to use
        #[arg(value_enum)]
        key: VpnSettingKey,

        /// JSON or JSONC file to read the request from
        #[arg(long, short = 'F')]
        from_file: PathBuf,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum VpnSettingKey {
    Teleport,
    MagicSiteToSiteVpn,
    Openvpn,
    PeerToPeer,
}
