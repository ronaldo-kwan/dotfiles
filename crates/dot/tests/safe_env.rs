//! Every test starts the app through `common::dot()`, never on its own: see common/mod.rs.

use std::fs;
use std::path::Path;

#[test]
fn tests_start_the_app_only_through_common_dot() {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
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
