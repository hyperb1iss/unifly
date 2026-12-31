use std::path::PathBuf;

use clap::{Args, Subcommand, ValueEnum};

use super::ListArgs;

#[derive(Debug, Subcommand)]
pub enum PolicyCommand<T: Args> {
    /// List records on this site
    #[command(alias = "ls")]
    List(ListArgs),
    /// Show one record by ID
    Get { id: String },
    /// Create a record. New policies default to disabled
    Create(T),
    /// Update the named fields. Arrays replace the old list
    Update {
        id: String,
        #[command(flatten)]
        fields: T,
    },
    /// Delete a record by ID
    Delete { id: String },
}

#[derive(Debug, Args)]
pub struct TrafficRulesArgs {
    #[command(subcommand)]
    pub command: TrafficRulesCommand,
}

#[derive(Debug, Subcommand)]
pub enum TrafficRulesCommand {
    /// Network objects with app blocking and speed limits on newer consoles
    #[command(subcommand)]
    Objects(PolicyCommand<ObjectFields>),
    /// Reusable network member groups
    #[command(subcommand)]
    Groups(PolicyCommand<MemberFields>),
    #[command(flatten)]
    Classic(PolicyCommand<TrafficFields>),
}

#[derive(Debug, Args)]
pub struct MemberFields {
    #[arg(long)]
    pub name: Option<String>,
    /// Replace the members with these client MAC addresses
    #[arg(long, value_delimiter = ',')]
    pub client: Vec<String>,
    /// Read name, type and members from JSON or JSONC
    #[arg(short='F', long, conflicts_with_all=["name","client"])]
    pub from_file: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct ObjectFields {
    #[arg(long)]
    pub name: Option<String>,
    #[arg(long,action=clap::ArgAction::Set)]
    pub enabled: Option<bool>,
    /// Client MAC addresses
    #[arg(long,value_delimiter=',',conflicts_with_all=["network","group"])]
    pub client: Vec<String>,
    /// Session network IDs
    #[arg(long, value_delimiter = ',', conflicts_with = "group")]
    pub network: Vec<String>,
    /// Network member group ID
    #[arg(long)]
    pub group: Option<String>,
    /// Block DPI application IDs on the internet
    #[arg(long, value_delimiter = ',')]
    pub block_app: Vec<u32>,
    /// Set a download limit in kilobits per second
    #[arg(long,value_parser=clap::value_parser!(u32).range(1..))]
    pub download_kbps: Option<u32>,
    /// Set an upload limit in kilobits per second
    #[arg(long,value_parser=clap::value_parser!(u32).range(1..))]
    pub upload_kbps: Option<u32>,
    /// Read network object fields from JSON or JSONC
    #[arg(short='F',long,conflicts_with_all=["name","enabled","client","network","group","block_app","download_kbps","upload_kbps"])]
    pub from_file: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum TrafficAction {
    Block,
    Allow,
}

#[derive(Debug, Args)]
pub struct TrafficFields {
    /// Classic rule description
    #[arg(long)]
    pub name: Option<String>,
    #[arg(long,action=clap::ArgAction::Set)]
    pub enabled: Option<bool>,
    #[arg(long, value_enum)]
    pub action: Option<TrafficAction>,
    /// Client MAC addresses
    #[arg(long, value_delimiter = ',', conflicts_with = "network")]
    pub client: Vec<String>,
    /// Session network IDs
    #[arg(long, value_delimiter = ',')]
    pub network: Vec<String>,
    /// Match all internet traffic instead of selected applications
    #[arg(long, conflicts_with = "app")]
    pub internet: bool,
    /// Match DPI application IDs
    #[arg(long, value_delimiter = ',')]
    pub app: Vec<u32>,
    /// Download limit for an allow rule in kilobits per second
    #[arg(long,requires="upload_kbps",value_parser=clap::value_parser!(u32).range(1..))]
    pub download_kbps: Option<u32>,
    /// Upload limit for an allow rule in kilobits per second
    #[arg(long,requires="download_kbps",value_parser=clap::value_parser!(u32).range(1..))]
    pub upload_kbps: Option<u32>,
    /// Read classic traffic rule fields from JSON or JSONC
    #[arg(short='F',long,conflicts_with_all=["name","enabled","action","client","network","app","internet","download_kbps","upload_kbps"])]
    pub from_file: Option<PathBuf>,
}
