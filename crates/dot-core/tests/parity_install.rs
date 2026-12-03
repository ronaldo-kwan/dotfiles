//! dot install against bin/install.sh, for real (not a dry run), each with its own clone of
//! this repo and its own empty home folder, and only the programs they need on PATH: none
//! that could reach this computer's desktop or system (gsettings, dconf, flatpak, gdbus,
//! systemctl, gh, code, curl), so the steps that need those are skipped by both. Both must
//! leave the same files: links, app settings put back (qBittorrent's theme is binary),
//! Brave's, your git name, the record of what was added. Needs stow. (Delete with install.sh.)

use dot_core::install;
use dot_core::paths::Paths;
use dot_core::ui::Recorder;
use std::collections::BTreeMap;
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

/// The programs install.sh (and dot install) use for these steps; the rest aren't there.
const TOOLS: &[&str] = &[
    "bash",
    "sh",
    "env",
    "git",
    "stow",
    "perl",
    "sed",
    "awk",
    "grep",
    "find",
    "mkdir",
    "cp",
    "mv",
    "rm",
    "ln",
    "readlink",
    "cat",
    "date",
    "tr",
    "sort",
    "head",
    "tail",
    "cut",
    "wc",
    "dirname",
    "basename",
    "cmp",
    "mktemp",
    "id",
    "tee",
    "sha256sum",
    "xargs",
    "sleep",
    "timeout",
    "python3",
    "stat",
    "touch",
    "uname",
    "ls",
    "chmod",
    "true",
    "false",
    "printf",
];

fn path_with_only_the_tools(dir: &Path) -> String {
    std::fs::create_dir_all(dir).unwrap();
    for tool in TOOLS {
        let found = Command::new("bash")
            .args(["-c", &format!("command -v {tool}")])
            .output()
            .unwrap();
        let at = String::from_utf8_lossy(&found.stdout).trim().to_owned();
        if at.starts_with('/') {
            std::os::unix::fs::symlink(&at, dir.join(tool)).unwrap();
        }
    }
    dir.display().to_string()
}

/// A copy of the repo's files as they are now (not a git clone: the checks before a push
/// test a copy with nothing committed in it, and edits not committed yet count too), made
/// a git repo of its own, as the dotfiles folder is.
fn clone_to(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    let ok = Command::new("bash")
        .args([
            "-c",
            r#"tar -C "$1" --exclude=./.git --exclude=./target --exclude=./node_modules -cf - . | tar -C "$2" -xf - && git -C "$2" init -q"#,
            "_",
        ])
        .arg(repo())
        .arg(dir)
        .status()
        .unwrap()
        .success();
    assert!(ok);
}

/// Everything in a home folder but caches and logs: path → link target, or the file's bytes'
/// checksum (or "dir"). Ids and times Obsidian or Brave make up are left as they are: both
/// runs see none of those apps.
fn tree(home: &Path, clone: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut stack = vec![home.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            let p = e.path();
            let rel = p.strip_prefix(home).unwrap().to_string_lossy().into_owned();
            if rel == ".cache" || rel == "code" {
                continue;
            }
            let kind = e.file_type().unwrap();
            let what = if kind.is_symlink() {
                // Each points into its own clone: compare where in it.
                let target = std::fs::canonicalize(&p).unwrap();
                format!(
                    "link {}",
                    target.strip_prefix(clone).unwrap_or(&target).display()
                )
            } else if kind.is_dir() {
                stack.push(p.clone());
                "dir".into()
            } else {
                let text = std::fs::read(&p).unwrap();
                let text =
                    String::from_utf8_lossy(&text).replace(&*home.to_string_lossy(), "<home>");
                format!("file {text}")
            };
            out.insert(rel, what);
        }
    }
    out
}

#[test]
fn installs_the_same_as_install_sh() {
    let t = tempfile::tempdir().unwrap();
    let path = path_with_only_the_tools(&t.path().join("bin"));
    let (a, b) = (t.path().join("bash-home"), t.path().join("rust-home"));
    let (clone_a, clone_b) = (
        a.join("code/github/dotfiles"),
        b.join("code/github/dotfiles"),
    );
    for (home, clone) in [(&a, &clone_a), (&b, &clone_b)] {
        std::fs::create_dir_all(home).unwrap();
        clone_to(clone);
        std::fs::write(home.join(".bashrc"), "mine\n").unwrap(); // kept as .orig
    }
    let env = |c: &mut Command, home: &Path| {
        c.env_clear()
            .env("HOME", home)
            .env("PATH", &path)
            .env("NO_COLOR", "1")
            .env("DOT_PLAIN", "1")
            .env("DOTFILES_GIT_NAME", "Test Name")
            .env("DOTFILES_GIT_EMAIL", "test@example.invalid")
            .env("WEEKLY_JOB", t.path().join("no-weekly-job"));
    };

    let mut bash = Command::new(clone_a.join("bin/install.sh"));
    bash.arg("--yes");
    env(&mut bash, &a);
    let out = bash.output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(
        out.status.success(),
        "install.sh failed:\n{said}{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // The Rust one, in a child process with the same environment (its own HOME and PATH).
    let mut rust = Command::new(std::env::current_exe().unwrap());
    rust.args([
        "--exact",
        "rust_install_in_this_environment",
        "--nocapture",
        "--include-ignored",
    ]);
    env(&mut rust, &b);
    rust.env("DOT_TEST_INSTALL_INTO", &b);
    let out = rust.output().unwrap();
    assert!(
        out.status.success(),
        "dot install failed:\n{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    let (by_bash, by_rust) = (tree(&a, &clone_a), tree(&b, &clone_b));
    assert_eq!(by_rust, by_bash);
    // Not the same by doing nothing.
    assert!(
        by_rust
            .get(".bashrc")
            .is_some_and(|l| l.starts_with("link "))
    );
    assert_eq!(
        by_rust.get(".bashrc.orig").map(String::as_str),
        Some("file mine\n")
    );
    assert!(
        by_rust.contains_key(".config/git/user.gitconfig"),
        "{by_rust:#?}"
    );
    assert!(by_rust.contains_key(".local/state/dotfiles/added"));
    // App settings put back, binary ones too (qBittorrent's theme is a zip).
    assert!(
        by_rust.contains_key(".config/mimeapps.list"),
        "{by_rust:#?}"
    );
    assert!(by_rust.contains_key(".config/qBittorrent/themes/catppuccin-mocha.qbtheme"));
    // And both set the secret check in their clone.
    for clone in [&clone_a, &clone_b] {
        let hooks = Command::new("git")
            .arg("-C")
            .arg(clone)
            .args(["config", "core.hooksPath"])
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&hooks.stdout).trim(),
            clone.join(".githooks").to_string_lossy()
        );
    }
}

/// Runs dot install into DOT_TEST_INSTALL_INTO; only as the child process above.
#[test]
#[ignore]
fn rust_install_in_this_environment() {
    let Some(home) = std::env::var_os("DOT_TEST_INSTALL_INTO").map(PathBuf::from) else {
        return;
    };
    let paths = Paths {
        dotfiles: home.join("code/github/dotfiles"),
        vault: home.join("Documents/Obsidian Vault"),
        home,
    };
    let ui = Recorder::default();
    let code = install::run(
        &paths,
        &ui,
        &install::Options {
            yes: true,
            ..install::Options::default()
        },
    );
    for e in ui.events() {
        println!("{e:?}");
    }
    assert_eq!(code, 0);
}
