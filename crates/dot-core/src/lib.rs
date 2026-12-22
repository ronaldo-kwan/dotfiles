//! The dot app's logic, without GTK, so the terminal commands, the window and the tests all
//! share it.

pub mod applied;
pub mod applist;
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
pub mod plain;
pub mod pull;
pub mod push;
pub mod pyjson;
pub mod repo;
pub mod root;
pub mod snapshot;
pub mod ssh;
pub mod step;
pub mod storyteller;
pub mod style;
pub mod typography;
pub mod ui;
pub mod upgrade;

/// The app's version, from the workspace's Cargo.toml.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The property tests' settings: this many generated cases, and no record of failed cases
/// written into the repo (a failure prints its smallest input instead).
#[cfg(test)]
pub(crate) fn cases(n: u32) -> proptest::prelude::ProptestConfig {
    proptest::prelude::ProptestConfig {
        cases: n,
        failure_persistence: None,
        ..Default::default()
    }
}
