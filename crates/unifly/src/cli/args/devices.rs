use clap::{Args, Subcommand};

use super::ListArgs;

#[path = "devices/controls.rs"]
mod controls;
pub use controls::*;

#[path = "devices/switching.rs"]
mod switching;
pub use switching::SwitchingCommand;

#[derive(Debug, Args)]
pub struct DevicesArgs {
    #[command(subcommand)]
    pub command: DevicesCommand,
}

#[derive(Debug, Subcommand)]
pub enum DevicesCommand {
    /// Inspect or tune access point radios by band
    Radio {
        #[command(subcommand)]
        command: RadioCommand,
    },

    /// Manage reusable switch port profiles
    PortProfiles {
        #[command(subcommand)]
        command: PortProfileCommand,
    },

    /// Inspect link aggregation groups
    Lags {
        #[command(subcommand)]
        command: SwitchingCommand,
    },

    /// Inspect multi-chassis link aggregation domains
    McLagDomains {
        #[command(subcommand)]
        command: SwitchingCommand,
    },

    /// Inspect switch stacks
    SwitchStacks {
        #[command(subcommand)]
        command: SwitchingCommand,
    },

    /// List devices, including any awaiting adoption
    #[command(alias = "ls")]
    List(ListArgs),

    /// Get adopted device details
    Get {
        /// Device name, ID, IP, or MAC address
        device: String,
    },

    /// Adopt a pending device
    Adopt {
        /// MAC address of the pending device to adopt (any common spelling)
        #[arg(value_name = "MAC")]
        mac: String,

        /// Ignore device limit on the site
        #[arg(long)]
        ignore_limit: bool,
    },

    /// Remove (unadopt) a device
    Remove {
        /// Device name, ID, IP, or MAC address
        device: String,
    },

    /// Restart a device
    Restart {
        /// Device name, ID, IP, or MAC address
        device: String,
    },

    /// Toggle locate LED (blink to identify device)
    Locate {
        /// Device name, ID, IP, or MAC address
        device: String,

        /// Turn locate on (default) or off
        #[arg(long, default_value = "true", action = clap::ArgAction::Set)]
        on: bool,
    },

    /// Power-cycle a PoE port
    PortCycle {
        /// Device name, ID, IP, or MAC address
        device: String,

        /// Port number to power-cycle, starting at 1
        #[arg(value_name = "PORT_IDX")]
        port: u32,
    },

    /// Get real-time device statistics
    Stats {
        /// Device name, ID, IP, or MAC address
        device: String,
    },

    /// List devices pending adoption
    Pending(ListArgs),

    /// Upgrade device firmware
    Upgrade {
        /// Device name, ID, IP, or MAC address
        device: String,

        /// External firmware URL (optional)
        #[arg(long)]
        url: Option<String>,
    },

    /// Force re-provision device configuration
    Provision {
        /// Device name, ID, IP, or MAC address
        device: String,
    },

    /// Run WAN speed test (gateway only)
    Speedtest,

    /// List device tags
    Tags(ListArgs),

    /// List switch ports with VLAN configuration
    Ports {
        /// Device name, ID, IP, or MAC address
        device: String,

        /// Show the clients and devices seen on each port
        ///
        /// JSON output gains a `connections` array whose entries have a
        /// `kind` of `client` or `device`. The table gains a `Conns` column
        /// that counts clients/devices.
        #[arg(long)]
        with_clients: bool,
    },

    /// Export switch port configuration as JSONC for `port-set --from-file`
    ///
    /// Only ports with overrides are written. Pass `--all` for every port,
    /// which is a good start for a new file.
    PortsExport {
        /// Device name, ID, IP, or MAC address
        device: String,

        /// Emit every port, including those without an override entry
        #[arg(long)]
        all: bool,

        /// Add a `// last-seen` comment naming what is connected to each port
        ///
        /// Each comment reads `// last-seen <time>: <mac> (<name>, <kind>)`
        /// with a `kind` of `client` or `device`, so a diff of two exports
        /// shows what moved. Leave those lines as they are.
        #[arg(long)]
        with_clients: bool,
    },

    /// Configure a switch port
    PortSet {
        /// Device name, ID, IP, or MAC address
        device: String,

        /// Port index to configure (1-based). Required for single-port
        /// updates; mutually exclusive with `--from-file` (which scopes
        /// to the `index` of each entry in the file).
        #[arg(
            value_name = "PORT_IDX",
            required_unless_present = "from_file",
            conflicts_with = "from_file"
        )]
        port: Option<u32>,

        /// Port mode
        #[arg(long, value_enum, conflicts_with_all = ["from_file", "reset"])]
        mode: Option<PortModeArg>,

        /// Native (untagged) VLAN: network name or ID
        #[arg(long, value_name = "NETWORK", conflicts_with_all = ["from_file", "reset"])]
        native_vlan: Option<String>,

        /// Tagged VLANs: network names or IDs, comma-separated
        #[arg(
            long,
            value_name = "NETWORK,...",
            value_delimiter = ',',
            conflicts_with_all = ["from_file", "reset"]
        )]
        tagged_vlans: Option<Vec<String>>,

        /// Port label
        #[arg(long, conflicts_with_all = ["from_file", "reset"])]
        name: Option<String>,

        /// PoE mode for this port
        #[arg(long, value_enum, conflicts_with_all = ["from_file", "reset"])]
        poe: Option<PoeArg>,

        /// Configured link speed
        #[arg(long, value_enum, conflicts_with_all = ["from_file", "reset"])]
        speed: Option<SpeedArg>,

        /// Apply ports from a JSONC file; ports not listed are left alone
        ///
        /// The file holds `{"ports": [{"index": N, ...}, ...]}`, as
        /// `ports-export` writes it. `"reset": true` on a port returns it to
        /// controller defaults.
        #[arg(long, short = 'F', value_name = "FILE")]
        from_file: Option<std::path::PathBuf>,

        /// Remove this port's override, returning it to controller defaults
        #[arg(long, conflicts_with = "from_file")]
        reset: bool,

        /// Preview changed ports, connected clients and known uplinks without writing
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Debug, Clone, Copy, clap::ValueEnum)]
#[value(rename_all = "lower")]
pub enum PortModeArg {
    Access,
    Trunk,
    Mirror,
}

/// PoE mode for a switch port. UniFi PoE has no separate "on" mode --
/// `auto` IS the on/negotiate mode -- so the CLI exposes only the four
/// distinct wire values to keep `port-set --poe X` round-trippable
/// against `devices ports` output.
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
#[value(rename_all = "lower")]
pub enum PoeArg {
    Off,
    Auto,
    /// `devices ports` shows this one as `passive24v`.
    #[value(alias = "passive24v")]
    Pasv24,
    Passthrough,
}

#[derive(Debug, Clone, Copy, clap::ValueEnum)]
#[value(rename_all = "lower")]
pub enum SpeedArg {
    Auto,
    #[value(name = "10")]
    Mbps10,
    #[value(name = "100")]
    Mbps100,
    #[value(name = "1000")]
    Mbps1000,
    #[value(name = "2500")]
    Mbps2500,
    #[value(name = "5000")]
    Mbps5000,
    #[value(name = "10000")]
    Mbps10000,
}
