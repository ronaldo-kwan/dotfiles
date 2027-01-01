//! What differs between operating systems: running a file, permissions, process groups, file
//! stamps, the home folder. Each system's file offers the same functions, and this is the one
//! place that picks between them, so shared code never asks which system it's on.

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use unix::{home, only_you, own_group, program_in, stamp};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{home, only_you, own_group, program_in, stamp};
