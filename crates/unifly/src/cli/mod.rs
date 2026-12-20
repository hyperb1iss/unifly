pub mod args;
pub mod commands;
pub mod demo_fleet;
pub(crate) mod diagnosis;
pub mod error;
pub mod output;
pub mod skill;
pub mod updates;

pub use args::{Cli, Command, GlobalOpts, OutputFormat};
