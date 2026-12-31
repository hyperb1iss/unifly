//! Exercise the production argument parser without resolving a profile,
//! starting the runtime or dispatching any commands.

use clap::Parser;
use unifly::cli::args::Cli;

fn main() {
    let _ = Cli::parse();
}
