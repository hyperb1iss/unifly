use std::path::PathBuf;

use clap::{Args, Subcommand, ValueEnum};

use super::{ListArgs, PoeArg};

#[derive(Debug, Subcommand)]
pub enum RadioCommand {
    /// Inspect configured channels, widths and transmit power
    Get {
        /// Device name, ID, IP, or MAC address
        device: String,
        /// Restrict output to one band in GHz
        #[arg(long, value_parser = ["2.4", "5", "6"])]
        band: Option<String>,
    },
    /// Tune one radio band. Clients may briefly disconnect.
    Set {
        /// Device name, ID, IP, or MAC address
        device: String,
        /// Band in GHz
        #[arg(long, required_unless_present="from_file", value_parser = ["2.4", "5", "6"])]
        band: Option<String>,
        /// Channel number or auto
        #[arg(long)]
        channel: Option<String>,
        /// Channel width in MHz
        #[arg(long, visible_alias = "channel-width")]
        width: Option<u16>,
        /// Transmit power (auto, low, medium, high, or an integer in dBm)
        #[arg(long, visible_alias = "tx-power")]
        power: Option<String>,
        /// Supply band and changes (channel, width, power) in JSON or JSONC
        #[arg(long, short='F', conflicts_with_all=["band","channel","width","power"])]
        from_file: Option<PathBuf>,
    },
}

#[derive(Debug, Subcommand)]
pub enum PortProfileCommand {
    /// List reusable switch port profiles
    #[command(alias = "ls")]
    List(ListArgs),
    /// Show a port profile
    Get {
        /// Profile ID or name
        id: String,
    },
    /// Create a reusable port profile
    Create(PortProfileFields),
    /// Change a port profile and the ports that use it
    Update {
        /// Profile ID or name
        id: String,
        #[command(flatten)]
        fields: PortProfileFields,
    },
    /// Delete a port profile
    Delete {
        /// Profile ID or name
        id: String,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ProfileMode {
    /// Block all tagged VLANs
    Access,
    /// Allow all tagged VLANs unless --tagged-vlans narrows the list
    Trunk,
}

#[derive(Debug, Args)]
pub struct PortProfileFields {
    /// Profile name (required on create)
    #[arg(long)]
    pub name: Option<String>,
    /// Tagged traffic policy
    #[arg(long, value_enum)]
    pub mode: Option<ProfileMode>,
    /// Native network name or Session ID
    #[arg(long)]
    pub native_vlan: Option<String>,
    /// Allow only these comma-separated network names or Session IDs
    #[arg(long, value_delimiter = ',')]
    pub tagged_vlans: Option<Vec<String>>,
    /// Power over Ethernet mode
    #[arg(long, value_enum)]
    pub poe: Option<PoeArg>,
    /// Supply profile fields in JSON or JSONC using Session API names
    #[arg(long, short='F', conflicts_with_all=["name","mode","native_vlan","tagged_vlans","poe"])]
    pub from_file: Option<PathBuf>,
}
