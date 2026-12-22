use clap::{Args, Subcommand};

#[derive(Debug, Args)]
pub struct AdminArgs {
    #[command(subcommand)]
    pub command: AdminCommand,
}

#[derive(Debug, Subcommand)]
pub enum AdminCommand {
    /// List site administrators
    #[command(alias = "ls")]
    List,

    /// Invite a new administrator
    Invite {
        /// Admin name
        #[arg(long, required = true)]
        name: String,

        /// Admin email
        #[arg(long, required = true)]
        email: String,

        /// Role: admin or readonly
        #[arg(long, default_value = "admin")]
        role: String,
    },

    /// Remove administrator access
    Revoke {
        /// Admin ID
        admin: String,
    },

    /// Update administrator role
    Update {
        /// Admin ID
        admin: String,

        /// New role: admin or readonly
        #[arg(long, required = true)]
        role: String,
    },
}
