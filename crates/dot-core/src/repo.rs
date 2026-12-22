//! Where the dotfiles and the notes stand against GitHub: saved, unsaved, or behind. From
//! what this computer last heard from GitHub. [`fetch`] asks GitHub first.
//! (repo_line, next_step and repo_state in the bash dot and bin/lib.sh before the app.)

use crate::git;
use crate::paths::Paths;
use crate::style::Style;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// Everything is on GitHub, and when it was last pushed ("3 hours ago"), if known.
    Saved { last_push: Option<String> },
    /// GitHub has this many commits this computer doesn't.
    Behind(u32),
    /// This many files changed and not committed.
    Unsaved(u32),
    /// This many commits not pushed yet.
    Ahead(u32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub dir: PathBuf,
    /// As dot shows it: "~/code/github/dotfiles", "notes".
    pub name: String,
    pub state: State,
    /// Changed files (or unpushed commits) besides what `state` says: a repo that's behind
    /// can have unsaved changes too.
    pub unsaved: bool,
}

impl Status {
    pub fn is_saved(&self) -> bool {
        matches!(self.state, State::Saved { .. })
    }

    /// What the status line says after the name.
    pub fn text(&self) -> String {
        match self.next_step() {
            Some(next) => format!("{} → dot {next}", self.summary()),
            None => self.summary(),
        }
    }

    /// Where it stands, without what to type: "3 unsaved changes".
    pub fn summary(&self) -> String {
        let s = |n: u32| if n == 1 { "" } else { "s" };
        match &self.state {
            State::Saved { last_push: None } => "saved".into(),
            State::Saved {
                last_push: Some(when),
            } => format!("saved · last push {when}"),
            State::Behind(n) => format!("{n} new commit{} on GitHub", s(*n)),
            State::Unsaved(n) => format!("{n} unsaved change{}", s(*n)),
            State::Ahead(n) => format!("{n} commit{} not on GitHub yet", s(*n)),
        }
    }

    /// `summary`, for someone who doesn't know git: "3 new changes from your other computers".
    pub fn plain_summary(&self) -> String {
        let s = |n: u32| if n == 1 { "" } else { "s" };
        match &self.state {
            State::Saved { .. } => "saved".into(),
            State::Behind(n) => format!("{n} new change{} from your other computers", s(*n)),
            State::Unsaved(n) => format!("{n} unsaved change{}", s(*n)),
            State::Ahead(n) => format!("{n} change{} saved here, not sent yet", s(*n)),
        }
    }

    /// The command that brings it level with GitHub: "pull", "push", or none when it's saved.
    pub fn next_step(&self) -> Option<&'static str> {
        match self.state {
            State::Saved { .. } => None,
            State::Behind(_) => Some("pull"),
            State::Unsaved(_) | State::Ahead(_) => Some("push"),
        }
    }

    /// The status line, for the terminal: "✔ notes       saved · last push 2 days ago".
    pub fn line(&self, s: &Style) -> String {
        let mark = if self.is_saved() {
            format!("{}✔{}", s.ok, s.n)
        } else {
            format!("{}●{}", s.warn, s.n)
        };
        format!("{mark} {:<11} {}", self.name, self.text())
    }
}

/// The repos dot looks after: the dotfiles, and the notes if they're on this computer.
pub fn repos(paths: &Paths) -> Vec<PathBuf> {
    let mut dirs = vec![paths.dotfiles.clone()];
    if paths.vault.join(".git").is_dir() {
        dirs.push(paths.vault.clone());
    }
    dirs
}

/// Where each repo stands, from what this computer last heard from GitHub (no network).
pub fn statuses(paths: &Paths) -> Vec<Status> {
    repos(paths)
        .into_iter()
        .map(|dir| status(&dir, paths.name(&dir)))
        .collect()
}

/// Where one repo stands.
pub fn status(dir: &Path, name: String) -> Status {
    let changed = git::output(dir, &["status", "--porcelain"])
        .map(|o| o.lines().count() as u32)
        .unwrap_or(0);
    let behind = behind(dir);
    let ahead = ahead(dir);
    let state = if behind > 0 {
        State::Behind(behind)
    } else if changed > 0 {
        State::Unsaved(changed)
    } else if ahead > 0 {
        State::Ahead(ahead)
    } else {
        let last_push = git::output(dir, &["log", "-1", "--format=%cr", "@{u}"])
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        State::Saved { last_push }
    };
    Status {
        dir: dir.to_path_buf(),
        name,
        state,
        unsaved: changed > 0 || ahead > 0,
    }
}

/// The command that needs doing most: pull while GitHub has something new, then push while
/// anything is unsaved, else check.
pub fn next_step(statuses: &[Status]) -> &'static str {
    if statuses.iter().any(|s| matches!(s.state, State::Behind(_))) {
        "pull"
    } else if statuses.iter().any(|s| s.unsaved) {
        "push"
    } else {
        "check"
    }
}

/// Asks GitHub what's new for each repo, all at once, for `timeout_secs` at most, quietly.
/// Says for each whether it worked (not when offline, or for a repo without a remote, which
/// are left as they were).
pub fn fetch(dirs: &[PathBuf], timeout_secs: u32) -> Vec<bool> {
    std::thread::scope(|scope| {
        let fetches: Vec<_> = dirs
            .iter()
            .map(|dir| {
                scope.spawn(move || {
                    Command::new("timeout")
                        .arg(timeout_secs.to_string())
                        .args(["git", "-C"])
                        .arg(dir)
                        .args(["fetch", "--quiet"])
                        .env("GIT_TERMINAL_PROMPT", "0")
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status()
                        .is_ok_and(|s| s.success())
                })
            })
            .collect();
        fetches
            .into_iter()
            .map(|f| f.join().unwrap_or(false))
            .collect()
    })
}

/// How many commits GitHub has that this computer doesn't (as last heard).
pub fn behind(dir: &Path) -> u32 {
    count(dir, "HEAD..@{u}")
}

/// How many commits this computer has that GitHub doesn't (as last heard).
pub fn ahead(dir: &Path) -> u32 {
    count(dir, "@{u}..HEAD")
}

/// How many commits in a range, or 0 if it can't tell (no upstream, say).
fn count(dir: &Path, range: &str) -> u32 {
    git::output(dir, &["rev-list", "--count", range])
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_summaries() {
        let at = |state| Status {
            dir: PathBuf::new(),
            name: "x".into(),
            state,
            unsaved: false,
        };
        for (state, want) in [
            (State::Behind(3), "3 new changes from your other computers"),
            (State::Behind(1), "1 new change from your other computers"),
            (State::Unsaved(2), "2 unsaved changes"),
            (State::Ahead(1), "1 change saved here, not sent yet"),
            (
                State::Saved {
                    last_push: Some("2 days ago".into()),
                },
                "saved",
            ),
        ] {
            let got = at(state).plain_summary();
            assert_eq!(got, want);
            assert!(crate::plain::is_plain(&got), "{got}");
        }
    }

    fn run(dir: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success();
        assert!(ok, "git {args:?}");
    }

    /// A stand-in GitHub repo, and two computers' clones of it.
    fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let (remote, a, b) = (
            t.path().join("r.git"),
            t.path().join("a"),
            t.path().join("b"),
        );
        run(t.path(), &["init", "-q", "--bare", "-b", "main", "r.git"]);
        run(t.path(), &["clone", "-q", "r.git", "a"]);
        std::fs::write(a.join("f"), "1").unwrap();
        run(&a, &["add", "f"]);
        run(&a, &["commit", "-qm", "one"]);
        run(&a, &["push", "-q", "origin", "HEAD"]);
        run(t.path(), &["clone", "-q", remote.to_str().unwrap(), "b"]);
        (t, a, b)
    }

    fn state(dir: &Path) -> State {
        status(dir, "x".into()).state
    }

    #[test]
    fn a_fresh_clone_is_saved() {
        let (_t, a, _) = setup();
        assert!(matches!(state(&a), State::Saved { last_push: Some(_) }));
    }

    #[test]
    fn unsaved_then_ahead() {
        let (_t, a, _) = setup();
        std::fs::write(a.join("f"), "2").unwrap();
        std::fs::write(a.join("g"), "new").unwrap();
        assert_eq!(state(&a), State::Unsaved(2));
        run(&a, &["commit", "-qam", "two"]);
        assert_eq!(state(&a), State::Unsaved(1)); // g is still new
        run(&a, &["add", "g"]);
        run(&a, &["commit", "-qm", "three"]);
        assert_eq!(state(&a), State::Ahead(2));
    }

    #[test]
    fn behind_only_after_a_fetch_and_it_comes_first() {
        let (_t, a, b) = setup();
        std::fs::write(a.join("f"), "2").unwrap();
        run(&a, &["commit", "-qam", "two"]);
        run(&a, &["push", "-q"]);
        std::fs::write(b.join("local"), "x").unwrap();
        assert_eq!(state(&b), State::Unsaved(1)); // it hasn't heard from GitHub yet
        fetch(std::slice::from_ref(&b), 10);
        let s = status(&b, "b".into());
        assert_eq!(s.state, State::Behind(1));
        assert!(s.unsaved);
        assert_eq!(next_step(&[s]), "pull");
    }

    #[test]
    fn next_step_is_push_then_check() {
        let (_t, a, b) = setup();
        std::fs::write(a.join("f"), "2").unwrap();
        let both = |a: &Path, b: &Path| next_step(&[status(a, "a".into()), status(b, "b".into())]);
        assert_eq!(both(&a, &b), "push");
        run(&a, &["checkout", "-q", "--", "f"]);
        assert_eq!(both(&a, &b), "check");
    }

    #[test]
    fn a_folder_that_isnt_a_repo_counts_as_saved() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(state(t.path()), State::Saved { last_push: None });
    }

    #[test]
    fn status_lines() {
        let line = |state| {
            Status {
                dir: "/x".into(),
                name: "notes".into(),
                state,
                unsaved: false,
            }
            .line(&Style::PLAIN)
        };
        assert_eq!(
            line(State::Saved {
                last_push: Some("2 days ago".into())
            }),
            "✔ notes       saved · last push 2 days ago"
        );
        assert_eq!(
            line(State::Unsaved(1)),
            "● notes       1 unsaved change → dot push"
        );
        assert_eq!(
            line(State::Behind(3)),
            "● notes       3 new commits on GitHub → dot pull"
        );
        assert_eq!(
            line(State::Ahead(2)),
            "● notes       2 commits not on GitHub yet → dot push"
        );
    }
}
