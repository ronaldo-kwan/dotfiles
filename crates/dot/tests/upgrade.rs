//! dot upgrade --sources-only on a folder of update sources made to look like an Ubuntu
//! upgrade left them (SOURCES_DIR, so no root): the apps' sources on again, the rest as they
//! were. (Checked against post-upgrade.sh, which did the same, until it went.)

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The repo this test runs in, for DOTFILES (dot looks for it in ~/code/github/dotfiles
/// otherwise, which GitHub's container doesn't have). CARGO_MANIFEST_DIR as the test runs,
/// not env!: a test binary cargo reuses for another copy of the repo would look in that copy.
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
fn switches_the_apps_sources_back_on() {
    let t = tempfile::tempdir().unwrap();
    upgraded_sources(t.path());
    let before = files(t.path());
    let rust = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["upgrade", "--sources-only"])
        .env("DOTFILES", repo())
        .env("SOURCES_DIR", t.path())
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
    let after = files(t.path());
    assert_eq!(
        after["app.sources"],
        "Types: deb\nURIs: https://example.com\nSuites: stable\nComponents: main\nEnabled: yes\n"
    );
    assert_eq!(after["app.list"], "deb https://example.com stable main\n");
    for left in [
        "ubuntu.sources",
        "someone-ppa-noble.sources",
        "on.sources",
        "mine.list",
    ] {
        assert_eq!(after[left], before[left], "{left}");
    }
    assert!(!after.contains_key("obsproject-ubuntu-obs-studio-noble.sources"));
    assert_eq!(after.len(), before.len() - 1);
    assert!(said.contains("switched back on: app.list"), "{said}");
}

#[test]
fn a_dry_run_changes_no_sources() {
    let t = tempfile::tempdir().unwrap();
    upgraded_sources(t.path());
    let before = files(t.path());
    let out = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["upgrade", "--sources-only", "--dry-run"])
        .env("DOTFILES", repo())
        .env("SOURCES_DIR", t.path())
        .env("CODENAME", "resolute")
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(files(t.path()), before);
}
