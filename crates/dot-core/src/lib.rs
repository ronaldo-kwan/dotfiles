//! The dot app's logic, without GTK, so the terminal commands, the window and the tests all
//! share it. The modules at the top use nothing of Ubuntu's. What only Ubuntu has is in
//! ubuntu/, what differs per system in os/, and the window's words and counting in window/.

pub mod app;
pub mod applied;
pub mod choices;
pub mod claude;
pub mod commands;
pub mod findings;
pub mod fonts;
pub mod git;
pub mod github;
pub mod os;
pub mod paths;
pub mod plain;
pub mod pull;
pub mod pyjson;
pub mod repo;
pub mod save;
pub mod ssh;
pub mod step;
pub mod steps;
pub mod style;
pub mod ui;
pub mod window;

/// What only Ubuntu has: apt, Flatpak, GNOME, systemd. Another system's folder offers the
/// same names, and the rest of dot uses whichever one is compiled in.
#[cfg(target_os = "linux")]
mod ubuntu;
#[cfg(target_os = "linux")]
pub use ubuntu::{
    applist, apps, brave, check, details, fresh, install, links, push, root, snapshot, storyteller,
    typography, upgrade,
};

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
