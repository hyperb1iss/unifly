#[path = "wifi/ap_groups.rs"]
pub mod ap_groups;
use ap_groups::WifiApGroupsArgs;

use std::path::PathBuf;

use clap::{Args, Subcommand, ValueEnum};

use super::ListArgs;

#[derive(Debug, Args)]
pub struct WifiArgs {
    #[command(subcommand)]
    pub command: WifiCommand,
}

#[derive(Debug, Subcommand)]
pub enum WifiCommand {
    /// List WiFi broadcasts
    #[command(alias = "ls")]
    List(ListArgs),

    /// Get WiFi broadcast details
    Get {
        /// WiFi broadcast ID (UUID) or name
        id: String,
    },

    /// Manage access point groups and their membership
    ApGroups(WifiApGroupsArgs),

    /// List neighboring / rogue APs detected by your access points
    #[command(alias = "rogueap")]
    Neighbors {
        /// Only show APs seen within this many seconds
        #[arg(long)]
        within: Option<i64>,

        /// Maximum number of results to display
        #[arg(long)]
        limit: Option<usize>,

        /// Show all results (no limit)
        #[arg(long, conflicts_with = "limit")]
        all: bool,
    },

    /// List the WiFi channels your country allows, by band
    Channels,

    /// Create a WiFi broadcast
    Create {
        /// SSID name
        #[arg(long, required_unless_present = "from_file")]
        name: Option<String>,

        /// Broadcast type
        #[arg(long, default_value = "standard", value_enum)]
        broadcast_type: WifiBroadcastType,

        /// Network to associate (UUID or 'native')
        #[arg(long, required_unless_present = "from_file")]
        network: Option<String>,

        /// Security mode
        #[arg(long, default_value = "wpa2-personal", value_enum)]
        security: WifiSecurity,

        /// WPA passphrase (8-63 characters)
        #[arg(long)]
        passphrase: Option<String>,

        /// Broadcasting frequencies (2.4, 5, 6 GHz)
        #[arg(long, value_delimiter = ',')]
        frequencies: Option<Vec<f32>>,

        /// Hide SSID name
        #[arg(long)]
        hidden: bool,

        /// Enable band steering (standard type only)
        #[arg(long)]
        band_steering: bool,

        /// Enable fast roaming
        #[arg(long)]
        fast_roaming: bool,

        /// Lock the 2.4 GHz channel to 6 on broadcasting devices
        #[arg(long = "channel-2g-locked-to-6", action = clap::ArgAction::Set, conflicts_with = "from_file")]
        channel2g_locked_to6: Option<bool>,

        /// Lock the 2.4 GHz DTIM period to 3
        #[arg(long = "dtim-period-2g-locked-to-3", action = clap::ArgAction::Set, conflicts_with = "from_file")]
        dtim_period2g_locked_to3: Option<bool>,

        /// Read the request from a JSON or JSONC file
        #[arg(long, short = 'F', conflicts_with_all = ["name", "network", "broadcast_type", "security", "passphrase", "frequencies", "hidden", "band_steering", "fast_roaming"])]
        from_file: Option<PathBuf>,
    },

    /// Update a WiFi broadcast
    Update {
        /// WiFi broadcast ID (UUID)
        id: String,

        /// Show the proposed changes with secrets hidden, without writing
        #[arg(long)]
        dry_run: bool,

        /// Lock the 2.4 GHz channel to 6 on broadcasting devices
        #[arg(long = "channel-2g-locked-to-6", action = clap::ArgAction::Set, conflicts_with = "from_file")]
        channel2g_locked_to6: Option<bool>,

        /// Lock the 2.4 GHz DTIM period to 3
        #[arg(long = "dtim-period-2g-locked-to-3", action = clap::ArgAction::Set, conflicts_with = "from_file")]
        dtim_period2g_locked_to3: Option<bool>,

        /// Read the changes from a JSON or JSONC file
        #[arg(long, short = 'F', conflicts_with_all = ["name", "passphrase", "enabled", "network", "security", "frequencies", "broadcast_type"])]
        from_file: Option<PathBuf>,

        /// Network UUID or 'native'
        #[arg(long)]
        network: Option<String>,

        /// Change security mode (personal modes need a new passphrase)
        #[arg(long, value_enum)]
        security: Option<WifiSecurity>,

        /// Broadcasting bands in GHz for standard WiFi (2.4, 5, 6)
        #[arg(long, value_delimiter = ',')]
        frequencies: Option<Vec<f32>>,

        /// Change between standard and IoT-optimized WiFi
        #[arg(long, value_enum)]
        broadcast_type: Option<WifiBroadcastType>,

        /// Update SSID name
        #[arg(long)]
        name: Option<String>,

        /// Update passphrase
        #[arg(long)]
        passphrase: Option<String>,

        /// Enable or disable the SSID
        #[arg(long, action = clap::ArgAction::Set)]
        enabled: Option<bool>,
    },

    /// Delete a WiFi broadcast
    Delete {
        /// WiFi broadcast ID (UUID)
        id: String,

        /// Ask the controller to force deletion. Confirmation still applies
        #[arg(long)]
        force: bool,
    },
}

#[derive(Debug, Clone, ValueEnum)]
pub enum WifiBroadcastType {
    /// Full-featured WiFi with band steering, MLO, hotspot
    Standard,
    /// Simplified IoT-focused WiFi
    IotOptimized,
}

#[derive(Debug, Clone, ValueEnum)]
pub enum WifiSecurity {
    Open,
    Wpa2Personal,
    Wpa3Personal,
    Wpa2Wpa3Personal,
    Wpa2Enterprise,
    Wpa3Enterprise,
    Wpa2Wpa3Enterprise,
}
