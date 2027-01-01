//! dot push: saves this computer's settings and your notes to GitHub. Refreshes the
//! snapshots in setup/ first, shows what will be saved, and asks before committing and
//! pushing. The same as cmd_push in the bash dot. Each system gives [`run`] what refreshes
//! its own saved settings.

use crate::git;
use crate::paths::Paths;
use crate::repo;
use crate::ui::{self, Answer, Change, Event, Outcome, Preview, Question, Ui};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Only show what would be saved.
    pub dry_run: bool,
    /// Refresh the snapshots in setup/ first (ubuntu/snapshot.rs on Ubuntu).
    pub snapshot: bool,
    /// Don't ask.
    pub yes: bool,
    /// The dotfiles' commit message. Empty: one that says what changed.
    pub message: String,
}

/// How long to wait for GitHub before saying it's offline, in seconds.
const FETCH_TIMEOUT: u32 = 10;

/// How a system's refresh of setup/ went (`write` in ubuntu/snapshot.rs on Ubuntu).
#[derive(Debug)]
pub struct Written {
    /// Err if a snapshot couldn't be written (it's left as it was), saying which. The others
    /// are written anyway.
    pub result: Result<(), String>,
    /// Left as saved, because another computer's version isn't applied here yet
    /// ([`applied`](crate::applied)): by their path in setup/.
    pub waiting: Vec<&'static str>,
}

/// Saves to GitHub. The exit code: 0 saved (or nothing to save, or cancelled), 1 failed.
pub fn run(paths: &Paths, ui: &dyn Ui, o: &Options, refresh: fn(&Paths, &Path) -> Written) -> u8 {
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
            Outcome::Skipped("couldn't reach GitHub: offline?".into())
        },
    });
    for dir in &repos {
        if !ready(paths, dir, ui) {
            return 1;
        }
    }
    if o.snapshot {
        snapshot(paths, ui, refresh);
    }

    let todo: Vec<&PathBuf> = repos
        .iter()
        .filter(|d| repo::status(d, String::new()).unsaved)
        .collect();
    if todo.is_empty() {
        ui.event(Event::Done(
            "Nothing to save: everything is on GitHub".into(),
        ));
        return 0;
    }
    let mut message = if o.message.is_empty() {
        git::auto_message(&git::changed_files(&paths.dotfiles))
    } else {
        o.message.clone()
    };
    ui.event(Event::Preview(
        todo.iter().map(|d| preview(paths, d, &message)).collect(),
    ));
    if o.dry_run {
        ui.event(Event::Hint(
            "Dry run: nothing was committed. To save it: dot push".into(),
        ));
        return 0;
    }
    if !o.yes {
        match ui.ask(Question::Save {
            message: message.clone(),
        }) {
            Answer::Save(m) if !m.trim().is_empty() => message = m.trim().to_owned(),
            Answer::Save(_) | Answer::Yes => {}
            Answer::Cancel | Answer::No | Answer::Identity(..) | Answer::Picked(..) => {
                ui.event(Event::Text("Nothing was saved.".into()));
                return 0;
            }
        }
    }
    let mut code = 0;
    for dir in todo {
        let message = if *dir == paths.vault {
            "Update notes"
        } else {
            &message
        };
        if !save(paths, dir, message, ui) {
            code = 1;
        }
    }
    code
}

/// Can it be pushed? Not when it isn't on a branch, has a conflict to settle (committing it
/// would save both versions, <<<<<<< and all), or GitHub has commits it doesn't.
fn ready(paths: &Paths, dir: &Path, ui: &dyn Ui) -> bool {
    let name = paths.name(dir);
    if !git::on_branch(dir) {
        ui.event(Event::Error(format!(
            "{name} isn't on a branch, so it can't take new commits"
        )));
        ui.event(Event::Hint(
            "Get it back on main: dot pull, then dot push".into(),
        ));
        return false;
    }
    let conflicts = git::conflicts(dir);
    if !conflicts.is_empty() {
        ui.event(Event::Error(format!(
            "{name} has a conflict to settle first: {}",
            conflicts.join(", ")
        )));
        ui.event(Event::Hint(format!(
            "Keep the lines you want in each (without <<<<<<<, ======= and >>>>>>>), then: git -C {} add -A, and dot push",
            paths.tilde(dir)
        )));
        return false;
    }
    let behind = repo::behind(dir);
    if behind > 0 {
        let s = if behind > 1 { "s" } else { "" };
        ui.event(Event::Error(format!(
            "{name}: GitHub has {behind} commit{s} this computer doesn't"
        )));
        ui.event(Event::Hint(
            "Get them first: dot pull, then dot push".into(),
        ));
        return false;
    }
    true
}

/// Refreshes the snapshots in setup/ with the system's `refresh`. If one couldn't be, it
/// says so and carries on: that snapshot is left as it was.
fn snapshot(paths: &Paths, ui: &dyn Ui, refresh: fn(&Paths, &Path) -> Written) {
    ui.event(Event::Begin {
        id: "snapshot".into(),
        label: "Refresh the snapshots".into(),
        plain: Some("Gather your latest settings".into()),
    });
    let written = refresh(paths, &paths.setup());
    if let Err(why) = &written.result {
        ui.event(Event::Line(why.clone()));
    }
    if written.result.is_ok() {
        ui.event(Event::End {
            id: "snapshot".into(),
            outcome: Outcome::Done,
        });
    } else {
        let why = "a snapshot couldn't be refreshed, so it was left as it was";
        ui.event(Event::End {
            id: "snapshot".into(),
            outcome: Outcome::Failed(why.into()),
        });
        ui.event(Event::Warn(why.into()));
    }
    if !written.waiting.is_empty() {
        ui.event(Event::Warn(left_out(&written.waiting)));
        let how = if ui.captures_output() {
            APPLY_IN_THE_WINDOW
        } else {
            "To save this computer's own version, apply theirs first (dot install), then change it"
        };
        ui.event(Event::Hint(how.into()));
    }
}

const APPLY_IN_THE_WINDOW: &str =
    "To save this computer's own version, apply theirs first (Health offers it), then change it.";

/// What a save leaves out, and why.
pub(crate) fn left_out(waiting: &[&str]) -> String {
    format!(
        "left out of this save, as another computer changed them and they aren't applied here yet: {}",
        crate::applied::names(waiting)
    )
}

fn preview(paths: &Paths, dir: &Path, message: &str) -> Preview {
    let is_notes = dir == paths.vault;
    Preview {
        name: paths.name(dir),
        message: if is_notes { "Update notes" } else { message }.to_owned(),
        files: git::status_short(dir),
        diff: (!is_notes).then(|| {
            (
                git::diff_head(dir),
                format!("git -C {} diff", paths.tilde(dir)),
            )
        }),
        changes: git::changes(dir, !is_notes)
            .into_iter()
            .map(|c| Change {
                name: git::change_name(&c.path, is_notes),
                ..c
            })
            .collect(),
    }
}

/// Commits what's changed (if anything), and pushes.
fn save(paths: &Paths, dir: &Path, message: &str, ui: &dyn Ui) -> bool {
    let name = paths.name(dir);
    let id = format!("save {name}");
    ui.event(Event::Begin {
        id: id.clone(),
        label: format!("Save {name}"),
        plain: Some(
            if dir == paths.vault {
                "Save your notes"
            } else {
                "Save your settings"
            }
            .into(),
        ),
    });
    let fail = |what: &str| {
        let why = format!("{name}: couldn't {what} (see above)");
        ui.event(Event::End {
            id: id.clone(),
            outcome: Outcome::Failed(format!("couldn't {what}")),
        });
        ui.event(Event::Error(why));
        false
    };
    let git_run = |args: &[&str]| {
        let mut c = Command::new("git");
        c.arg("-C").arg(dir).args(args);
        ui::run(ui, c).is_ok_and(|s| s.success())
    };
    if git::has_changes(dir) {
        let commit = || git_run(&["add", "-A"]) && git_run(&["commit", "-q", "-m", message]);
        let committed = if dir == paths.dotfiles {
            crate::applied::through_a_commit(paths, commit)
        } else {
            commit()
        };
        if !committed {
            return fail("commit");
        }
    }
    if !git_run(&["push", "-q"]) {
        return fail("push");
    }
    let last = git::output(dir, &["log", "--format=%h %s", "-1"]).unwrap_or_default();
    ui.event(Event::End {
        id,
        outcome: Outcome::Done,
    });
    // The window finds the commit in this line ("… saved to GitHub: <hash> <subject>").
    ui.event(Event::Done(format!(
        "{name} saved to GitHub: {}",
        last.trim()
    )));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window's Plain mode shows only plain words (the rest goes under Details).
    #[test]
    fn what_a_save_leaves_out_is_said_in_plain_words() {
        let all = left_out(&crate::applied::UNITS);
        assert!(crate::plain::is_plain(&all), "{all}");
        assert!(crate::plain::is_plain(APPLY_IN_THE_WINDOW));
    }
}
