//! dot pull: gets what you saved on another computer, for the dotfiles and your notes. It
//! only fast-forwards: it never merges or overwrites anything. Applying what came down
//! (dot install, dot apps) is the caller's: the terminal asks, the window offers buttons.
//! The same as cmd_pull in the bash dot.

use crate::git;
use crate::paths::Paths;
use crate::repo;
use crate::ui::{self, Event, Outcome, Ui};
use std::path::Path;
use std::process::Command;

/// How long to wait for GitHub, in seconds (longer than push: this one downloads).
const FETCH_TIMEOUT: u32 = 120;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pulled {
    /// The exit code: 0 worked (or nothing new), 1 the dotfiles couldn't be pulled.
    pub code: u8,
    /// The dotfiles' files that changed: dot install applies them.
    pub changed: Vec<String>,
    /// How each repo went, the dotfiles first (the window lists what came in by name).
    pub repos: Vec<RepoPulled>,
}

/// How one repo's pull went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoPulled {
    /// The notes (else the dotfiles).
    pub notes: bool,
    pub got: Got,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Got {
    /// Nothing new on GitHub.
    UpToDate,
    /// These commits came down, newest first.
    Came(Vec<Commit>),
    /// It couldn't be pulled: why ("couldn't reach GitHub").
    Failed(String),
}

/// A commit that came down: its subject, and when it was made ("2 hours ago").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub subject: String,
    pub when: String,
}

impl Pulled {
    /// Did the app list change, so dot apps has something new to install?
    pub fn apps_changed(&self) -> bool {
        self.changed
            .iter()
            .any(|f| f == "site/apps.json" || f == "setup/apt-packages.txt")
    }
}

pub fn run(paths: &Paths, ui: &dyn Ui) -> Pulled {
    let failed = Pulled {
        code: 1,
        changed: Vec::new(),
        repos: Vec::new(),
    };
    let dotfiles = &paths.dotfiles;
    let Some(start) = git::head(dotfiles) else {
        ui.event(Event::Error(format!(
            "{} isn't a git repository",
            paths.name(dotfiles)
        )));
        return failed;
    };
    // Set up from a release by an older bootstrap.sh (not on a branch): back to main.
    if !git::on_branch(dotfiles) {
        let mut c = Command::new("git");
        c.arg("-C")
            .arg(dotfiles)
            .args(["checkout", "--quiet", "main"]);
        if !ui::run(ui, c).is_ok_and(|s| s.success()) {
            return failed;
        }
    }
    let repos = repo::repos(paths);
    ui.event(Event::Begin {
        id: "fetch".into(),
        label: "Ask GitHub what's new".into(),
        plain: None,
    });
    let reached = repo::fetch(&repos, FETCH_TIMEOUT);
    ui.event(Event::End {
        id: "fetch".into(),
        outcome: if reached.iter().all(|r| *r) {
            Outcome::Done
        } else {
            Outcome::Failed("couldn't reach GitHub".into())
        },
    });
    // Before anything new comes in: what's here now counts as applied, the first time.
    crate::applied::waiting(paths);
    let mut dotfiles_failed = false;
    let mut pulled = Vec::new();
    for (dir, reached) in repos.iter().zip(reached) {
        let got = pull_repo(paths, dir, reached, ui);
        if dir == dotfiles && matches!(got, Got::Failed(_)) {
            dotfiles_failed = true;
        }
        pulled.push(RepoPulled {
            notes: *dir == paths.vault,
            got,
        });
    }
    if dotfiles_failed {
        return Pulled {
            repos: pulled,
            ..failed
        };
    }
    let changed = match git::head(dotfiles) {
        Some(now) if now != start => {
            git::output(dotfiles, &["diff", "--name-only", &start, "HEAD"])
                .map(|s| s.lines().map(str::to_owned).collect())
                .unwrap_or_default()
        }
        _ => Vec::new(),
    };
    Pulled {
        code: 0,
        changed,
        repos: pulled,
    }
}

/// Fast-forwards one repo to what GitHub has (fetched already): the commits that came down,
/// nothing if it was up to date, or why it couldn't.
fn pull_repo(paths: &Paths, dir: &Path, reached: bool, ui: &dyn Ui) -> Got {
    let name = paths.name(dir);
    let id = format!("pull {name}");
    ui.event(Event::Begin {
        id: id.clone(),
        label: format!("Update {name}"),
        plain: Some(
            if dir == paths.vault {
                "Update your notes"
            } else {
                "Update your settings"
            }
            .into(),
        ),
    });
    let fail = |why: &str| {
        ui.event(Event::End {
            id: id.clone(),
            outcome: Outcome::Failed(why.into()),
        });
        Got::Failed(why.into())
    };
    let Some(before) = git::head(dir) else {
        return fail("not a git repository");
    };
    if !reached {
        ui.event(Event::Error(format!(
            "couldn't reach GitHub for {name} (offline?)"
        )));
        return fail("couldn't reach GitHub");
    }
    let mut c = Command::new("git");
    c.arg("-C").arg(dir).args([
        "-c",
        "advice.diverging=false",
        "merge",
        "--ff-only",
        "--quiet",
        "@{u}",
    ]);
    if !ui::run(ui, c).is_ok_and(|s| s.success()) {
        ui.event(Event::Error(format!(
            "couldn't get the changes for {name} (see above)"
        )));
        // Its own commits, or unsaved changes to a file that changed on GitHub too. dot push
        // can't go first (GitHub has something new), so the way on is the same: --autostash
        // puts unsaved changes back on top.
        ui.event(Event::Hint(format!(
            "To put this computer's changes on top of GitHub's: git -C {} pull --rebase --autostash, then dot push",
            paths.tilde(dir)
        )));
        return fail(if repo::ahead(dir) == 0 && git::has_changes(dir) {
            "unsaved changes here are in the way"
        } else {
            "this computer has its own new commits too"
        });
    }
    let after = git::head(dir).unwrap_or_default();
    if after == before {
        ui.event(Event::End {
            id,
            outcome: Outcome::Done,
        });
        ui.event(Event::Done(format!("{name} is up to date")));
        return Got::UpToDate;
    }
    let range = format!("{before}..{after}");
    let count = git::output(dir, &["rev-list", "--count", &range]).unwrap_or_default();
    let log = git::output(
        dir,
        &["--no-pager", "log", "--format=    %h %s (%cr)", &range],
    )
    .unwrap_or_default();
    ui.event(Event::End {
        id,
        outcome: Outcome::Done,
    });
    ui.event(Event::Done(format!(
        "{name}: {} new commit(s)",
        count.trim()
    )));
    ui.event(Event::Text(log.trim_end().to_owned()));
    // The same commits again, for the window: a unit separator can't be in a subject.
    let commits = git::output(dir, &["--no-pager", "log", "--format=%s%x1f%cr", &range])
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let (subject, when) = l.split_once('\u{1f}')?;
            Some(Commit {
                subject: subject.to_owned(),
                when: when.to_owned(),
            })
        })
        .collect();
    Got::Came(commits)
}
