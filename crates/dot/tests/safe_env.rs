//! Every test starts the app through `common::dot()`, never on its own: see common/mod.rs.

use std::fs;
use std::path::PathBuf;

#[test]
fn tests_start_the_app_only_through_common_dot() {
    // CARGO_MANIFEST_DIR as the test runs, not env!: a test binary cargo reuses for another
    // copy of the repo (the checks before pushing build each in a temporary folder) would
    // look in that copy, maybe gone by then.
    let crate_dir = std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo test sets it");
    let tests = PathBuf::from(crate_dir).join("tests");
    let needle = concat!("CARGO_BIN_EXE_", "dot", "\")");
    let mut found = Vec::new();
    for entry in fs::read_dir(&tests).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "rs")
            && fs::read_to_string(&path).unwrap().contains(needle)
        {
            found.push(path.file_name().unwrap().to_string_lossy().into_owned());
        }
    }
    assert!(
        found.is_empty(),
        "start the app with common::dot() instead, in: {found:?}"
    );
}

/// Bugs (4a1ddd5, 3b339a9, 91ded8b): tests that found the repo with env! and
/// CARGO_MANIFEST_DIR, as it was when they were built. Test binaries are reused
/// for other copies of the repo (another worktree, the folder the checks before pushing use),
/// so those read files from a copy other than the one being tested, maybe gone by then. No
/// Rust file in the workspace may do that: CARGO_MANIFEST_DIR is read as the test runs.
#[test]
fn no_test_finds_the_repo_as_it_was_built() {
    let crate_dir = std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo test sets it");
    let crates = PathBuf::from(crate_dir).join("..");
    let needle = concat!("env!(\"CARGO_", "MANIFEST_DIR\")");
    let mut found = Vec::new();
    let mut dirs = vec![crates];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "rs")
                && fs::read_to_string(&path).unwrap().contains(needle)
            {
                found.push(path.display().to_string());
            }
        }
    }
    assert!(
        found.is_empty(),
        "read CARGO_MANIFEST_DIR as the test runs (std::env::var_os) instead, in: {found:?}"
    );
}
