//! The bash dot (/dot) keeps its own copy of the commands' table and help until it goes,
//! for computers without the Rust app yet. These check that both say the same, so a change
//! to one has to be made to the other. (Delete this file with the bash dot.)

use std::path::PathBuf;
use std::process::Command;

/// The repo this test runs in. (CARGO_MANIFEST_DIR as the test runs, not env!: a test binary
/// cargo reuses for another copy of the repo, like the checks before a push make, would look
/// in that copy, maybe gone by then.)
fn repo() -> PathBuf {
    PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo test sets it")).join("../..")
}

fn bash_dot(args: &[&str]) -> String {
    let out = Command::new("bash")
        .arg(repo().join("dot"))
        .args(args)
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "bash dot {args:?}");
    String::from_utf8(out.stdout).unwrap()
}

fn rust_dot(args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(args)
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "dot {args:?}");
    String::from_utf8(out.stdout).unwrap()
}

/// All but the last line, which says what `dot` alone does (a menu there, a window here).
fn without_footer(help: &str) -> Vec<&str> {
    let lines: Vec<&str> = help.trim_end().lines().collect();
    lines[..lines.len() - 1].to_vec()
}

#[test]
fn dot_help_lists_the_same_commands() {
    assert_eq!(
        without_footer(&rust_dot(&["help"])),
        without_footer(&bash_dot(&["help"]))
    );
}

#[test]
fn each_commands_help_is_the_same() {
    for name in rust_dot(&["commands", "--names"]).lines() {
        assert_eq!(
            rust_dot(&["help", name]),
            bash_dot(&["help", name]),
            "dot help {name}"
        );
    }
}
