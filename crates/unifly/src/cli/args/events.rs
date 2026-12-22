use clap::{Args, Subcommand, ValueEnum};

#[derive(Debug, Args)]
pub struct EventsArgs {
    #[command(subcommand)]
    pub command: EventsCommand,
}

#[derive(Debug, Subcommand)]
pub enum EventsCommand {
    /// List recent events
    #[command(alias = "ls")]
    List {
        /// Max results
        #[arg(long, short = 'l', default_value = "100")]
        limit: u32,

        /// Show everything in the time window, ignoring --limit
        #[arg(long, short = 'a')]
        all: bool,

        /// Hours of history to include
        #[arg(long, default_value = "24")]
        within: u32,

        /// Include firewall-block events (intrusion-prevention events are always included)
        #[arg(long)]
        include_firewall: bool,
    },

    /// Stream live events (needs a username and password login)
    Watch {
        /// Only show these categories (comma-separated)
        #[arg(long, value_enum, ignore_case = true, value_delimiter = ',')]
        types: Option<Vec<EventType>>,
    },
}

/// The categories `events watch --types` can keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum EventType {
    Device,
    Client,
    Network,
    System,
    Admin,
    Firewall,
    Vpn,
    Unknown,
}
