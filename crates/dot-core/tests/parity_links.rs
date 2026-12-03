//! The Rust linker against install.sh's link_configs (GNU stow), on this repo's real home/
//! folder: each runs into a home folder of its own, with the same things already in the way
//! (a file of yours, a file with an .orig already, a broken link, a link already right),
//! and both must leave the same files and links. Needs stow (sudo apt install stow).
//! (Delete with install.sh.)

use dot_core::choices::Choices;
use dot_core::links;
use dot_core::paths::Paths;
use dot_core::step::Ctx;
use dot_core::ui::{Outcome, Recorder};
use std::collections::BTreeMap;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The repo this test runs in. (CARGO_MANIFEST_DIR as the test runs, not env!: a test binary
/// cargo reuses for another copy of the repo, like the checks before a push make, would look
/// in that copy, maybe gone by then.)
fn repo() -> PathBuf {
    std::fs::canonicalize(
        PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo test sets it"))
            .join("../.."),
    )
    .unwrap()
}

/// A home folder with things in the way, the same each time.
fn home_with_things_in_the_way(home: &Path) {
    std::fs::create_dir_all(home.join(".config/bat")).unwrap();
    std::fs::write(home.join(".bashrc"), "mine\n").unwrap(); // kept as .bashrc.orig
    std::fs::write(home.join(".gitconfig"), "mine\n").unwrap(); // .orig taken: .orig.<date>
    std::fs::write(home.join(".gitconfig.orig"), "older\n").unwrap();
    symlink("/nonexistent/config", home.join(".config/bat/config")).unwrap(); // broken
    let starship = repo().join("home/starship/.config/starship.toml");
    std::fs::create_dir_all(home.join(".config")).unwrap();
    symlink(
        links::relative(&home.join(".config"), &starship),
        home.join(".config/starship.toml"),
    )
    .unwrap(); // right already
}

/// Everything in a home folder except bat's cache: path → "link <target>" or "file <text>"
/// (with the date in a second backup's name taken out: the two runs aren't the same second).
fn tree(home: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut stack = vec![home.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            let p = e.path();
            let rel = p.strip_prefix(home).unwrap().to_string_lossy().into_owned();
            if rel == ".cache" {
                continue;
            }
            let rel = match rel.find(".orig.") {
                Some(i) => format!("{}.orig.<date>", &rel[..i]),
                None => rel,
            };
            let kind = e.file_type().unwrap();
            if kind.is_symlink() {
                out.insert(
                    rel,
                    format!("link {}", std::fs::read_link(&p).unwrap().display()),
                );
            } else if kind.is_dir() {
                out.insert(rel, "dir".into());
                stack.push(p);
            } else {
                out.insert(
                    rel,
                    format!("file {}", std::fs::read_to_string(&p).unwrap()),
                );
            }
        }
    }
    out
}

fn with_stow(home: &Path, choices: &str) {
    let out = Command::new("bash")
        .args([
            "-c",
            r#"source "$1/bin/lib.sh"; source <(sed -n '/^link_configs() {/,/^}/p' "$1/bin/install.sh"); link_configs"#,
            "_",
        ])
        .arg(repo())
        .env("HOME", home)
        .env("DOTFILES_CHOICES", choices)
        .env("DOTFILES_SKIP", "")
        .env("DRY_RUN", "0")
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{said}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        said.contains("linked:"),
        "stow didn't link (is it installed?): {said}"
    );
}

fn with_rust(home: &Path, choices: &str) -> Outcome {
    let paths = Paths {
        home: home.to_path_buf(),
        dotfiles: repo(),
        vault: home.join("Documents/Obsidian Vault"),
    };
    let ui = Recorder::default();
    let ctx = Ctx {
        paths: &paths,
        choices: &Choices::from(choices, "", None),
        ui: &ui,
        dry_run: false,
    };
    links::link_configs(&ctx)
}

fn same_as_stow(choices: &str) {
    let t = tempfile::tempdir().unwrap();
    let (a, b) = (t.path().join("stow"), t.path().join("rust"));
    for h in [&a, &b] {
        std::fs::create_dir_all(h).unwrap();
        home_with_things_in_the_way(h);
    }
    with_stow(&a, choices);
    assert_eq!(with_rust(&b, choices), Outcome::Done);
    let (stowed, linked) = (tree(&a), tree(&b));
    assert_eq!(linked, stowed, "choices: {choices:?}");
    // Not the same by doing nothing: every chosen file has its link.
    let packages = Choices::from(choices, "", None).packages();
    let files = links::config_files(&repo().join("home"), &packages);
    assert!(files.len() >= 3);
    for f in &files {
        let link = linked.get(&*f.rel.to_string_lossy()).map(String::as_str);
        assert!(
            link.is_some_and(|l| l.starts_with("link ")),
            "no link for {}",
            f.rel.display()
        );
    }
    // And again, on what it made: nothing changes (both are safe to run twice).
    with_stow(&a, choices);
    assert_eq!(with_rust(&b, choices), Outcome::Done);
    assert_eq!(tree(&b), tree(&a));
    assert_eq!(tree(&b), linked);
}

#[test]
fn everything_chosen_links_the_same_as_stow() {
    same_as_stow("");
}

#[test]
fn only_some_chosen_links_the_same_as_stow() {
    same_as_stow("safety desktop");
}
