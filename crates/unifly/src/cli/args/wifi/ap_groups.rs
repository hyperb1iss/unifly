use clap::{Args, Subcommand};

use super::ListArgs;

#[derive(Debug, Args)]
pub struct WifiApGroupsArgs {
    #[command(subcommand)]
    pub command: ApGroupCommand,
}

#[derive(Debug, Subcommand)]
pub enum ApGroupCommand {
    /// List access point groups and their member counts
    #[command(alias = "ls")]
    List(ListArgs),

    /// Show an access point group and its members
    Get {
        /// Group ID or name
        id: String,
    },
}
