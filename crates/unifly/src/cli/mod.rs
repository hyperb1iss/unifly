/// Write a note to stderr. The standard macro panics once stderr is gone,
/// and a panic after a write would report a change that was made as a crash.
macro_rules! eprintln {
    ($($note:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr(), $($note)*);
    }};
}

pub mod args;
pub mod commands;
pub mod demo_fleet;
pub(crate) mod diagnosis;
pub mod error;
#[cfg(feature = "tui")]
pub(crate) mod event_name;
pub mod output;
pub mod skill;
pub mod updates;

pub use args::{Cli, Command, GlobalOpts, OutputFormat};
