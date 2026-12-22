//! dot push and dot pull, on real git repos: a stand-in GitHub (bare repos) for the
//! dotfiles and the notes, this computer's clones, and another computer's.

use dot_core::paths::Paths;
use dot_core::ui::{Answer, Event, Recorder};
use dot_core::{applied, pull, push};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// A clone with its own name and no signing (whatever your own git config says).
fn clone(remote: &Path, to: &Path) {
    git(
        remote.parent().unwrap(),
        &[
            "clone",
            "-q",
            remote.to_str().unwrap(),
            to.to_str().unwrap(),
        ],
    );
    for (k, v) in [
        ("user.name", "t"),
        ("user.email", "t@t"),
        ("commit.gpgsign", "false"),
    ] {
        git(to, &["config", k, v]);
    }
}

fn commit(dir: &Path, file: &str, text: &str, message: &str) {
    std::fs::create_dir_all(dir.join(file).parent().unwrap()).unwrap();
    std::fs::write(dir.join(file), text).unwrap();
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-qm", message]);
}

struct World {
    _t: tempfile::TempDir,
    paths: Paths,
    /// The other computer's clones of the dotfiles and the notes.
    other: PathBuf,
    other_notes: PathBuf,
}

fn world() -> World {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let home = root.join("home");
    let (dotfiles, vault) = (
        home.join("code/github/dotfiles"),
        home.join("Documents/Obsidian Vault"),
    );
    for (name, first) in [("dotfiles.git", "README.md"), ("notes.git", "note.md")] {
        git(root, &["init", "-q", "--bare", "-b", "main", name]);
        let seed = root.join(format!("seed-{name}"));
        clone(&root.join(name), &seed);
        commit(&seed, first, "first\n", "First");
        git(&seed, &["push", "-q", "origin", "HEAD"]);
    }
    std::fs::create_dir_all(vault.parent().unwrap()).unwrap();
    clone(&root.join("dotfiles.git"), &dotfiles);
    clone(&root.join("notes.git"), &vault);
    let (other, other_notes) = (root.join("other"), root.join("other-notes"));
    clone(&root.join("dotfiles.git"), &other);
    clone(&root.join("notes.git"), &other_notes);
    World {
        paths: Paths {
            home,
            dotfiles,
            vault,
        },
        other,
        other_notes,
        _t: t,
    }
}

fn opts(yes: bool) -> push::Options {
    push::Options {
        yes,
        ..push::Options::default()
    }
}

#[test]
fn push_commits_and_pushes_both_with_their_messages() {
    let w = world();
    std::fs::create_dir_all(w.paths.dotfiles.join("bash")).unwrap();
    std::fs::write(w.paths.dotfiles.join("bash/.bashrc"), "x").unwrap();
    std::fs::write(w.paths.vault.join("today.md"), "notes").unwrap();
    let ui = Recorder::default();
    assert_eq!(push::run(&w.paths, &ui, &opts(true)), 0);
    git(&w.other, &["pull", "-q"]);
    git(&w.other_notes, &["pull", "-q"]);
    assert_eq!(
        git(&w.other, &["log", "-1", "--format=%s"]),
        "Update bash config"
    );
    assert_eq!(
        git(&w.other_notes, &["log", "-1", "--format=%s"]),
        "Update notes"
    );
    let messages = ui.messages();
    assert!(
        messages[0].starts_with("✔ ~/code/github/dotfiles saved to GitHub: "),
        "{messages:?}"
    );
    assert!(
        messages[1].starts_with("✔ notes saved to GitHub: "),
        "{messages:?}"
    );
}

#[test]
fn step_names_are_plain_when_shown() {
    let w = world();
    std::fs::write(w.paths.dotfiles.join("README.md"), "changed\n").unwrap();
    std::fs::write(w.paths.vault.join("today.md"), "notes").unwrap();
    let ui = Recorder::default();
    let with_snapshots = push::Options {
        snapshot: true,
        ..opts(true)
    };
    assert_eq!(push::run(&w.paths, &ui, &with_snapshots), 0);
    let pushed = ui.step_names();
    git(&w.other, &["pull", "-q"]);
    commit(&w.other, "o.txt", "x", "Other");
    git(&w.other, &["push", "-q"]);
    let ui = Recorder::default();
    assert_eq!(pull::run(&w.paths, &ui).code, 0);
    let names: Vec<_> = pushed.into_iter().chain(ui.step_names()).collect();
    // Asking GitHub, the snapshots, saving each repo, updating each repo.
    assert!(names.len() >= 7, "{names:?}");
    for n in names {
        assert!(dot_core::plain::is_plain(n.shown(true)), "{n:?}");
    }
}

#[test]
fn push_shows_what_it_would_save_and_asks_first() {
    let w = world();
    std::fs::write(w.paths.dotfiles.join("README.md"), "changed\n").unwrap();
    let ui = Recorder::answering(vec![Answer::Save("My own message".into())]);
    assert_eq!(push::run(&w.paths, &ui, &opts(false)), 0);
    let preview = ui
        .events()
        .into_iter()
        .find_map(|e| match e {
            Event::Preview(p) => Some(p),
            _ => None,
        })
        .unwrap();
    assert_eq!(preview.len(), 1); // the notes have nothing new
    assert_eq!(preview[0].message, "Update docs");
    assert_eq!(preview[0].files, [" M README.md"]);
    assert!(preview[0].diff.as_ref().unwrap().0.contains("+changed"));
    git(&w.other, &["pull", "-q"]);
    assert_eq!(
        git(&w.other, &["log", "-1", "--format=%s"]),
        "My own message"
    );
}

#[test]
fn push_cancelled_or_dry_run_commits_nothing() {
    let w = world();
    std::fs::write(w.paths.dotfiles.join("README.md"), "changed\n").unwrap();
    let ui = Recorder::answering(vec![Answer::Cancel]);
    assert_eq!(push::run(&w.paths, &ui, &opts(false)), 0);
    assert_eq!(ui.messages(), ["Nothing was saved."]);
    let dry = push::Options {
        dry_run: true,
        ..opts(true)
    };
    let ui = Recorder::default();
    assert_eq!(push::run(&w.paths, &ui, &dry), 0);
    assert!(ui.messages()[0].contains("Dry run"));
    assert_eq!(
        git(&w.paths.dotfiles, &["log", "-1", "--format=%s"]),
        "First"
    );
}

#[test]
fn push_with_nothing_to_save_says_so() {
    let w = world();
    let ui = Recorder::default();
    assert_eq!(push::run(&w.paths, &ui, &opts(true)), 0);
    assert_eq!(
        ui.messages(),
        ["✔ Nothing to save: everything is on GitHub"]
    );
}

#[test]
fn push_waits_for_pull_while_github_has_newer_commits() {
    let w = world();
    commit(&w.other, "a.txt", "a", "From the other computer");
    git(&w.other, &["push", "-q"]);
    std::fs::write(w.paths.dotfiles.join("README.md"), "mine\n").unwrap();
    let ui = Recorder::default();
    assert_eq!(push::run(&w.paths, &ui, &opts(true)), 1);
    assert_eq!(
        ui.messages(),
        [
            "✘ ~/code/github/dotfiles: GitHub has 1 commit this computer doesn't",
            "  Get them first: dot pull, then dot push"
        ]
    );
}

#[test]
fn push_wont_commit_when_not_on_a_branch() {
    let w = world();
    let head = git(&w.paths.dotfiles, &["rev-parse", "HEAD"]);
    git(
        &w.paths.dotfiles,
        &["-c", "advice.detachedHead=false", "checkout", "-q", &head],
    );
    let ui = Recorder::default();
    assert_eq!(push::run(&w.paths, &ui, &opts(true)), 1);
    assert!(ui.messages()[0].contains("isn't on a branch"));
}

#[test]
fn pull_fast_forwards_both_and_lists_the_commits() {
    let w = world();
    commit(&w.other, "setup/apt-packages.txt", "vlc\n", "Add VLC");
    git(&w.other, &["push", "-q"]);
    commit(&w.other_notes, "n.md", "n", "A note");
    git(&w.other_notes, &["push", "-q"]);
    let ui = Recorder::default();
    let pulled = pull::run(&w.paths, &ui);
    assert_eq!(pulled.code, 0);
    assert_eq!(pulled.changed, ["setup/apt-packages.txt"]);
    assert!(pulled.apps_changed());
    let m = ui.messages();
    assert_eq!(m[0], "✔ ~/code/github/dotfiles: 1 new commit(s)");
    assert!(
        m[1].starts_with("    ") && m[1].contains(" Add VLC ("),
        "{m:?}"
    );
    assert_eq!(m[2], "✔ notes: 1 new commit(s)");
    assert_eq!(git(&w.paths.vault, &["log", "-1", "--format=%s"]), "A note");
    // The window lists them by name, for each repo.
    let came: Vec<(bool, Vec<String>)> = pulled
        .repos
        .iter()
        .map(|r| match &r.got {
            pull::Got::Came(c) => (r.notes, c.iter().map(|c| c.subject.clone()).collect()),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        came,
        [
            (false, vec!["Add VLC".to_owned()]),
            (true, vec!["A note".to_owned()])
        ]
    );
    let pull::Got::Came(c) = &pulled.repos[0].got else {
        unreachable!()
    };
    assert!(c[0].when.contains("ago"), "{c:?}");
}

#[test]
fn pull_with_nothing_new_changes_nothing() {
    let w = world();
    let ui = Recorder::default();
    let pulled = pull::run(&w.paths, &ui);
    assert_eq!(
        pulled,
        pull::Pulled {
            code: 0,
            changed: vec![],
            repos: vec![
                pull::RepoPulled {
                    notes: false,
                    got: pull::Got::UpToDate
                },
                pull::RepoPulled {
                    notes: true,
                    got: pull::Got::UpToDate
                },
            ],
        }
    );
    assert_eq!(
        ui.messages(),
        [
            "✔ ~/code/github/dotfiles is up to date",
            "✔ notes is up to date"
        ]
    );
}

#[test]
fn pull_never_merges_and_says_how_to_go_on() {
    let w = world();
    commit(&w.other, "a.txt", "theirs", "Theirs");
    git(&w.other, &["push", "-q"]);
    commit(&w.paths.dotfiles, "b.txt", "mine", "Mine");
    let ui = Recorder::default();
    let pulled = pull::run(&w.paths, &ui);
    assert_eq!(pulled.code, 1);
    assert_eq!(
        pulled.repos[0].got,
        pull::Got::Failed("this computer has its own new commits too".into())
    );
    let m = ui.messages();
    assert!(
        m.iter()
            .any(|l| l.contains("couldn't get the changes for ~/code/github/dotfiles")),
        "{m:?}"
    );
    assert!(
        m.iter()
            .any(|l| l.contains("git -C ~/code/github/dotfiles pull --rebase")),
        "{m:?}"
    );
    assert_eq!(
        git(&w.paths.dotfiles, &["log", "-1", "--format=%s"]),
        "Mine"
    );
}

#[test]
fn pull_puts_a_release_checkout_back_on_main() {
    let w = world();
    let head = git(&w.paths.dotfiles, &["rev-parse", "HEAD"]);
    git(
        &w.paths.dotfiles,
        &["-c", "advice.detachedHead=false", "checkout", "-q", &head],
    );
    assert_eq!(pull::run(&w.paths, &Recorder::default()).code, 0);
    assert_eq!(
        git(&w.paths.dotfiles, &["symbolic-ref", "--short", "HEAD"]),
        "main"
    );
}

/// Another computer changed a file that has unsaved changes here: the way on that it gives
/// works, and the reason is the real one (once, it said this computer had new commits).
#[test]
fn pull_over_unsaved_changes_says_so_and_how_to_go_on() {
    let w = world();
    commit(&w.other, "README.md", "first\ntheirs\n", "Theirs");
    git(&w.other, &["push", "-q"]);
    std::fs::write(w.paths.dotfiles.join("README.md"), "mine\nfirst\n").unwrap();
    let ui = Recorder::default();
    let pulled = pull::run(&w.paths, &ui);
    assert_eq!(
        pulled.repos[0].got,
        pull::Got::Failed("unsaved changes here are in the way".into())
    );
    let m = ui.messages();
    assert!(
        m.iter().any(|l| l.contains("pull --rebase --autostash")),
        "{m:?}"
    );
    // Nothing here was touched.
    assert_eq!(
        std::fs::read_to_string(w.paths.dotfiles.join("README.md")).unwrap(),
        "mine\nfirst\n"
    );
}

/// Files git couldn't put together (<<<<<<< in them) are never saved to GitHub.
#[test]
fn push_never_saves_a_conflict() {
    let w = world();
    commit(&w.other, "README.md", "theirs\n", "Theirs");
    git(&w.other, &["push", "-q"]);
    std::fs::write(w.paths.dotfiles.join("README.md"), "mine\n").unwrap();
    git(
        &w.paths.dotfiles,
        &["pull", "-q", "--rebase", "--autostash"],
    );
    let text = std::fs::read_to_string(w.paths.dotfiles.join("README.md")).unwrap();
    assert!(text.contains("<<<<<<<"), "{text}");
    let ui = Recorder::default();
    assert_eq!(push::run(&w.paths, &ui, &opts(true)), 1);
    let m = ui.messages();
    assert!(m.iter().any(|l| l.contains("README.md")), "{m:?}");
    git(&w.other, &["pull", "-q"]);
    assert_eq!(
        std::fs::read_to_string(w.other.join("README.md")).unwrap(),
        "theirs\n"
    );
}

/// With the snapshots refreshed first, as dot push does.
fn fresh(yes: bool) -> push::Options {
    push::Options {
        snapshot: true,
        ..opts(yes)
    }
}

/// A computer with only Claude Code's settings chosen (a snapshot made from one file in the
/// home folder, so nothing else of the computer the test runs on is read), both up to date.
fn with_a_setting(text: &str) -> (World, PathBuf) {
    let w = world();
    let here = w.paths.home.join(".claude/settings.json");
    for (f, t) in [
        (w.paths.choices_file(), "claude-md\n"),
        (here.clone(), text),
    ] {
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, t).unwrap();
    }
    std::fs::create_dir_all(w.paths.setup().join("apps")).unwrap();
    assert_eq!(push::run(&w.paths, &Recorder::default(), &fresh(true)), 0);
    git(&w.other, &["pull", "-q"]);
    assert_eq!(
        std::fs::read_to_string(w.other.join(SETTING)).unwrap(),
        text
    );
    (w, here)
}

const SETTING: &str = "setup/apps/claude-settings.json";
const SMALL: &str = "{\n  \"dock\": \"small\"\n}\n";
const BIG: &str = "{\n  \"dock\": \"big\"\n}\n";
const MINE: &str = "{\n  \"dock\": \"mine\"\n}\n";

/// Another computer's change, got but not applied here, isn't undone by a save from here: it
/// says what it left out. Once applied, changes here are saved again.
#[test]
fn a_save_leaves_out_what_another_computer_changed_until_its_applied() {
    // By dot pull, and by the command dot suggests when that can't.
    for by_hand in [false, true] {
        let (w, here) = with_a_setting(SMALL);
        commit(&w.other, SETTING, BIG, "Big");
        git(&w.other, &["push", "-q"]);
        if by_hand {
            let args = ["pull", "-q", "--rebase", "--autostash"];
            git(&w.paths.dotfiles, &args);
        } else {
            assert_eq!(pull::run(&w.paths, &Recorder::default()).code, 0);
        }
        // Twice: the first save's own commit doesn't make it count as applied.
        for n in ["1", "2"] {
            std::fs::write(w.paths.dotfiles.join("README.md"), n).unwrap();
            let ui = Recorder::default();
            assert_eq!(push::run(&w.paths, &ui, &fresh(true)), 0);
            let m = ui.messages();
            assert!(
                m.iter()
                    .any(|l| l.contains("left out") && l.contains("Claude Code settings")),
                "{m:?}"
            );
            git(&w.other, &["pull", "-q"]);
            assert_eq!(
                std::fs::read_to_string(w.other.join("README.md")).unwrap(),
                n
            );
            assert_eq!(std::fs::read_to_string(w.other.join(SETTING)).unwrap(), BIG);
        }
        // Applied (as dot install does), then changed here.
        std::fs::write(&here, BIG).unwrap();
        applied::record(&w.paths, &["apps/claude-settings.json"]);
        for text in [MINE, SMALL] {
            std::fs::write(&here, text).unwrap();
            let ui = Recorder::default();
            assert_eq!(push::run(&w.paths, &ui, &fresh(true)), 0);
            assert!(!ui.messages().iter().any(|l| l.contains("left out")));
            git(&w.other, &["pull", "-q"]);
            assert_eq!(
                std::fs::read_to_string(w.other.join(SETTING)).unwrap(),
                text
            );
        }
    }
}

/// Changes only made here are saved as before: after a save you said no to, after its files
/// were put back by hand, and when you committed them yourself.
#[test]
fn a_save_never_leaves_out_this_computers_own_changes() {
    let (w, here) = with_a_setting(SMALL);
    let no = fresh(false); // (Recorder answers Cancel)
    std::fs::write(&here, MINE).unwrap();
    assert_eq!(push::run(&w.paths, &Recorder::default(), &no), 0);
    assert_eq!(
        std::fs::read_to_string(w.paths.dotfiles.join(SETTING)).unwrap(),
        MINE
    );
    git(&w.paths.dotfiles, &["checkout", "-q", "--", "setup"]);
    assert_eq!(push::run(&w.paths, &Recorder::default(), &no), 0);
    git(&w.paths.dotfiles, &["commit", "-qam", "By hand"]);
    assert_eq!(push::run(&w.paths, &Recorder::default(), &fresh(true)), 0);
    std::fs::write(&here, BIG).unwrap();
    let ui = Recorder::default();
    assert_eq!(push::run(&w.paths, &ui, &fresh(true)), 0);
    assert!(
        !ui.messages().iter().any(|l| l.contains("left out")),
        "{:?}",
        ui.messages()
    );
    git(&w.other, &["pull", "-q"]);
    assert_eq!(std::fs::read_to_string(w.other.join(SETTING)).unwrap(), BIG);
}
