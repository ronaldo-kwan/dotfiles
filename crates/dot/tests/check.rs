//! dot check --notify, the weekly reminder, with a stand-in notify-send (so no real
//! notification pops up) and a home folder of its own: it mentions a record that doesn't
//! know what you had before the dotfiles, and backups of files once they pile up; not once
//! the record is answered, nor for a few backups. (scripts/test-helpers.sh checked
//! check.sh --notify the same way.)

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// The repo this test runs in. (CARGO_MANIFEST_DIR as the test runs, not env!: a test binary
/// cargo reuses for another copy of the repo would look in that copy, maybe gone by then.)
fn repo() -> PathBuf {
    PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo test sets it")).join("../..")
}

/// What dot check --notify says, with this record of what the dotfiles added.
fn remind(t: &Path, home: &Path, record: &str) -> String {
    let bin = t.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let send = bin.join("notify-send");
    std::fs::write(&send, "#!/bin/sh\nexit 0\n").unwrap();
    std::fs::set_permissions(&send, std::fs::Permissions::from_mode(0o755)).unwrap();
    let added = t.join("added");
    std::fs::write(&added, record).unwrap();
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let out = common::dot()
        .args(["check", "--notify"])
        .env("DOTFILES", repo())
        .env("HOME", home)
        .env("ADDED_FILE", &added)
        .env("PATH", path)
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn the_weekly_reminder() {
    let t = tempfile::tempdir().unwrap();
    let home = t.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    for f in [
        ".bashrc.orig",
        ".bashrc.orig.20261122-101010",
        ".bashrc.orig.20260101-000000",
        ".bashrc.orig.20260102-000000",
        ".bashrc.orig.20260103-000000",
        ".gitconfig.orig",
    ] {
        std::fs::write(home.join(f), "").unwrap();
    }
    let said = remind(t.path(), &home, "legacy\n");
    assert!(said.contains("which apps you had before"), "{said}");
    assert!(
        said.contains("6 backups of files the dotfiles replaced"),
        "{said}"
    );
    for f in [
        ".bashrc.orig.20260101-000000",
        ".bashrc.orig.20260102-000000",
        ".bashrc.orig.20260103-000000",
    ] {
        std::fs::remove_file(home.join(f)).unwrap();
    }
    let said = remind(t.path(), &home, "# answered\n");
    assert!(!said.contains("which apps you had before"), "{said}");
    assert!(
        !said.contains("backups of files the dotfiles replaced"),
        "{said}"
    );
}

/// Without a terminal, dot check --fix says what's wrong but fixes nothing: each fix asks
/// first, and there's no one to ask. (Before, each took its default answer, yes.) Its
/// settings in a store of their own, so even if it did, this computer's desktop is safe.
#[test]
fn no_fixes_without_someone_to_ask() {
    let t = tempfile::tempdir().unwrap();
    // A stand-in dotfiles folder (only its dot, so dot finds it): plenty to fix.
    let dotfiles = t.path().join("code/github/dotfiles");
    std::fs::create_dir_all(&dotfiles).unwrap();
    std::fs::write(dotfiles.join("dot"), "#!/bin/sh\n").unwrap();
    let out = common::dot()
        .args(["check", "--fix"])
        .env("DOTFILES", &dotfiles)
        .env("HOME", t.path())
        .env("NO_COLOR", "1")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(1), "{said}");
    assert!(said.contains("things need attention"), "{said}");
    assert!(
        said.contains("Fix them in a terminal: dot check --fix"),
        "{said}"
    );
    assert!(!said.contains("[1/"), "a fix started: {said}");
}

/// With claude-md chosen, dot check says when Claude Code would credit itself in commits
/// (no "attribution" setting in ~/.claude/settings.json), and not once it's set.
#[test]
fn claude_code_credit_in_commits() {
    let t = tempfile::tempdir().unwrap();
    let check = |home: &Path| {
        let out = common::dot()
            .arg("check")
            .env("DOTFILES", repo())
            .env("DOTFILES_CHOICES", "claude-md")
            .env("HOME", home)
            .env("NO_COLOR", "1")
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let said = check(t.path());
    assert!(
        said.contains("✘ Claude Code credits itself in commits"),
        "{said}"
    );
    std::fs::create_dir_all(t.path().join(".claude")).unwrap();
    std::fs::write(
        t.path().join(".claude/settings.json"),
        r#"{"theme": "auto", "attribution": {"commit": "", "pr": ""}}"#,
    )
    .unwrap();
    let said = check(t.path());
    assert!(
        said.contains("✔ Claude Code: no AI credit in commits"),
        "{said}"
    );
    assert!(!said.contains("credits itself"), "{said}");
}
