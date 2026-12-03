//! Files in the repo that come from dot's table, so they can't drift from it:
//!   site/commands.json             dot commands --json (scripts/build-site.py reads it)
//!   packaging/dot.bash-completion  dot commands --bash-completion (the .deb installs it)
//! When the table changes, write them again with: UPDATE_GENERATED=1 cargo test -p dot

use std::path::PathBuf;
use std::process::Command;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn check(file: &str, flag: &str) {
    let out = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["commands", flag])
        .output()
        .unwrap();
    assert!(out.status.success());
    let path = repo().join(file);
    if std::env::var_os("UPDATE_GENERATED").is_some() {
        std::fs::write(&path, &out.stdout).unwrap();
    }
    let saved = std::fs::read(&path).unwrap_or_default();
    assert!(
        saved == out.stdout,
        "{file} is out of date: UPDATE_GENERATED=1 cargo test -p dot"
    );
}

#[test]
fn site_commands_json() {
    check("site/commands.json", "--json");
}

#[test]
fn bash_completion() {
    check("packaging/dot.bash-completion", "--bash-completion");
}
