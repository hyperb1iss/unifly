use std::path::PathBuf;

use clap::{Args, Subcommand, ValueEnum};

use super::ListArgs;

#[derive(Debug, Args)]
pub struct DnsArgs {
    #[command(subcommand)]
    pub command: DnsCommand,
}

#[derive(Debug, Subcommand)]
pub enum DnsCommand {
    /// Manage content filters and inspect available categories on a local console
    #[command(subcommand)]
    ContentFiltering(ContentFilteringCommand),

    /// List DNS policies
    #[command(alias = "ls")]
    List(ListArgs),

    /// Get a DNS policy
    Get {
        /// DNS policy ID (UUID) or domain
        id: String,
    },

    /// Create a DNS policy
    Create {
        /// Record type
        #[arg(long, required_unless_present = "from_file", value_enum)]
        record_type: Option<DnsRecordType>,

        /// Domain name
        #[arg(long, required_unless_present = "from_file")]
        domain: Option<String>,

        /// Target value (IP address, target domain, mail server, etc.)
        #[arg(long, required_unless_present = "from_file")]
        value: Option<String>,

        /// TTL in seconds, at most 86400 (604800 for a CNAME record)
        #[arg(long, default_value = "3600", value_parser = clap::value_parser!(u32).range(0..=604_800))]
        ttl: u32,

        /// MX priority (MX records only)
        #[arg(long)]
        priority: Option<u16>,

        /// Read the request from a JSON or JSONC file
        #[arg(long, short = 'F', conflicts_with_all = ["record_type", "domain", "value", "ttl", "priority"])]
        from_file: Option<PathBuf>,
    },

    /// Update a DNS policy; anything not named stays as it is
    Update {
        /// DNS policy ID (UUID)
        id: String,

        /// Turn the record on or off
        #[arg(long, action = clap::ArgAction::Set)]
        enabled: Option<bool>,

        /// Domain name
        #[arg(long)]
        domain: Option<String>,

        /// Target value (IP address, target domain, mail server, etc.)
        #[arg(long)]
        value: Option<String>,

        /// TTL in seconds, at most 86400 for A and AAAA records and 604800
        /// for CNAME records
        #[arg(long, value_parser = clap::value_parser!(u32).range(0..=604_800))]
        ttl: Option<u32>,

        /// Priority (MX and SRV records)
        #[arg(long)]
        priority: Option<u16>,

        /// Read the changes from a JSON or JSONC file
        #[arg(long, short = 'F', required_unless_present_any = ["enabled", "domain", "value", "ttl", "priority"], conflicts_with_all = ["enabled", "domain", "value", "ttl", "priority"])]
        from_file: Option<PathBuf>,
    },

    /// Delete a DNS policy
    Delete {
        /// DNS policy ID (UUID)
        id: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum ContentFilteringCommand {
    #[command(flatten)]
    Rules(super::PolicyCommand<ContentFields>),

    /// Show all category names supported by this controller
    Categories,
}

#[derive(Debug, Clone, ValueEnum)]
pub enum DnsRecordType {
    A,
    Aaaa,
    Cname,
    Mx,
    Txt,
    Srv,
    Forward,
}

#[derive(Debug, Args)]
pub struct ContentFields {
    #[arg(long)]
    pub name: Option<String>,
    #[arg(long, action=clap::ArgAction::Set)]
    pub enabled: Option<bool>,
    /// Replace network targets with these Session network IDs
    #[arg(long, value_delimiter = ',')]
    pub network: Vec<String>,
    /// Replace client targets with these MAC addresses
    #[arg(long, value_delimiter = ',')]
    pub client: Vec<String>,
    /// Replace categories with these identifiers, including ADVERTISEMENT for ad blocking
    #[arg(long, value_delimiter = ',')]
    pub category: Vec<String>,
    /// Read content filter fields from JSON or JSONC
    #[arg(short='F',long,conflicts_with_all=["name","enabled","network","client","category"])]
    pub from_file: Option<PathBuf>,
}
