//! What a setup step (dot install's, and later the others') has to hand: where things are,
//! what was chosen, the Ui, and whether it's a dry run. In a dry run a step says what it
//! would change ("would run: …") and changes nothing, but downloads are still made and
//! checked, the point of GitHub's dry runs. The same as run, run_quiet and did in lib.sh.

use crate::choices::Choices;
use crate::paths::Paths;
use crate::ui::{self, Event, Ui};
use std::path::Path;
use std::process::{Command, Stdio};

pub struct Ctx<'a> {
    pub paths: &'a Paths,
    pub choices: &'a Choices,
    pub ui: &'a dyn Ui,
    pub dry_run: bool,
}

impl Ctx<'_> {
    /// A line inside the step.
    pub fn line(&self, text: impl Into<String>) {
        self.ui.event(Event::Line(text.into()));
    }

    /// What the step just changed: silent in a dry run, where its "would …" lines say it.
    pub fn did(&self, text: impl Into<String>) {
        if !self.dry_run {
            self.line(text);
        }
    }

    pub fn warn(&self, text: impl Into<String>) {
        self.ui.event(Event::Warn(text.into()));
    }

    /// Runs a command, its output shown; in a dry run only says it would. True if it worked.
    pub fn run(&self, command: Command) -> bool {
        if self.dry_run {
            self.line(format!("would run: {}", shown(&command)));
            return true;
        }
        ui::run(self.ui, command).is_ok_and(|s| s.success())
    }

    /// The same, without the command's own output.
    pub fn run_quiet(&self, mut command: Command) -> bool {
        if self.dry_run {
            return self.run(command);
        }
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }

    /// A path with ~ for the home folder, for messages.
    pub fn tilde(&self, path: &Path) -> String {
        self.paths.tilde(path)
    }
}

/// A command as you'd type it: its program and arguments, with spaces between.
pub fn shown(command: &Command) -> String {
    std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|a| a.to_string_lossy())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Is a program installed (on PATH)?
pub fn have(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|dir| {
            let p = dir.join(program);
            p.is_file()
                && std::fs::metadata(&p).is_ok_and(|m| {
                    std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o111 != 0
                })
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::Recorder;

    #[test]
    fn a_dry_run_says_what_it_would_run_and_runs_nothing() {
        let t = tempfile::tempdir().unwrap();
        let paths = Paths {
            home: t.path().into(),
            dotfiles: t.path().join("d"),
            vault: t.path().join("v"),
        };
        let ui = Recorder::default();
        let ctx = Ctx {
            paths: &paths,
            choices: &Choices::default(),
            ui: &ui,
            dry_run: true,
        };
        let mut c = Command::new("touch");
        c.arg(t.path().join("made"));
        assert!(ctx.run(c));
        ctx.did("not shown in a dry run");
        assert!(!t.path().join("made").exists());
        assert_eq!(
            ui.events(),
            [Event::Line(format!(
                "would run: touch {}",
                t.path().join("made").display()
            ))]
        );
    }

    #[test]
    fn programs_on_path() {
        assert!(have("sh"));
        assert!(!have("surely-not-a-program-here"));
    }
}
