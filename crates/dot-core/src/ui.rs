//! How a command tells you what it's doing, and asks you things: the same events for the
//! terminal (which prints them as the bash dot did) and the window (which shows a list of
//! steps, and asks with buttons). A command runs on its own thread and talks only to a
//! [`Ui`], so it never knows which one it has.

use std::io::{self, BufRead, BufReader, Read};
use std::process::{Command, ExitStatus, Stdio};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A step begins: the window lists it with a spinner; the terminal shows nothing.
    /// `plain` is its name in plain words, when `label` isn't ([`StepName`]).
    Begin {
        id: String,
        label: String,
        plain: Option<String>,
    },
    /// That step ended.
    End { id: String, outcome: Outcome },
    /// It worked: "✔ notes saved to GitHub".
    Done(String),
    /// Worth knowing, not a failure: "! a snapshot couldn't be refreshed".
    Warn(String),
    /// Something failed: "✘ couldn't push".
    Error(String),
    /// What to do about it: "Get them first: dot pull".
    Hint(String),
    /// Lines to show as they are (a list of commits).
    Text(String),
    /// A line inside the step that's running: what it changed ("kept existing ~/.bashrc
    /// as ~/.bashrc.orig"), or in a dry run what it would ("would run: fc-cache -f …").
    Line(String),
    /// What the step changed on this computer ("Readest", "the wallpaper set"): shown as a
    /// line, and listed at the end in the window. Said only when something really changed,
    /// never for what was already right.
    Changed(String),
    /// A line from a command it ran (git's own messages, a hook's checks). Only when the
    /// Ui [captures](Ui::captures_output) them; otherwise they went straight to the terminal.
    Output(String),
    /// What a save would commit, before it's asked about.
    Preview(Vec<Preview>),
    /// The title and what a setup command does, before it starts (the terminal's box).
    Header { title: String, lines: Vec<String> },
    /// The steps about to run, in order (the terminal numbers them: [3/11]).
    Plan(Vec<StepName>),
    /// How each step went, with its time in seconds, at the end.
    Summary(Vec<(String, Outcome, u64)>),
    /// A fix step, for the window, before its question (the terminal prints the ✘ lines
    /// itself): the question in plain words, what it does, the problems it fixes.
    Fixing(Fixing),
    /// A part of a check, with its title: "Config links".
    Section(String),
    /// The check has looked at everything on this computer and now waits for GitHub: the
    /// window can show what it found so far, with this sentence. The terminal says nothing.
    Waiting(String),
    /// One line of a check: what was looked at and how it is; for a problem, why it matters
    /// in a plain sentence and what fixes it ("dot install"). `text` is the technical title
    /// (paths and lists); `plain` says the same in plain words, and `plain_fix` says what to
    /// do for a fix with no button; `dev` is a row only a developer needs.
    Check {
        mark: Mark,
        text: String,
        why: Option<String>,
        /// The same sentence in plain words, when `why` has developer's words in it.
        plain_why: Option<String>,
        fix: Option<String>,
        plain: String,
        plain_fix: Option<String>,
        dev: bool,
        /// For a problem, how much it matters.
        rank: Rank,
        /// For a problem, the Fix page's step that fixes it, when one does.
        step: Option<FixStep>,
    },
}

/// A step's name: `label` is the technical one (the terminal prints it, the summary keeps
/// it); `plain` says the same in plain words, for the window's Plain mode, when `label`
/// has paths, commands or file names in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepName {
    pub label: String,
    pub plain: Option<String>,
}

impl StepName {
    /// A name that reads the same in both modes.
    pub fn new(label: impl Into<String>) -> StepName {
        StepName {
            label: label.into(),
            plain: None,
        }
    }

    pub fn with_plain(label: impl Into<String>, plain: impl Into<String>) -> StepName {
        StepName {
            label: label.into(),
            plain: Some(plain.into()),
        }
    }

    /// A name with its plain words if it has any (a module's lookup gives `None` for a
    /// label that reads the same in both modes).
    pub fn maybe_plain(label: impl Into<String>, plain: Option<&str>) -> StepName {
        StepName {
            label: label.into(),
            plain: plain.map(Into::into),
        }
    }

    /// The name to show: the plain one in Plain mode when there is one, else the label.
    pub fn shown(&self, plain_mode: bool) -> &str {
        match &self.plain {
            Some(p) if plain_mode => p,
            _ => &self.label,
        }
    }
}

/// A step of the Fix page: `key` names it for the window (its icon), `order` is its place
/// in the Fix page's order, and `yours` says it only opens something: you finish it there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixStep {
    pub key: &'static str,
    pub order: u8,
    pub name: StepName,
    pub yours: bool,
}

/// How much a problem matters. Health lists the important ones first and counts only them
/// on its badge; the others wait, and the nice-to-have ones are extras.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rank {
    /// You could lose work, or can't save, until it's fixed.
    Important,
    /// Something looks or works differently from your other computers.
    #[default]
    CanWait,
    /// An extra: fine to leave.
    Nice,
}

/// How one thing a check looked at is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// ✔ as it should be.
    Ok,
    /// ✘ needs fixing.
    Bad,
    /// – worth knowing, not a problem ("not chosen").
    Info,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Done,
    Skipped(String),
    Failed(String),
}

/// What one of the health check's fixes is about, as the window asks it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fixing {
    /// "Set up the missing apps?"
    pub ask: String,
    /// How: "Runs dot apps: installs what your dotfiles list that this computer doesn't
    /// have…"
    pub does: String,
    /// While it runs: "Setting up the apps…"
    pub busy: String,
    /// The same three in plain words, for the window's Plain mode: none of them has a
    /// command, a path or a file name in it.
    pub plain_ask: String,
    pub plain_does: String,
    pub plain_busy: String,
    /// The check's ✘ lines it fixes.
    pub fixes: Vec<String>,
    /// The plain titles of the ones that aren't a developer's: Plain mode lists these.
    pub plain_fixes: Vec<String>,
    /// How many of `fixes` are a developer's (Plain mode says how many, not which).
    pub dev_fixes: usize,
    /// What's still yours to do once it has run ("Turn on Back Up Automatically"): it only
    /// opens something.
    pub yours: Option<String>,
    /// The command that fixes it by hand ("dot apps"): the window's button for it, after.
    pub hint: String,
}

impl Fixing {
    /// The question, as the mode says it.
    pub fn ask_in(&self, plain: bool) -> &str {
        if plain { &self.plain_ask } else { &self.ask }
    }

    /// What it does, as the mode says it.
    pub fn does_in(&self, plain: bool) -> &str {
        if plain { &self.plain_does } else { &self.does }
    }

    /// What it shows while it runs, as the mode says it.
    pub fn busy_in(&self, plain: bool) -> &str {
        if plain { &self.plain_busy } else { &self.busy }
    }
}

/// What a save would commit, in one repo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    /// "~/code/github/dotfiles", "notes".
    pub name: String,
    /// The commit message it would get.
    pub message: String,
    /// `git status --short`: "M  setup/x", "?? new". Empty: only commits not pushed yet.
    pub files: Vec<String>,
    /// For the dotfiles: the lines that changed (`git diff -U0`), and the command that
    /// shows all of them. (Not for the notes: they can be long.)
    pub diff: Option<(String, String)>,
    /// Each file it would commit, by name, with its counts (and for the dotfiles, its lines).
    pub changes: Vec<Change>,
}

/// One file a save would commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// As git names it: "setup/apps/mimeapps.list", "Projects/Ideas.md".
    pub path: String,
    /// As people say it: "Default apps", "Ideas" ([`crate::git::change_name`]).
    pub name: String,
    /// New to git (not committed before).
    pub new: bool,
    /// Removed.
    pub gone: bool,
    /// Lines added and removed (0 and 0 for a binary file).
    pub added: usize,
    pub removed: usize,
    /// The lines that changed, "+…" or "-…", at most [`crate::git::LINES_SHOWN`] (with an
    /// "… and N more lines" after). Empty for the notes and for new files.
    pub lines: Vec<String>,
}

/// One thing on a checklist: what to send back when it's ticked, and how to show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckItem {
    pub id: String,
    /// As the terminal shows it, details and all ("… (Rust, GTK 4: setup/dev-packages.txt)").
    pub label: String,
    /// In plain words ("Tools to build the Dotfiles app").
    pub plain: String,
    /// A short line on what it is or does, in plain words.
    pub about: String,
    /// What it is, for its icon: its choice word ("app:steam", "firewall", "licence").
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Question {
    /// Save to GitHub, with this message (which you can change)?
    Save { message: String },
    /// Yes or no; Enter (or no one to ask) gives `default`. `yes` and `no` are what the
    /// window's buttons say: what each does, in header capitals ("Fix One by One",
    /// "Not Now"); the terminal asks y/n.
    YesNo {
        text: String,
        yes: &'static str,
        no: &'static str,
        default: bool,
    },
    /// Your name and email for git commits (asked once on a computer), with suggestions.
    Identity { name: String, email: String },
    /// Which of these to do: (id, label), all ticked to start with; `done` names what's
    /// done already.
    Checklist {
        title: String,
        items: Vec<CheckItem>,
        done: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// Save, with this message (empty: the automatic one).
    Save(String),
    Cancel,
    Yes,
    No,
    /// A name and an email.
    Identity(String, String),
    /// The ids of the ticked items.
    Picked(Vec<String>),
}

pub trait Ui {
    fn event(&self, event: Event);
    /// Asks, and waits for the answer.
    fn ask(&self, question: Question) -> Answer;
    /// Should the commands it runs have their output caught, as [`Event::Output`] lines
    /// (the window), or go straight to the terminal (where git's colours and a hook's
    /// progress line work as usual)?
    fn captures_output(&self) -> bool;
}

/// Runs a command for `ui`: in a terminal, as you'd run it; for the window, with its
/// output caught line by line, no input, and no password prompts (git would wait forever
/// for an answer no one can type).
pub fn run(ui: &dyn Ui, mut command: Command) -> io::Result<ExitStatus> {
    if !ui.captures_output() {
        return command.status();
    }
    let mut child = command
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let (tx, rx) = std::sync::mpsc::channel();
    let readers = [
        reader(
            child
                .stdout
                .take()
                .map(|o| Box::new(o) as Box<dyn Read + Send>),
            tx.clone(),
        ),
        reader(
            child
                .stderr
                .take()
                .map(|e| Box::new(e) as Box<dyn Read + Send>),
            tx,
        ),
    ];
    // In the order they come, from either one.
    for line in rx {
        ui.event(Event::Output(line));
    }
    for r in readers.into_iter().flatten() {
        let _ = r.join();
    }
    child.wait()
}

fn reader(
    from: Option<Box<dyn Read + Send>>,
    to: std::sync::mpsc::Sender<String>,
) -> Option<std::thread::JoinHandle<()>> {
    let from = from?;
    Some(std::thread::spawn(move || {
        for line in BufReader::new(from).lines().map_while(Result::ok) {
            if to.send(line).is_err() {
                break;
            }
        }
    }))
}

/// One command run inside another's step (dot apps inside dot upgrade or dot fresh): its
/// steps become a line each under that step ("✔ Install: Steam", "↷ …: why"), without a
/// box, plan or table of its own, and its other lines are left out; warnings, errors, output
/// and its questions (the apps' checklist) go through as they are.
pub struct Nested<'a> {
    ui: &'a dyn Ui,
    labels: std::cell::RefCell<std::collections::HashMap<String, String>>,
}

impl<'a> Nested<'a> {
    pub fn new(ui: &'a dyn Ui) -> Nested<'a> {
        Nested {
            ui,
            labels: Default::default(),
        }
    }
}

impl Ui for Nested<'_> {
    fn event(&self, event: Event) {
        match event {
            Event::Header { .. } | Event::Plan(_) | Event::Summary(_) => {}
            Event::Begin { id, label, .. } => {
                self.labels.borrow_mut().insert(id, label);
            }
            Event::End { id, outcome } => {
                let label = self.labels.borrow_mut().remove(&id).unwrap_or_default();
                self.ui.event(Event::Line(match outcome {
                    Outcome::Done => format!("✔ {label}"),
                    Outcome::Skipped(why) => format!("↷ {label}: {why}"),
                    Outcome::Failed(why) => format!("✘ {label}: {why}"),
                }));
            }
            Event::Line(_) | Event::Changed(_) | Event::Text(_) | Event::Done(_) => {}
            other => self.ui.event(other),
        }
    }

    fn ask(&self, question: Question) -> Answer {
        self.ui.ask(question)
    }

    fn captures_output(&self) -> bool {
        self.ui.captures_output()
    }
}

/// A Ui that writes down what happens and gives set answers: for tests.
#[derive(Default)]
pub struct Recorder {
    pub events: std::sync::Mutex<Vec<Event>>,
    pub answers: std::sync::Mutex<Vec<Answer>>,
    pub asked: std::sync::Mutex<Vec<Question>>,
}

impl Recorder {
    pub fn answering(answers: Vec<Answer>) -> Recorder {
        Recorder {
            answers: std::sync::Mutex::new(answers),
            ..Recorder::default()
        }
    }

    pub fn events(&self) -> Vec<Event> {
        self.events.lock().unwrap().clone()
    }

    /// Every step name it was given, from the plan and from each step that began: how the
    /// window would list them.
    pub fn step_names(&self) -> Vec<StepName> {
        let mut names = Vec::new();
        for e in self.events() {
            match e {
                Event::Plan(plan) => names.extend(plan),
                Event::Begin { label, plain, .. } => names.push(StepName { label, plain }),
                _ => {}
            }
        }
        names
    }

    /// The messages (done, warnings, errors, hints, text), in order, as the terminal would
    /// start them: "✔ x", "! x", "✘ x", "  x".
    pub fn messages(&self) -> Vec<String> {
        self.events()
            .into_iter()
            .filter_map(|e| match e {
                Event::Done(m) => Some(format!("✔ {m}")),
                Event::Warn(m) => Some(format!("! {m}")),
                Event::Error(m) => Some(format!("✘ {m}")),
                Event::Hint(m) => Some(format!("  {m}")),
                Event::Text(m) => Some(m),
                Event::Check { mark, text, .. } => Some(format!(
                    "{} {text}",
                    match mark {
                        Mark::Ok => "✔",
                        Mark::Bad => "✘",
                        Mark::Info => "–",
                    }
                )),
                _ => None,
            })
            .collect()
    }
}

impl Ui for Recorder {
    fn event(&self, event: Event) {
        self.events.lock().unwrap().push(event);
    }

    fn ask(&self, question: Question) -> Answer {
        self.asked.lock().unwrap().push(question);
        let mut answers = self.answers.lock().unwrap();
        if answers.is_empty() {
            Answer::Cancel
        } else {
            answers.remove(0)
        }
    }

    fn captures_output(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shown_name() {
        assert_eq!(
            StepName::new("Install: Steam").shown(true),
            "Install: Steam"
        );
        let n = StepName::with_plain("Refresh the snapshots", "Gather your latest settings");
        assert_eq!(n.shown(true), "Gather your latest settings");
        assert_eq!(n.shown(false), "Refresh the snapshots");
    }

    #[test]
    fn caught_output_comes_line_by_line_from_stdout_and_stderr() {
        let ui = Recorder::default();
        let mut c = Command::new("sh");
        c.args(["-c", "echo one; echo two >&2; exit 3"]);
        let status = run(&ui, c).unwrap();
        assert_eq!(status.code(), Some(3));
        let mut lines: Vec<String> = ui
            .events()
            .into_iter()
            .filter_map(|e| match e {
                Event::Output(l) => Some(l),
                _ => None,
            })
            .collect();
        lines.sort();
        assert_eq!(lines, ["one", "two"]);
    }

    #[test]
    fn a_command_that_cant_start_is_an_error() {
        let ui = Recorder::default();
        assert!(run(&ui, Command::new("/nonexistent/x")).is_err());
    }
}
