//! Doing things as root, for a step (dot apps, and later the others): one of the helper's
//! ops (dot-privileged), however this run gets there.
//!
//! - A dry run says "would run: sudo …" and does nothing.
//! - Running as root already (GitHub's containers), the op is done right here.
//! - Otherwise the helper is started once, at the first op, and kept for the rest of the
//!   run: through sudo when it's signed in already (bootstrap.sh just used it, on a new
//!   computer), else through pkexec, so GNOME asks for your password once (in a terminal with
//!   no desktop, over SSH say, through sudo instead). Cancelling the password dialog fails that op and
//!   every later one, without asking again.
//! - Without the helper installed (the dot app's .deb), every op fails, saying how to get it.

use crate::step::have;
use crate::ui::{Event, Ui};
use dot_privileged::{Client, Event as HelperEvent, HELPER_PATH, Op};
use std::cell::RefCell;
use std::io::IsTerminal;
use std::path::PathBuf;
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
enum How {
    DryRun,
    /// Already root: no helper needed.
    Here,
    /// Start the helper with this program in front (pkexec, sudo), or none (tests).
    Helper {
        via: Option<&'static str>,
        helper: PathBuf,
    },
    /// No helper to start: why.
    Missing(String),
    /// For tests: each op answers with the next of these (then yes), and is recorded
    /// (unchecked: see run).
    #[cfg(test)]
    Scripted {
        answers: RefCell<std::collections::VecDeque<bool>>,
        ran: RefCell<Vec<String>>,
    },
}

pub struct Root {
    how: How,
    client: RefCell<Option<Client>>,
    /// Starting the helper failed (the password dialog was cancelled, say): why.
    failed: RefCell<Option<String>>,
}

impl Root {
    /// The right way for this run: see the module's notes.
    pub fn new(dry_run: bool) -> Root {
        let how = if dry_run {
            How::DryRun
        } else if dot_privileged::effective_uid() == 0 {
            How::Here
        } else if !std::path::Path::new(HELPER_PATH).is_file() {
            How::Missing(format!(
                "the dot app's root helper isn't installed ({HELPER_PATH}); install the app's .deb: bash ~/code/github/dotfiles/scripts/install-app.sh"
            ))
        } else {
            let desktop = ["WAYLAND_DISPLAY", "DISPLAY"]
                .iter()
                .any(|v| std::env::var_os(v).is_some_and(|s| !s.is_empty()));
            // sudo already signed in (just now, by bootstrap.sh on a new computer, or without a
            // password, as in dot vm's machine): sudo, not a second password in a dialog.
            let via =
                if sudo_ready() || (!desktop && std::io::stdin().is_terminal() && have("sudo")) {
                    "sudo"
                } else {
                    "pkexec"
                };
            How::Helper {
                via: Some(via),
                helper: HELPER_PATH.into(),
            }
        };
        Root::with(how)
    }

    /// A helper started as you, without pkexec (for tests: it refuses everything but Ping).
    pub fn unprivileged(helper: PathBuf) -> Root {
        Root::with(How::Helper { via: None, helper })
    }

    /// For tests: answers ops with these, in order (then yes), recording each (`ran`).
    #[cfg(test)]
    pub fn scripted(answers: &[bool]) -> Root {
        Root::with(How::Scripted {
            answers: RefCell::new(answers.iter().copied().collect()),
            ran: RefCell::default(),
        })
    }

    /// For tests: the ops a scripted Root was asked to do, as `sudo …` lines.
    #[cfg(test)]
    pub fn ran(&self) -> Vec<String> {
        match &self.how {
            How::Scripted { ran, .. } => ran.borrow().clone(),
            _ => Vec::new(),
        }
    }

    fn with(how: How) -> Root {
        Root {
            how,
            client: RefCell::default(),
            failed: RefCell::default(),
        }
    }

    pub fn is_dry_run(&self) -> bool {
        self.how == How::DryRun
    }

    /// Does an op as root, its output going to `ui` as it comes. True if it worked; if it
    /// didn't, a warning says why.
    pub fn run(&self, ui: &dyn Ui, op: Op) -> bool {
        let fail = |why: String| {
            ui.event(Event::Warn(why));
            false
        };
        // A test's stand-in for the helper takes any op (tests use their own folders,
        // which the helper's allowlist doesn't have).
        #[cfg(test)]
        if let How::Scripted { answers, ran } = &self.how {
            ran.borrow_mut().push(op.shown());
            return answers.borrow_mut().pop_front().unwrap_or(true)
                || fail(format!("{} failed", op.shown()));
        }
        if let Err(why) = op.check() {
            return fail(format!("not done: {why}"));
        }
        match &self.how {
            How::DryRun => {
                ui.event(Event::Line(format!("would run: {}", op.shown())));
                true
            }
            How::Here => {
                dot_privileged::exec::execute(&op, &mut |line| ui.event(Event::Output(line))) == 0
            }
            How::Missing(why) => fail(why.clone()),
            #[cfg(test)]
            How::Scripted { .. } => unreachable!("answered above"),
            How::Helper { via, helper } => {
                if let Some(why) = self.failed.borrow().clone() {
                    return fail(why);
                }
                if self.client.borrow().is_none() {
                    let mut c =
                        Command::new(via.unwrap_or_else(|| helper.to_str().unwrap_or_default()));
                    if via.is_some() {
                        c.arg(helper);
                    }
                    c.arg("--serve");
                    match Client::spawn(c) {
                        Ok(client) => *self.client.borrow_mut() = Some(client),
                        Err(e) => {
                            return self
                                .give_up(ui, format!("couldn't start the root helper: {e}"));
                        }
                    }
                }
                let mut slot = self.client.borrow_mut();
                let client = slot.as_mut().expect("started above");
                let answer = client.request(&op, |e| {
                    if let HelperEvent::Output { line } = e {
                        ui.event(Event::Output(line.clone()));
                    }
                });
                match answer {
                    Ok(HelperEvent::Exit { code: 0 }) => true,
                    Ok(HelperEvent::Exit { code }) => {
                        fail(format!("{} failed (exit code {code})", op.shown()))
                    }
                    Ok(HelperEvent::Refused { reason }) => {
                        fail(format!("the root helper refused: {reason}"))
                    }
                    Ok(other) => fail(format!("the root helper answered oddly: {other:?}")),
                    Err(e) => {
                        drop(slot);
                        *self.client.borrow_mut() = None;
                        self.give_up(
                            ui,
                            format!(
                                "the root helper stopped ({e}): was the password dialog cancelled?"
                            ),
                        )
                    }
                }
            }
        }
    }

    /// The helper couldn't be started: this op and every later one fail, saying why,
    /// without asking for the password again.
    fn give_up(&self, ui: &dyn Ui, why: String) -> bool {
        *self.failed.borrow_mut() = Some(why.clone());
        ui.event(Event::Warn(why));
        false
    }
}

/// Is sudo signed in already (or without a password), so it won't ask? (`sudo -n true`.)
fn sudo_ready() -> bool {
    have("sudo")
        && Command::new("sudo")
            .args(["-n", "true"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::Recorder;
    use dot_privileged::{AptAction, UfwRule};

    fn install(p: &str) -> Op {
        Op::AptGet {
            action: AptAction::Install,
            packages: vec![p.into()],
        }
    }

    #[test]
    fn a_dry_run_says_the_sudo_command_and_does_nothing() {
        let ui = Recorder::default();
        let root = Root::with(How::DryRun);
        assert!(root.run(&ui, install("code")));
        assert!(root.run(
            &ui,
            Op::Ufw {
                rule: UfwRule::Enable
            }
        ));
        assert_eq!(
            ui.events(),
            [
                Event::Line("would run: sudo apt-get install -y code".into()),
                Event::Line("would run: sudo ufw --force enable".into())
            ]
        );
    }

    #[test]
    fn an_op_that_fails_its_checks_is_never_sent() {
        let ui = Recorder::default();
        let root = Root::with(How::Missing("unused".into()));
        assert!(!root.run(&ui, install("-o")));
        assert!(ui.messages()[0].starts_with("! not done: not a package name"));
    }

    #[test]
    fn without_the_helper_it_says_how_to_get_it() {
        let ui = Recorder::default();
        let root = Root::with(How::Missing("install the .deb".into()));
        assert!(!root.run(&ui, install("code")));
        assert_eq!(ui.messages(), ["! install the .deb"]);
    }

    #[test]
    fn a_helper_that_cant_start_is_given_up_on_once() {
        let ui = Recorder::default();
        let root = Root::unprivileged("/nonexistent/dot-helper".into());
        assert!(!root.run(&ui, install("code")));
        assert!(!root.run(&ui, install("vlc")));
        let m = ui.messages();
        assert_eq!(m.len(), 2);
        assert!(m[0].contains("couldn't start the root helper"), "{m:?}");
        assert_eq!(m[0], m[1]); // the same reason, not a second attempt
    }
}
