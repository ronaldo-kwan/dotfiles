//! dot push on Ubuntu: [`crate::save`], refreshing setup/ with [`crate::snapshot`].

pub use crate::save::*;

use crate::paths::Paths;
use crate::snapshot;
use crate::ui::Ui;

/// Saves to GitHub. The exit code: 0 saved (or nothing to save, or cancelled), 1 failed.
pub fn run(paths: &Paths, ui: &dyn Ui, o: &Options) -> u8 {
    crate::save::run(paths, ui, o, snapshot::write)
}
