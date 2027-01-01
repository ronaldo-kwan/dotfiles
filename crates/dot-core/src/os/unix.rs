//! Ubuntu's side of [`crate::os`].

use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Is there a program of this name in a folder: a file, and one that may be run?
pub fn program_in(dir: &Path, name: &str) -> bool {
    let p = dir.join(name);
    p.is_file() && std::fs::metadata(&p).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
}

/// Makes a folder yours alone: nobody else can look inside.
pub fn only_you(dir: &Path) -> io::Result<()> {
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
}

/// Starts a command in a process group of its own, so Ctrl+C in this terminal doesn't stop it.
pub fn own_group(c: &mut Command) {
    c.process_group(0);
}

/// When it was written, to see whether it was again: its inode, and its time in seconds and
/// nanoseconds.
pub fn stamp(at: &Path) -> Option<(u64, i64, i64)> {
    let m = std::fs::metadata(at).ok()?;
    Some((m.ino(), m.mtime(), m.mtime_nsec()))
}

/// Your home folder.
pub fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_cant_be_run_isnt_a_program() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path();
        let tool = dir.join("tool");
        std::fs::write(&tool, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(!program_in(dir, "tool"));
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(program_in(dir, "tool"));
        assert!(!program_in(dir, "other"));
    }
}
