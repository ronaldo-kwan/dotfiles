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
