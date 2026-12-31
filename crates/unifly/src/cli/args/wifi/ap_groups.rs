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

    /// Create an access point group
    Create(ApGroupFields),

    /// Rename a group or replace its membership
    Update {
        /// Group ID or name
        id: String,
        #[command(flatten)]
        fields: ApGroupFields,
    },

    /// Delete an access point group
    Delete {
        /// Group ID or name
        id: String,
    },
}

#[derive(Debug, Args)]
pub struct ApGroupFields {
    /// Group name (required on create)
    #[arg(long)]
    pub name: Option<String>,
    /// Replace membership with these comma-separated AP MAC addresses
    #[arg(long, value_delimiter = ',', visible_alias = "members")]
    pub device_macs: Option<Vec<String>>,
    /// Supply name and/or device_macs in JSON or JSONC
    #[arg(long, short='F', conflicts_with_all=["name","device_macs"])]
    pub from_file: Option<std::path::PathBuf>,
}
