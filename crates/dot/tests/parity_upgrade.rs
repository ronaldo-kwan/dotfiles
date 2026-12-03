//! dot upgrade --sources-only against bin/post-upgrade.sh --sources-only, each on its own
//! folder of update sources made to look like an Ubuntu upgrade left them (SOURCES_DIR, so no
//! root): both must leave the same files. (Delete with post-upgrade.sh.)

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The repo this test runs in. (CARGO_MANIFEST_DIR as the test runs, not env!: a test binary
/// cargo reuses for another copy of the repo, like the checks before a push make, would look
/// in that copy, maybe gone by then.)
fn repo() -> PathBuf {
    PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo test sets it")).join("../..")
}

/// Update sources as an upgrade to a new Ubuntu release leaves them.
fn upgraded_sources(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    let files = [
        // The apps' own, switched off by the upgrade:
        (
            "app.sources",
            "Types: deb\nURIs: https://example.com\nSuites: stable\nComponents: main\nEnabled: no\n",
        ),
        (
            "app.list",
            "# deb https://example.com stable main # disabled on upgrade to resolute\n",
        ),
        // Left alone: Ubuntu's own, a PPA, one already on, one you commented out yourself.
        (
            "ubuntu.sources",
            "Types: deb\nURIs: http://archive.ubuntu.com/ubuntu\nEnabled: no\n",
        ),
        ("someone-ppa-noble.sources", "Types: deb\nEnabled: no\n"),
        ("on.sources", "Types: deb\nEnabled: yes\n"),
        ("mine.list", "# deb https://mine.example stable main\n"),
        // OBS's PPA, for the release before: removed (added again only on the real system).
        (
            "obsproject-ubuntu-obs-studio-noble.sources",
            "Types: deb\nEnabled: no\n",
        ),
    ];
    for (name, text) in files {
        std::fs::write(dir.join(name), text).unwrap();
    }
}

fn files(dir: &Path) -> BTreeMap<String, String> {
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| {
            (
                e.file_name().to_string_lossy().into_owned(),
                std::fs::read_to_string(e.path()).unwrap(),
            )
        })
        .collect()
}

#[test]
fn switches_the_same_sources_back_on_as_post_upgrade_sh() {
    let t = tempfile::tempdir().unwrap();
    let (a, b) = (t.path().join("bash"), t.path().join("rust"));
    upgraded_sources(&a);
    upgraded_sources(&b);

    let bash = Command::new("bash")
        .arg(repo().join("bin/post-upgrade.sh"))
        .arg("--sources-only")
        .env("SOURCES_DIR", &a)
        .env("SUDO", "")
        .env("CODENAME", "resolute")
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    assert!(
        bash.status.success(),
        "{}",
        String::from_utf8_lossy(&bash.stdout)
    );

    let rust = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["upgrade", "--sources-only"])
        .env("SOURCES_DIR", &b)
        .env("CODENAME", "resolute")
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&rust.stdout);
    assert!(
        rust.status.success(),
        "{said}{}",
        String::from_utf8_lossy(&rust.stderr)
    );

    let (by_bash, by_rust) = (files(&a), files(&b));
    assert_eq!(by_rust, by_bash);
    // Not the same by doing nothing.
    assert!(by_rust["app.sources"].contains("Enabled: yes"));
    assert_eq!(by_rust["app.list"], "deb https://example.com stable main\n");
    assert!(!by_rust.contains_key("obsproject-ubuntu-obs-studio-noble.sources"));
    assert!(said.contains("switched back on: app.list"), "{said}");
}

#[test]
fn a_dry_run_changes_no_sources() {
    let t = tempfile::tempdir().unwrap();
    upgraded_sources(t.path());
    let before = files(t.path());
    let out = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["upgrade", "--sources-only", "--dry-run"])
        .env("SOURCES_DIR", t.path())
        .env("CODENAME", "resolute")
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(files(t.path()), before);
}
