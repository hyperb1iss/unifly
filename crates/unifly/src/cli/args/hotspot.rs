use clap::{Args, Subcommand};

#[derive(Debug, Args)]
pub struct HotspotArgs {
    #[command(subcommand)]
    pub command: HotspotCommand,
}

#[derive(Debug, Subcommand)]
pub enum HotspotCommand {
    /// Inspect and manage active guest authorizations (Network 11.1.61)
    Guests {
        #[command(subcommand)]
        command: GuestCommand,
    },

    /// List vouchers
    #[command(alias = "ls")]
    List {
        /// Maximum number of vouchers
        #[arg(long, short = 'l', default_value = "100")]
        limit: u32,

        /// Skip this many vouchers
        #[arg(long, default_value = "0")]
        offset: u32,
    },

    /// Get voucher details
    Get {
        /// Voucher ID (UUID), code, or name
        id: String,
    },

    /// Generate new vouchers
    Create {
        /// Voucher name/label
        #[arg(long, required = true)]
        name: String,

        /// Number of vouchers to generate
        #[arg(long, default_value = "1")]
        count: u32,

        /// Minutes of access, counted from when the first guest uses the voucher
        #[arg(long, required = true)]
        minutes: u32,

        /// How many guests one voucher admits; unlimited when left out
        #[arg(long)]
        guest_limit: Option<u32>,

        /// Data usage limit in MB
        #[arg(long)]
        data_limit_mb: Option<u64>,

        /// Download rate limit in Kbps
        #[arg(long)]
        rx_limit_kbps: Option<u64>,

        /// Upload rate limit in Kbps
        #[arg(long)]
        tx_limit_kbps: Option<u64>,
    },

    /// Delete a single voucher
    Delete {
        /// Voucher ID (UUID)
        id: String,
    },

    /// Bulk delete vouchers by filter
    Purge {
        /// UniFi filter, for example "status.eq('EXPIRED')"
        #[arg(long, required = true)]
        filter: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum GuestCommand {
    /// List authorized guests, omitting portal details and passwords
    #[command(alias = "ls")]
    List {
        /// UniFi guest filter expression
        #[arg(long)]
        filter: Option<String>,
    },
    /// Show one guest authorization
    Get {
        /// Guest authorization ID, from `hotspot guests list`
        id: String,
    },
    /// End access for one guest
    End {
        /// Guest authorization ID, from `hotspot guests list`
        id: String,
    },
    /// End access for every guest matching a UniFi filter
    EndMatching {
        /// UniFi guest filter expression
        #[arg(long)]
        filter: String,
    },
    /// Issue a personal WiFi password and store it in the OS keyring
    IssuePassword {
        /// Guest authorization ID, from `hotspot guests list`
        id: String,
    },
    /// Revoke a guest's personal WiFi password
    RevokePassword {
        /// Guest authorization ID, from `hotspot guests list`
        id: String,
    },
}
