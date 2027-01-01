//! Windows' side of [`crate::os`]. Not compiled on Ubuntu.

use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::UNIX_EPOCH;

/// Windows' own number for it (CreateProcess's flags).
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

/// What a program's name may end in when PATHEXT doesn't say: Windows' usual ones.
const USUAL_ENDINGS: &str = ".COM;.EXE;.BAT;.CMD";

/// Is there a program of this name in a folder: a file with one of PATHEXT's endings, which
/// the name may have already ("tool" and "tool.exe" both find tool.exe)?
pub fn program_in(dir: &Path, name: &str) -> bool {
    let endings = std::env::var("PATHEXT")
        .ok()
        .filter(|e| !e.is_empty())
        .unwrap_or_else(|| USUAL_ENDINGS.into());
    let lower = name.to_ascii_lowercase();
    endings.split(';').filter(|e| !e.is_empty()).any(|ending| {
        dir.join(format!("{name}{ending}")).is_file()
            || (lower.ends_with(&ending.to_ascii_lowercase()) && dir.join(name).is_file())
    })
}

/// Makes a folder yours alone. Nothing to do: what's in your user folder is private already.
pub fn only_you(_dir: &Path) -> io::Result<()> {
    Ok(())
}

/// Starts a command in a process group of its own, so Ctrl+C in this terminal doesn't stop it.
pub fn own_group(c: &mut Command) {
    c.creation_flags(CREATE_NEW_PROCESS_GROUP);
}

/// When it was written, to see whether it was again: its length, and its time in seconds and
/// nanoseconds since 1970 (both below zero for a time before that).
pub fn stamp(at: &Path) -> Option<(u64, i64, i64)> {
    let m = std::fs::metadata(at).ok()?;
    let (since, sign) = match m.modified().ok()?.duration_since(UNIX_EPOCH) {
        Ok(after) => (after, 1),
        Err(before) => (before.duration(), -1),
    };
    let secs = i64::try_from(since.as_secs()).ok()?;
    Some((m.len(), sign * secs, sign * i64::from(since.subsec_nanos())))
}

/// Your home folder.
pub fn home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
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
        std::fs::write(dir.join("tool.txt"), "").unwrap();
        assert!(!program_in(dir, "tool"));
        assert!(!program_in(dir, "tool.txt"));
        std::fs::write(dir.join("tool.exe"), "").unwrap();
        assert!(program_in(dir, "tool"));
        assert!(program_in(dir, "tool.exe"));
        assert!(!program_in(dir, "other"));
    }
}
