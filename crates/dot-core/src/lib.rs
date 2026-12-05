//! The dot app's logic, without GTK, so the terminal commands, the window and the tests all
//! share it. It grows as each command moves here from bin/*.sh in its own phase
//! (docs/maintenance.md, "The Rust app"); until then the commands run the bash scripts.

pub mod added;
pub mod apps;
pub mod brave;
pub mod check;
pub mod choices;
pub mod claude;
pub mod commands;
pub mod fonts;
pub mod fresh;
pub mod git;
pub mod install;
pub mod links;
pub mod paths;
pub mod pull;
pub mod push;
pub mod pyjson;
pub mod repo;
pub mod root;
pub mod snapshot;
pub mod ssh;
pub mod step;
pub mod style;
pub mod ui;
pub mod uninstall;
pub mod upgrade;

/// The app's version, from the workspace's Cargo.toml.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
