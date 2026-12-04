//! dot snapshot against scripts/snapshot.sh: each writes this computer's snapshots into its
//! own copy of setup/, and both copies must end up the same, byte for byte. (On a computer
//! without a desktop, GitHub's container, there's less to write, but the same holds.) And
//! with a dconf that fails, both say so and leave the saved desktop settings as they were.
//! (Delete with snapshot.sh.)

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The repo this test runs in. (CARGO_MANIFEST_DIR as the test runs, not env!: a test binary
/// cargo reuses for another copy of the repo would look in that copy, maybe gone by then.)
fn repo() -> PathBuf {
    std::fs::canonicalize(
        PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo test sets it"))
            .join("../.."),
    )
    .unwrap()
}

fn copy_setup(to: &Path) {
    let ok = Command::new("cp")
        .arg("-a")
        .arg(repo().join("setup"))
        .arg(to)
        .status()
        .unwrap()
        .success();
    assert!(ok);
}

/// A copy of setup/: path → its bytes.
type Tree = BTreeMap<String, Vec<u8>>;

/// Every file under a folder: path → its bytes.
fn tree(dir: &Path) -> Tree {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                let rel = p.strip_prefix(dir).unwrap().to_string_lossy().into_owned();
                out.insert(rel, std::fs::read(&p).unwrap());
            }
        }
    }
    out
}

/// Runs both into their own copy of setup/, with `path` in front of PATH if given; their
/// exit codes and copies.
fn both(t: &Path, path: Option<&Path>) -> ((bool, Tree), (bool, Tree)) {
    let (a, b) = (t.join("bash-setup"), t.join("rust-setup"));
    copy_setup(&a);
    copy_setup(&b);
    let with_path = |c: &mut Command| {
        c.env("DOTFILES", repo());
        if let Some(p) = path {
            let old = std::env::var_os("PATH").unwrap_or_default();
            let mut new = std::ffi::OsString::from(p);
            new.push(":");
            new.push(old);
            c.env("PATH", new);
        }
    };
    let mut bash = Command::new("bash");
    bash.arg(repo().join("scripts/snapshot.sh")).arg(&a);
    with_path(&mut bash);
    let bash = bash.output().unwrap();
    let mut rust = Command::new(env!("CARGO_BIN_EXE_dot"));
    rust.arg("snapshot").arg(&b);
    with_path(&mut rust);
    let rust = rust.output().unwrap();
    (
        (bash.status.success(), tree(&a)),
        (rust.status.success(), tree(&b)),
    )
}

fn assert_same(bash: &Tree, rust: &Tree) {
    let names = |t: &Tree| t.keys().cloned().collect::<Vec<_>>();
    assert_eq!(names(rust), names(bash));
    for (name, bytes) in bash {
        assert_eq!(
            String::from_utf8_lossy(&rust[name]),
            String::from_utf8_lossy(bytes),
            "{name}"
        );
    }
}

#[test]
fn writes_the_same_snapshots_as_snapshot_sh() {
    let t = tempfile::tempdir().unwrap();
    let ((bash_ok, bash), (rust_ok, rust)) = both(t.path(), None);
    assert_eq!(rust_ok, bash_ok);
    assert_same(&bash, &rust);
}

#[test]
fn a_failed_read_of_the_desktop_settings_leaves_them_as_they_were() {
    let t = tempfile::tempdir().unwrap();
    let bin = t.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    let dconf = bin.join("dconf");
    std::fs::write(&dconf, "#!/bin/sh\nexit 1\n").unwrap();
    std::fs::set_permissions(&dconf, std::fs::Permissions::from_mode(0o755)).unwrap();
    let ((bash_ok, bash), (rust_ok, rust)) = both(t.path(), Some(&bin));
    assert!(!bash_ok && !rust_ok);
    let saved = std::fs::read(repo().join("setup/desktop-settings.dconf")).unwrap();
    assert_eq!(rust["desktop-settings.dconf"], saved);
    assert!(!rust.contains_key("desktop-settings.dconf.new"));
    assert_same(&bash, &rust);
}
