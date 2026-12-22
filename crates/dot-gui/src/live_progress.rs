//! Get Changes, Your Settings and Desktop, Apps and Firewall and the upgrade's pages, live
//! progress. While it runs, the step it's on is big: "Step 3 of 12", its name and what it's
//! doing, a bar, a row of dots (done, didn't finish, still to come) and the last step that
//! finished under them, so a long run never looks stuck. When it ends, a big circle and a
//! heading say what happened ("2 Changes Came In") with one sentence under it, then after Get
//! Changes, what came in by name, then every step with what it did. What to do next is the
//! buttons in a bar at the bottom (after Get Changes: Apply the Changes, right here). A
//! question (the apps' checklist, "Continue?") fills the page with its buttons in that bar.

use crate::Ui;
use crate::mode::Mode;
use crate::native::{Kind, Say, plain_or_short, said};
use crate::words;
use adw::prelude::*;
use dot_core::pull::{Commit, Got, Pulled};
use dot_core::ui::{Answer, CheckItem, Outcome, StepName};
use gtk::glib;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The commands with this page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cmd {
    Pull,
    Install,
    /// The apps' checklist.
    Apps,
    /// One app or job, from the Apps page.
    AppsOne,
    Upgrade,
    Sources,
}

impl Cmd {
    pub(crate) fn of(kind: &Kind) -> Option<Cmd> {
        Some(match kind {
            Kind::Pull => Cmd::Pull,
            Kind::Install => Cmd::Install,
            Kind::Apps(None) => Cmd::Apps,
            Kind::Apps(Some(_)) => Cmd::AppsOne,
            Kind::Upgrade => Cmd::Upgrade,
            Kind::Sources => Cmd::Sources,
            Kind::Push | Kind::Fix => return None,
        })
    }

    /// What the page says while it runs.
    fn running(self, mode: Mode) -> String {
        match self {
            Cmd::Pull => "Getting the Changes…".into(),
            Cmd::Install => format!(
                "Setting Up {}…",
                words::command_title("configs and desktop", mode)
            ),
            Cmd::Apps => "Setting Up…".into(),
            Cmd::AppsOne => "Installing…".into(),
            Cmd::Upgrade => "Finishing the Upgrade…".into(),
            Cmd::Sources => "Switching the Update Sources Back On…".into(),
        }
    }
}

/// The apps' step that installs the ticked apps' packages in one go: not a thing of its own.
const TOGETHER: &str = "Install: the apps above, together";

/// A step as the page knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Step {
    pub id: String,
    /// The technical name, and the name as the mode shows it.
    pub label: String,
    pub name: String,
    pub outcome: Option<Outcome>,
    /// It said "already done": nothing needed doing (the apps).
    pub already: bool,
    /// The last thing it said it did, as the mode shows it.
    pub last: Option<String>,
    /// What it changed on this computer, as it said it (Your Settings and Desktop).
    pub changed: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Ok,
    Warn,
    Dim,
}

/// The buttons at the end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Acts {
    /// After changes came in: Apply the Changes, and Install the New Apps when the app list
    /// changed.
    Apply {
        apps: bool,
    },
    /// Close, and Try Again.
    Retry,
    /// Close, and Start Again (it was cancelled).
    Again,
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    pub title: String,
    pub sub: String,
    pub bad: bool,
}

/// How it ended, in words: everything the end of the page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ending {
    pub tone: Tone,
    pub icon: &'static str,
    pub head: String,
    pub sentence: String,
    pub rows_title: &'static str,
    pub rows: Vec<Row>,
    /// "The other 3 were already done."
    pub same: Option<String>,
    pub note: Option<String>,
    pub acts: Acts,
}

/// What the page knows at the end.
pub(crate) struct Facts<'a> {
    pub cmd: Cmd,
    pub mode: Mode,
    pub ok: bool,
    pub cancelled: bool,
    pub steps: &'a [Step],
    pub pulled: Option<&'a Pulled>,
    /// The first error it said, as the page showed it.
    pub error: Option<&'a str>,
}

/// A step's "why" as the mode shows it: in Plain, a technical one points to Details.
fn why_shown(why: &str, mode: Mode) -> String {
    plain_or_short(Say::Warn, &said(why, mode), mode).0
}

pub(crate) fn ending(f: &Facts) -> Ending {
    if f.cmd == Cmd::Pull {
        return pull_ending(f);
    }
    let mut e = Ending {
        tone: Tone::Ok,
        icon: "object-select-symbolic",
        head: String::new(),
        sentence: String::new(),
        rows_title: "",
        rows: Vec::new(),
        same: None,
        note: None,
        acts: Acts::Done,
    };
    if f.cancelled {
        e.tone = Tone::Dim;
        e.icon = "action-unavailable-symbolic";
        e.head = "Nothing Changed".into();
        e.sentence = match f.cmd {
            Cmd::Apps | Cmd::AppsOne => "Nothing was set up.",
            _ => "Nothing was touched.",
        }
        .into();
        e.acts = Acts::Again;
        return e;
    }
    let apps = matches!(f.cmd, Cmd::Apps | Cmd::AppsOne);
    // What it set up: the apps that ran, not the ones already done or not chosen. For Your
    // Settings and Desktop, the parts that changed something.
    let set_up: Vec<&Step> = f
        .steps
        .iter()
        .filter(|s| {
            s.outcome == Some(Outcome::Done)
                && if apps {
                    !s.already && s.label != TOGETHER
                } else {
                    f.cmd == Cmd::Install && !s.changed.is_empty()
                }
        })
        .collect();
    let already = f
        .steps
        .iter()
        .filter(|s| s.outcome == Some(Outcome::Done) && s.already)
        .count();
    let failed: Vec<(&Step, &str)> = f
        .steps
        .iter()
        .filter_map(|s| match &s.outcome {
            Some(Outcome::Failed(why)) => Some((s, why.as_str())),
            _ => None,
        })
        .collect();
    let set_up_rows = || {
        set_up.iter().map(|s| Row {
            title: s.name.clone(),
            sub: if s.changed.is_empty() {
                "Done".into()
            } else {
                changes_shown(&s.changed, f.mode)
            },
            bad: false,
        })
    };
    if !failed.is_empty() {
        e.tone = Tone::Warn;
        e.icon = "dialog-warning-symbolic";
        e.head = if failed.len() == 1 {
            "One Part Didn't Finish".into()
        } else {
            format!("{} Parts Didn't Finish", failed.len())
        };
        let others_done = f.steps.iter().any(|s| s.outcome == Some(Outcome::Done));
        e.sentence = match (failed.len(), others_done) {
            (1, true) => format!(
                "{} didn't finish. Everything else is done.",
                failed[0].0.name
            ),
            (1, false) => format!("{} didn't finish.", failed[0].0.name),
            (_, true) => "Everything else is done.".into(),
            (_, false) => "Try again, or see Details for what they said.".into(),
        };
        e.rows = failed
            .iter()
            .map(|(s, why)| Row {
                title: s.name.clone(),
                sub: why_shown(why, f.mode),
                bad: true,
            })
            .chain(set_up_rows())
            .collect();
        e.rows_title = if set_up.is_empty() {
            "Didn't Finish"
        } else {
            "What Happened"
        };
        e.acts = Acts::Retry;
        return e;
    }
    if !f.ok {
        e.tone = Tone::Warn;
        e.icon = "dialog-warning-symbolic";
        e.head = "Didn't Finish".into();
        e.sentence = match f.error {
            Some(err) => err.to_owned(),
            None => "What happened is under Details.".into(),
        };
        e.acts = Acts::Retry;
        return e;
    }
    let done = f
        .steps
        .iter()
        .filter(|s| s.outcome == Some(Outcome::Done))
        .count();
    match f.cmd {
        Cmd::Install => {
            let k = set_up.len();
            let rest = done - k;
            if k == 0 {
                e.head = "Everything Was Already in Place".into();
                e.sentence = "Nothing needed changing.".into();
            } else {
                e.head = if k == 1 {
                    "One Part Needed a Change".into()
                } else {
                    format!("{k} Parts Needed a Change")
                };
                e.sentence = match rest {
                    0 => String::new(),
                    1 => "The other part was already right.".into(),
                    n => format!("The other {n} were already right."),
                };
                e.rows_title = "What Changed";
                e.rows = set_up_rows().collect();
            }
        }
        Cmd::Apps | Cmd::AppsOne => {
            let k = set_up.len();
            let installed = set_up.iter().any(|s| s.label.starts_with("Install: "));
            e.head = match (f.cmd, k) {
                (_, 0) => "Everything Was Already Set Up".into(),
                (Cmd::AppsOne, 1) => match set_up[0].label.strip_prefix("Install: ") {
                    Some(app) => format!("{app} Is Installed"),
                    None => "It's Set Up".into(),
                },
                (_, 1) => "One Thing Set Up".into(),
                (_, k) => format!("{k} Things Set Up"),
            };
            e.sentence = if k == 0 {
                "Nothing needed doing.".into()
            } else if installed {
                "Apps update along with the rest of Ubuntu from now on.".into()
            } else {
                String::new()
            };
            if k > 1 || f.cmd == Cmd::Apps && k == 1 {
                e.rows_title = "What Was Set Up";
                e.rows = set_up_rows().collect();
            }
            if k > 0 && already > 0 {
                e.same = Some(if already == 1 {
                    "1 other thing was already done.".into()
                } else {
                    format!("{already} other things were already done.")
                });
            }
        }
        Cmd::Upgrade => {
            e.head = "The Upgrade Is Finished".into();
            e.sentence = "Update sources, apps, settings and GNOME extensions are all back.".into();
        }
        Cmd::Sources => {
            e.head = "The Update Sources Are Back On".into();
            e.sentence = "Your apps get their updates again.".into();
        }
        Cmd::Pull => unreachable!("Get Changes has its own"),
    }
    e
}

fn whose(notes: bool) -> &'static str {
    if notes { "your notes" } else { "your settings" }
}

fn pull_ending(f: &Facts) -> Ending {
    let mut e = Ending {
        tone: Tone::Ok,
        icon: "object-select-symbolic",
        head: String::new(),
        sentence: String::new(),
        rows_title: "What Came In",
        rows: Vec::new(),
        same: None,
        note: None,
        acts: Acts::Done,
    };
    let repos = f.pulled.map_or(&[][..], |p| &p.repos[..]);
    let retry = |mut e: Ending, head: &str, sentence: String| {
        e.tone = Tone::Warn;
        e.icon = "dialog-warning-symbolic";
        e.head = head.into();
        e.sentence = sentence;
        e.acts = Acts::Retry;
        e
    };
    if repos.is_empty() {
        let sentence = f
            .error
            .map_or("What happened is under Details.".into(), str::to_owned);
        return retry(e, "Didn't Finish", sentence);
    }
    let offline = "couldn't reach GitHub";
    if repos
        .iter()
        .all(|r| matches!(&r.got, Got::Failed(why) if why == offline))
    {
        let mut e = retry(
            e,
            "Couldn't Reach GitHub",
            "Nothing changed on this computer. Check that you're online, then try again.".into(),
        );
        e.icon = "network-offline-symbolic";
        return e;
    }
    let came: Vec<(bool, &Vec<Commit>)> = repos
        .iter()
        .filter_map(|r| match &r.got {
            Got::Came(c) => Some((r.notes, c)),
            _ => None,
        })
        .collect();
    let total: usize = came.iter().map(|(_, c)| c.len()).sum();
    let mut after = Vec::new();
    for r in repos {
        match &r.got {
            Got::UpToDate if total > 0 => after.push(format!(
                "{} were already up to date.",
                capital(whose(r.notes))
            )),
            Got::Failed(why) => {
                let why = words::commands(why, f.mode);
                let who = capital(whose(r.notes));
                after.push(
                    if f.mode == Mode::Plain && !dot_core::plain::is_plain(&why) {
                        format!("{who} couldn't be updated. What happened is under Details.")
                    } else {
                        format!("{who} couldn't be updated: {}.", why.trim_end_matches('.'))
                    },
                )
            }
            _ => {}
        }
    }
    let failed = repos.iter().any(|r| matches!(r.got, Got::Failed(_)));
    if total == 0 {
        if failed {
            return retry(e, "Didn't Finish", after.join(" "));
        }
        e.head = "Already Up to Date".into();
        e.sentence = if repos.iter().any(|r| r.notes) {
            "GitHub has nothing new for your settings or your notes.".into()
        } else {
            "GitHub has nothing new for your settings.".into()
        };
        return e;
    }
    e.head = if total == 1 {
        "1 Change Came In".into()
    } else {
        format!("{total} Changes Came In")
    };
    let first = match &came[..] {
        [(notes, c)] => match c.len() {
            1 => format!("It's for {}.", whose(*notes)),
            2 => format!("Both are for {}.", whose(*notes)),
            n => format!("All {n} are for {}.", whose(*notes)),
        },
        many => {
            let parts: Vec<String> = many
                .iter()
                .map(|(notes, c)| {
                    let n = c.len();
                    format!(
                        "{n} {} for {}",
                        if n == 1 { "is" } else { "are" },
                        whose(*notes)
                    )
                })
                .collect();
            format!("{}.", capital(&parts.join(" and ")))
        }
    };
    e.sentence = std::iter::once(first)
        .chain(after)
        .collect::<Vec<_>>()
        .join(" ");
    e.rows = came
        .iter()
        .flat_map(|(notes, c)| {
            c.iter().map(move |c| Row {
                title: c.subject.clone(),
                sub: format!("{} · {}", c.when, capital(whose(*notes))),
                bad: false,
            })
        })
        .collect();
    if failed {
        e.tone = Tone::Warn;
        e.icon = "dialog-warning-symbolic";
    }
    let settings_came = came.iter().any(|(notes, _)| !notes);
    if settings_came {
        e.note = Some(
            match f.mode {
                Mode::Plain => {
                    "Most settings work already. Desktop settings, extensions and new files need applying."
                }
                Mode::Developer => {
                    "Config files are links, so they're live already. Settings, extensions and new links need applying."
                }
            }
            .into(),
        );
        e.acts = Acts::Apply {
            apps: f.pulled.is_some_and(Pulled::apps_changed),
        };
    }
    e
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// What a step did, in a few words: what it last said, or how it ended.
pub(crate) fn what(step: &Step, mode: Mode) -> String {
    match &step.outcome {
        None => "Not started".into(),
        Some(Outcome::Failed(why)) => why_shown(why, mode),
        Some(Outcome::Skipped(why)) => why_shown(why, mode),
        Some(Outcome::Done) if step.already => "Already done".into(),
        Some(Outcome::Done) => step.last.clone().unwrap_or_else(|| "Done".into()),
    }
}

/// A line a step said, as its "what it did": None when Plain can't show it.
fn step_line(line: &str, mode: Mode) -> Option<String> {
    let line = line.strip_prefix("• ").unwrap_or(line).trim();
    if line.is_empty() {
        return None;
    }
    let shown = said(line, mode);
    (mode == Mode::Developer || dot_core::plain::is_plain(&shown)).then_some(shown)
}

/// What a part changed, in a line: in Developer mode as it said it, and in Plain mode the same
/// when it's in plain words (an app's name), else how many ("2 changes").
fn changes_shown(changed: &[String], mode: Mode) -> String {
    let shown: Vec<String> = changed.iter().map(|c| said(c, mode)).collect();
    let id = |c: &str| !c.contains(' ') && c.contains(['.', '@', '/']);
    let readable =
        mode == Mode::Developer || shown.iter().all(|c| dot_core::plain::is_plain(c) && !id(c));
    if !readable {
        return match shown.len() {
            1 => "1 change".into(),
            n => format!("{n} changes"),
        };
    }
    match shown.len() {
        0..=3 => shown.join(", "),
        n => format!("{} and {} more", shown[..2].join(", "), n - 2),
    }
}

/// A checklist item's icon and its tile's colour, from what it is (its choice word).
pub(crate) fn checklist_look(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "app:chrome" => ("web-browser-symbolic", "blue"),
        "app:brave-origin" => ("web-browser-symbolic", "orange"),
        "app:code" => ("text-editor-symbolic", "blue"),
        "app:claude" | "app:claude-code" => ("chat-message-new-symbolic", "brown"),
        "app:chatgpt" => ("chat-message-new-symbolic", "slate"),
        "app:protonvpn" => ("network-vpn-symbolic", "purple"),
        "app:obs" => ("media-record-symbolic", "red"),
        "app:onlyoffice" => ("x-office-document-symbolic", "orange"),
        "app:steam" => ("input-gaming-symbolic", "slate"),
        "pkg:*" => ("system-software-install-symbolic", "green"),
        "dev" => ("utilities-terminal-symbolic", "slate"),
        "nvidia" => ("video-display-symbolic", "green"),
        "pkg:docker.io" => ("network-server-symbolic", "blue"),
        "updates" => ("software-update-available-symbolic", "teal"),
        "desktop" => ("preferences-desktop-wallpaper-symbolic", "purple"),
        "firewall" => ("security-high-symbolic", "red"),
        "dns" => ("network-workgroup-symbolic", "teal"),
        "nosnapfirefox" => ("user-trash-symbolic", "slate"),
        "licence" => ("font-x-generic-symbolic", "blue"),
        _ => ("application-x-addon-symbolic", "slate"),
    }
}

/// The circle's icon while a command runs.
fn icon(cmd: Cmd) -> &'static str {
    match cmd {
        Cmd::Pull => "dot-cloud-down-symbolic",
        Cmd::Install => "preferences-desktop-symbolic",
        Cmd::Apps | Cmd::AppsOne => "dot-apps-symbolic",
        Cmd::Upgrade | Cmd::Sources => "software-update-available-symbolic",
    }
}

/// The page's intro over a question, from the command's own words.
fn intro(cmd: Cmd, mode: Mode, header: &[String]) -> (String, Option<&'static str>) {
    let joined = header.join(" ");
    let note = joined
        .contains("Needs your password once")
        .then_some("Needs your password once");
    if mode == Mode::Plain {
        let plain = match cmd {
            Cmd::Apps => {
                "Apps from their makers' own sources, kept up to date along with Ubuntu, and a few jobs that keep the computer tidy and safe."
            }
            Cmd::Upgrade => {
                "Switches the apps' update sources back on, updates everything, puts back your apps and settings, and checks the graphics driver."
            }
            _ => "",
        };
        return (plain.into(), note);
    }
    let text = match joined.find("Needs your password once") {
        Some(at) => joined[..at].trim().to_owned(),
        None => joined.trim().to_owned(),
    };
    (text, note)
}

pub(crate) struct LiveProgress {
    ui: Rc<Ui>,
    kind: Kind,
    cmd: Cmd,
    mode: Mode,
    /// The top of the page: while it runs, a question, the end.
    pub(crate) top: gtk::Box,
    /// The buttons under the page: a question's, then what to do next.
    pub(crate) bar: gtk::Box,
    running: gtk::Box,
    /// "Step 3 of 12", the step's name and what it's doing.
    step_of: gtk::Label,
    step_name: gtk::Label,
    doing: gtk::Label,
    progress: gtk::ProgressBar,
    /// A dot for each step: done, didn't finish, running, still to come.
    dots: gtk::Box,
    /// The last step that finished, and what it did.
    last: gtk::Box,
    last_icon: gtk::Image,
    last_text: gtk::Label,
    /// A question's place.
    pub(crate) ask: gtk::Box,
    end: gtk::Box,
    steps: RefCell<Vec<Step>>,
    planned: Cell<usize>,
    running_now: RefCell<Option<String>>,
    header: RefCell<Vec<String>>,
    /// After the steps: what's still yours to do, under its heading ("Next").
    notes: RefCell<Vec<String>>,
    notes_title: RefCell<Option<String>>,
    error: RefCell<Option<String>>,
}

impl LiveProgress {
    pub(crate) fn new(ui: &Rc<Ui>, kind: &Kind, cmd: Cmd, mode: Mode) -> Rc<LiveProgress> {
        let label = |classes: &[&str]| {
            gtk::Label::builder()
                .wrap(true)
                .justify(gtk::Justification::Center)
                .css_classes(classes)
                .build()
        };
        let circle = gtk::Box::builder()
            .halign(gtk::Align::Center)
            .css_classes(["run-circle", "now"])
            .build();
        circle.append(
            &gtk::Image::builder()
                .icon_name(icon(cmd))
                .pixel_size(44)
                .hexpand(true)
                .build(),
        );
        let step_of = label(&["caption-heading", "dim-label"]);
        step_of.set_margin_top(8);
        let step_name = label(&["title-1"]);
        step_name.set_label(&cmd.running(mode));
        let doing = label(&["dim-label"]);
        let progress = gtk::ProgressBar::builder()
            .width_request(440)
            .margin_top(12)
            .build();
        let dots = gtk::Box::builder()
            .spacing(7)
            .halign(gtk::Align::Center)
            .build();
        let last_icon = gtk::Image::from_icon_name("object-select-symbolic");
        let last_text = label(&["dim-label", "caption"]);
        let last = gtk::Box::builder()
            .spacing(8)
            .halign(gtk::Align::Center)
            .margin_top(20)
            .visible(false)
            .build();
        last.append(&last_icon);
        last.append(&last_text);
        let running = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(10)
            .halign(gtk::Align::Center)
            .margin_top(48)
            .margin_bottom(48)
            .build();
        for w in [
            circle.upcast_ref::<gtk::Widget>(),
            step_of.upcast_ref(),
            step_name.upcast_ref(),
            doing.upcast_ref(),
            progress.upcast_ref(),
            dots.upcast_ref(),
            last.upcast_ref(),
        ] {
            running.append(w);
        }
        let ask = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(18)
            .visible(false)
            .build();
        let end = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(18)
            .visible(false)
            .build();
        let top = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(18)
            .build();
        top.append(&running);
        top.append(&ask);
        top.append(&end);
        let bar = gtk::Box::builder()
            .spacing(12)
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(24)
            .margin_end(24)
            .visible(false)
            .build();
        Rc::new(LiveProgress {
            ui: ui.clone(),
            kind: kind.clone(),
            cmd,
            mode,
            top,
            bar,
            running,
            step_of,
            step_name,
            doing,
            progress,
            dots,
            last,
            last_icon,
            last_text,
            ask,
            end,
            steps: RefCell::default(),
            planned: Cell::new(0),
            running_now: RefCell::default(),
            header: RefCell::default(),
            notes: RefCell::default(),
            notes_title: RefCell::default(),
            error: RefCell::default(),
        })
    }

    /// The steps it will run (the plan): they count towards the bar.
    pub(crate) fn plan(&self, names: &[StepName]) {
        self.planned.set(names.len());
        let mut steps = self.steps.borrow_mut();
        for (i, n) in names.iter().enumerate() {
            steps.push(Step {
                id: i.to_string(),
                label: n.label.clone(),
                name: said(n.shown(self.mode == Mode::Plain), self.mode),
                outcome: None,
                already: false,
                last: None,
                changed: Vec::new(),
            });
        }
        drop(steps);
        self.show_progress();
    }

    pub(crate) fn begin(&self, id: &str, label: &str, plain: Option<&str>) {
        *self.running_now.borrow_mut() = Some(id.to_owned());
        let mut steps = self.steps.borrow_mut();
        if !steps.iter().any(|s| s.id == id) {
            let name = StepName::maybe_plain(label, plain);
            steps.push(Step {
                id: id.to_owned(),
                label: label.to_owned(),
                name: said(name.shown(self.mode == Mode::Plain), self.mode),
                outcome: None,
                already: false,
                last: None,
                changed: Vec::new(),
            });
        }
        drop(steps);
        self.show_running();
        self.show_progress();
    }

    pub(crate) fn end_step(&self, id: &str, outcome: &Outcome) {
        if let Some(s) = self.steps.borrow_mut().iter_mut().find(|s| s.id == id) {
            s.outcome = Some(outcome.clone());
            // Under the dots: the step that just finished, and what it did.
            let ok = !matches!(outcome, Outcome::Failed(_));
            self.last_icon.set_icon_name(Some(if ok {
                "object-select-symbolic"
            } else {
                "dialog-warning-symbolic"
            }));
            self.last_icon
                .set_css_classes(&[if ok { "success" } else { "warning" }]);
            self.last_text
                .set_label(&format!("{}: {}", s.name, what(s, self.mode)));
            self.last.set_visible(true);
        }
        *self.running_now.borrow_mut() = None;
        self.show_progress();
    }

    /// A line from the command. In a step: "already done" marks it. After the steps, a
    /// note ("• …") is what's still yours to do. True: shown here (it still goes to Details).
    pub(crate) fn line(&self, line: &str) {
        let now = self.running_now.borrow().clone();
        match now {
            Some(id) => {
                if let Some(s) = self.steps.borrow_mut().iter_mut().find(|s| s.id == id) {
                    if line == "already done" {
                        s.already = true;
                    } else if let Some(shown) = step_line(line, self.mode) {
                        self.doing.set_label(&shown);
                        s.last = Some(shown);
                    }
                }
            }
            None => {
                let ended = self.steps.borrow().iter().any(|s| s.outcome.is_some());
                if let Some(note) = line.strip_prefix("• ")
                    && ended
                {
                    self.notes.borrow_mut().push(note.to_owned());
                }
            }
        }
    }

    /// What the running step changed: kept for the end, and shown like any of its lines.
    pub(crate) fn changed(&self, line: &str) {
        let now = self.running_now.borrow().clone();
        if let Some(id) = now
            && let Some(s) = self.steps.borrow_mut().iter_mut().find(|s| s.id == id)
        {
            s.changed.push(line.to_owned());
        }
        self.line(line);
    }

    /// A text line: true when the page says it in its own way (so What Happened doesn't).
    pub(crate) fn text(&self, text: &str) -> bool {
        let t = text.trim();
        if t == "Nothing changed." || t == "Stopped. Nothing was installed." {
            return true;
        }
        // The heading of the notes after the steps.
        if matches!(t, "Still to do yourself" | "Next") {
            *self.notes_title.borrow_mut() = Some(words::title(t));
            return true;
        }
        // Get Changes lists its commits by name.
        self.cmd == Cmd::Pull
    }

    /// Done messages: Get Changes says it all in its ending.
    pub(crate) fn done_message(&self) -> bool {
        self.cmd == Cmd::Pull
    }

    pub(crate) fn header(&self, lines: &[String]) {
        *self.header.borrow_mut() = lines.to_vec();
    }

    pub(crate) fn error(&self, text: &str) {
        self.error
            .borrow_mut()
            .get_or_insert_with(|| plain_or_short(Say::Error, &said(text, self.mode), self.mode).0);
    }

    fn show_running(&self) {
        self.ask.set_visible(false);
        self.running.set_visible(true);
        self.clear_bar();
    }

    fn show_progress(&self) {
        let steps = self.steps.borrow();
        let ended = steps.iter().filter(|s| s.outcome.is_some()).count();
        let n = self.planned.get().max(steps.len());
        let now = self.running_now.borrow();
        let current = now
            .as_ref()
            .and_then(|id| steps.iter().position(|s| &s.id == id));
        // A dot for each step, as it stands.
        while let Some(c) = self.dots.first_child() {
            self.dots.remove(&c);
        }
        for (i, s) in steps.iter().enumerate() {
            let class = match &s.outcome {
                Some(Outcome::Failed(_)) => "fail",
                Some(_) => "done",
                None if Some(i) == current => "now",
                None => "",
            };
            let dot = gtk::Box::builder().css_classes(["step-dot"]).build();
            if !class.is_empty() {
                dot.add_css_class(class);
            }
            self.dots.append(&dot);
        }
        // Get Changes has no plan: its bar fills as each step ends.
        let total = if self.planned.get() > 0 { n } else { ended + 1 };
        self.progress
            .set_fraction(ended as f64 / total.max(1) as f64);
        let Some(i) = current else {
            return;
        };
        self.step_of.set_label(&if self.planned.get() > 0 {
            format!("STEP {} OF {n}", i + 1)
        } else {
            format!("STEP {}", i + 1)
        });
        self.step_name.set_label(&steps[i].name);
        self.doing.set_label("");
    }

    fn clear_bar(&self) {
        while let Some(c) = self.bar.first_child() {
            self.bar.remove(&c);
        }
        self.bar.set_visible(false);
    }

    /// The bar: a grey note on the left, then the buttons.
    fn fill_bar(&self, note: Option<&str>, buttons: &[&gtk::Button]) {
        self.clear_bar();
        self.bar.append(
            &gtk::Label::builder()
                .label(note.unwrap_or_default())
                .xalign(0.0)
                .hexpand(true)
                .wrap(true)
                .css_classes(["dim-label", "caption"])
                .build(),
        );
        for b in buttons {
            self.bar.append(*b);
        }
        self.bar.set_visible(true);
    }

    fn question_page(&self, head: &str, intro: &str) {
        while let Some(c) = self.ask.first_child() {
            self.ask.remove(&c);
        }
        let text = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .build();
        text.append(
            &gtk::Label::builder()
                .label(head)
                .xalign(0.0)
                .wrap(true)
                .css_classes(["title-1"])
                .build(),
        );
        if !intro.is_empty() {
            text.append(
                &gtk::Label::builder()
                    .label(intro)
                    .xalign(0.0)
                    .wrap(true)
                    .css_classes(["dim-label"])
                    .build(),
            );
        }
        self.ask.append(&text);
        self.running.set_visible(false);
        self.ask.set_visible(true);
    }

    /// The apps' checklist: the list fills the page, Cancel and Start in the bar.
    pub(crate) fn checklist(
        &self,
        title: &str,
        items: &[CheckItem],
        done: &[String],
        send: impl Fn(Answer) + 'static,
    ) {
        let (intro, note) = intro(self.cmd, self.mode, &self.header.borrow());
        self.question_page(&words::title(title), &intro);
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build();
        let mut boxes = Vec::new();
        for item in items {
            let check = gtk::CheckButton::builder()
                .active(true)
                .valign(gtk::Align::Center)
                .build();
            // Plain: its plain name and what it is. Developer: its name as dot apps says it.
            let (title, about) = match self.mode {
                Mode::Plain => (&item.plain, &item.about),
                Mode::Developer => (&item.label, &item.about),
            };
            let row = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&words::sentence(title)))
                .subtitle(glib::markup_escape_text(about))
                .title_lines(2)
                .subtitle_lines(2)
                .activatable_widget(&check)
                .build();
            // (Each prefix goes before the last: the box first, then the icon.)
            row.add_prefix(&crate::apps_page::tile(checklist_look(&item.kind)));
            row.add_prefix(&check);
            list.append(&row);
            boxes.push((item.id.clone(), check));
        }
        self.ask.append(&list);
        if !done.is_empty() {
            self.ask.append(&done_list(done));
        }
        let cancel = gtk::Button::builder()
            .label("Cancel")
            .css_classes(["pill"])
            .build();
        let start = gtk::Button::builder()
            .label("Start")
            .css_classes(["pill", "suggested-action"])
            .build();
        self.fill_bar(note, &[&cancel, &start]);
        let send = Rc::new(send);
        // Nothing ticked: Start has nothing to do.
        let update = {
            let boxes: Vec<gtk::CheckButton> = boxes.iter().map(|(_, c)| c.clone()).collect();
            let start = start.clone();
            Rc::new(move || start.set_sensitive(boxes.iter().any(|c| c.is_active())))
        };
        for (_, c) in &boxes {
            let update = update.clone();
            c.connect_toggled(move |_| update());
        }
        start.connect_clicked(glib::clone!(
            #[strong]
            send,
            move |_| {
                let ticked = boxes
                    .iter()
                    .filter(|(_, c)| c.is_active())
                    .map(|(id, _)| id.clone())
                    .collect();
                send(Answer::Picked(ticked));
            }
        ));
        cancel.connect_clicked(move |_| send(Answer::Cancel));
        start.grab_focus();
    }

    /// A yes-or-no question: its words fill the page, its buttons are in the bar.
    pub(crate) fn yes_no(
        &self,
        text: &str,
        yes: &str,
        no: &str,
        default: bool,
        send: impl Fn(Answer) + 'static,
    ) {
        // "Continue?" before the upgrade's steps: the page says what it's about.
        let (head, intro, note) = if text == "Continue?" && self.cmd == Cmd::Upgrade {
            let (intro, note) = intro(self.cmd, self.mode, &self.header.borrow());
            ("Finish the Ubuntu Upgrade?".to_owned(), intro, note)
        } else {
            (said(text, self.mode), String::new(), None)
        };
        self.question_page(&head, &intro);
        let no_button = gtk::Button::builder()
            .label(no)
            .css_classes(["pill"])
            .build();
        let yes_button = gtk::Button::builder()
            .label(yes)
            .css_classes(["pill", "suggested-action"])
            .build();
        self.fill_bar(note, &[&no_button, &yes_button]);
        let stops = no == "Cancel" || no == "Stop";
        let send = Rc::new(send);
        yes_button.connect_clicked(glib::clone!(
            #[strong]
            send,
            move |_| send(Answer::Yes)
        ));
        no_button.connect_clicked(move |_| send(if stops { Answer::Cancel } else { Answer::No }));
        if default {
            yes_button.grab_focus();
        } else {
            no_button.grab_focus();
        }
    }

    /// An answer was given: back to the spinner.
    pub(crate) fn answered(&self) {
        self.show_running();
    }

    /// How it ended: a big circle, the heading and its sentence, the note, what came in
    /// (Get Changes), every step with what it did, the notes, and the buttons in the bar.
    pub(crate) fn finish(self: &Rc<Self>, ok: bool, cancelled: bool, pulled: Option<&Pulled>) {
        self.running.set_visible(false);
        self.ask.set_visible(false);
        let steps = self.steps.borrow().clone();
        let error = self.error.borrow().clone();
        let e = ending(&Facts {
            cmd: self.cmd,
            mode: self.mode,
            ok,
            cancelled,
            steps: &steps,
            pulled,
            error: error.as_deref(),
        });
        let tone = match e.tone {
            Tone::Ok => "ok",
            Tone::Warn => "warn",
            Tone::Dim => "dim",
        };
        let circle = gtk::Box::builder()
            .halign(gtk::Align::Center)
            .margin_top(12)
            .css_classes(["run-circle", tone])
            .build();
        circle.append(
            &gtk::Image::builder()
                .icon_name(e.icon)
                .pixel_size(44)
                .hexpand(true)
                .build(),
        );
        self.end.append(&circle);
        // The heading and its sentence close together, under the circle.
        let heading = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .build();
        heading.append(
            &gtk::Label::builder()
                .label(&e.head)
                .wrap(true)
                .justify(gtk::Justification::Center)
                .css_classes(["title-1"])
                .build(),
        );
        if !e.sentence.is_empty() {
            heading.append(
                &gtk::Label::builder()
                    .label(&e.sentence)
                    .wrap(true)
                    .justify(gtk::Justification::Center)
                    .css_classes(["dim-label"])
                    .build(),
            );
        }
        self.end.append(&heading);
        if let Some(note) = &e.note {
            self.end.append(&note_box(note));
        }
        // What came in, by name, and the other commands' steps say what they did.
        if self.cmd == Cmd::Pull && !e.rows.is_empty() {
            let group = adw::PreferencesGroup::builder().title(e.rows_title).build();
            for r in &e.rows {
                group.add(
                    &adw::ActionRow::builder()
                        .title(glib::markup_escape_text(&r.title))
                        .subtitle(glib::markup_escape_text(&r.sub))
                        .build(),
                );
            }
            self.end.append(&group);
        }
        if !cancelled && !steps.is_empty() {
            let group = adw::PreferencesGroup::builder().title("Every Step").build();
            for s in &steps {
                let (icon, class) = match &s.outcome {
                    Some(Outcome::Done) => ("object-select-symbolic", "success"),
                    Some(Outcome::Failed(_)) => ("dialog-warning-symbolic", "warning"),
                    Some(Outcome::Skipped(_)) | None => {
                        ("action-unavailable-symbolic", "dim-label")
                    }
                };
                let image = gtk::Image::from_icon_name(icon);
                image.add_css_class(class);
                let row = adw::ActionRow::builder()
                    .title(glib::markup_escape_text(&s.name))
                    .title_lines(0)
                    .subtitle(glib::markup_escape_text(&what(s, self.mode)))
                    .subtitle_lines(0)
                    .build();
                row.add_prefix(&image);
                group.add(&row);
            }
            self.end.append(&group);
        }
        // What's still yours to do, as the command said it.
        let notes = self.notes.borrow();
        if !notes.is_empty() && !cancelled {
            let title = self
                .notes_title
                .borrow()
                .clone()
                .unwrap_or_else(|| "Next".into());
            let group = adw::PreferencesGroup::builder()
                .title(glib::markup_escape_text(&title))
                .build();
            for n in notes.iter() {
                let (shown, _) = plain_or_short(Say::Hint, &said(n, self.mode), self.mode);
                let row = adw::ActionRow::builder()
                    .title(glib::markup_escape_text(&shown))
                    .title_lines(0)
                    .build();
                row.add_prefix(&gtk::Image::from_icon_name("dialog-information-symbolic"));
                group.add(&row);
            }
            self.end.append(&group);
        }
        self.end.set_visible(true);
        self.actions(e.acts);
    }

    fn actions(self: &Rc<Self>, acts: Acts) {
        let button = |label: &str, suggested: bool| {
            let b = gtk::Button::builder().label(label).build();
            b.add_css_class("pill");
            if suggested {
                b.add_css_class("suggested-action");
            }
            b
        };
        // Back to the page it came from, then (maybe) the next command's page.
        let go = |b: &gtk::Button, next: Option<Kind>| {
            let ui = self.ui.clone();
            b.connect_clicked(move |_| {
                ui.nav.pop();
                if let Some(k) = next.clone() {
                    ui.start_native(k);
                }
            });
        };
        let mut buttons = Vec::new();
        match acts {
            Acts::Apply { apps } => {
                if apps {
                    let b = button("Install the New Apps", false);
                    go(&b, Some(Kind::Apps(None)));
                    buttons.push(b);
                }
                let b = button("Apply the Changes", true);
                go(&b, Some(Kind::Install));
                buttons.push(b);
            }
            Acts::Retry | Acts::Again => {
                let close = button("Close", false);
                go(&close, None);
                let again = button(
                    if acts == Acts::Retry {
                        "Try Again"
                    } else {
                        "Start Again"
                    },
                    true,
                );
                go(&again, Some(self.kind.clone()));
                buttons.push(close);
                buttons.push(again);
            }
            Acts::Done => {
                let b = button("Done", true);
                go(&b, None);
                buttons.push(b);
            }
        }
        let refs: Vec<&gtk::Button> = buttons.iter().collect();
        self.fill_bar(None, &refs);
        if let Some(last) = buttons.last() {
            last.grab_focus();
        }
    }
}

/// A tinted box with an information icon: what to know before going on.
fn note_box(text: &str) -> gtk::Box {
    let b = gtk::Box::builder()
        .spacing(10)
        .css_classes(["note-box"])
        .build();
    let icon = gtk::Image::from_icon_name("dialog-information-symbolic");
    icon.set_valign(gtk::Align::Start);
    icon.add_css_class("accent");
    b.append(&icon);
    b.append(
        &gtk::Label::builder()
            .label(text)
            .xalign(0.0)
            .wrap(true)
            .hexpand(true)
            .build(),
    );
    b
}

/// "20 already done", with Show Them: what's done is folded away, a chip each when shown.
fn done_line(n: usize) -> String {
    format!("{n} already done")
}

fn done_list(done: &[String]) -> gtk::Box {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let tick = gtk::Image::from_icon_name("object-select-symbolic");
    tick.add_css_class("success");
    line.append(&tick);
    line.append(
        &gtk::Label::builder()
            .label(done_line(done.len()))
            .xalign(0.0)
            .css_classes(["dim-label"])
            .build(),
    );
    let show = gtk::Button::builder()
        .label("Show Them")
        .css_classes(["flat"])
        .valign(gtk::Align::Center)
        .build();
    line.append(&show);
    let chips = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .column_spacing(6)
        .row_spacing(6)
        .max_children_per_line(30)
        .build();
    for d in done {
        chips.append(
            &gtk::Label::builder()
                .label(words::sentence(d))
                .css_classes(["done-chip"])
                .build(),
        );
    }
    let revealer = gtk::Revealer::builder().child(&chips).build();
    show.connect_clicked(glib::clone!(
        #[weak]
        revealer,
        move |b| {
            let open = !revealer.reveals_child();
            revealer.set_reveal_child(open);
            b.set_label(if open { "Hide Them" } else { "Show Them" });
        }
    ));
    let out = gtk::Box::new(gtk::Orientation::Vertical, 8);
    out.append(&line);
    out.append(&revealer);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_done_line() {
        assert_eq!(done_line(20), "20 already done");
        assert_eq!(words::sentence("weekly updates"), "Weekly updates");
    }
    use dot_core::pull::RepoPulled;

    fn step(label: &str, outcome: Option<Outcome>) -> Step {
        Step {
            id: label.into(),
            label: label.into(),
            name: label.into(),
            outcome,
            already: false,
            last: None,
            changed: Vec::new(),
        }
    }

    fn facts<'a>(cmd: Cmd, ok: bool, steps: &'a [Step], pulled: Option<&'a Pulled>) -> Facts<'a> {
        Facts {
            cmd,
            mode: Mode::Plain,
            ok,
            cancelled: false,
            steps,
            pulled,
            error: None,
        }
    }

    fn commit(s: &str) -> Commit {
        Commit {
            subject: s.into(),
            when: "2 hours ago".into(),
        }
    }

    fn pulled(code: u8, changed: &[&str], repos: Vec<(bool, Got)>) -> Pulled {
        Pulled {
            code,
            changed: changed.iter().map(|s| s.to_string()).collect(),
            repos: repos
                .into_iter()
                .map(|(notes, got)| RepoPulled { notes, got })
                .collect(),
        }
    }

    #[test]
    fn get_changes_names_what_came_in_and_offers_to_apply_it() {
        let p = pulled(
            0,
            &["site/apps.json"],
            vec![
                (
                    false,
                    Got::Came(vec![commit("Add ONLYOFFICE"), commit("Smaller dock icons")]),
                ),
                (true, Got::UpToDate),
            ],
        );
        let e = ending(&facts(Cmd::Pull, true, &[], Some(&p)));
        assert_eq!(e.head, "2 Changes Came In");
        assert_eq!(
            e.sentence,
            "Both are for your settings. Your notes were already up to date."
        );
        assert_eq!(e.rows_title, "What Came In");
        assert_eq!(e.rows[0].title, "Add ONLYOFFICE");
        assert_eq!(e.rows[0].sub, "2 hours ago · Your settings");
        assert_eq!(e.acts, Acts::Apply { apps: true });
        assert!(e.note.is_some());
        assert_eq!(e.tone, Tone::Ok);
    }

    #[test]
    fn notes_alone_need_nothing_applied() {
        let p = pulled(
            0,
            &[],
            vec![
                (false, Got::UpToDate),
                (true, Got::Came(vec![commit("A note")])),
            ],
        );
        let e = ending(&facts(Cmd::Pull, true, &[], Some(&p)));
        assert_eq!(e.head, "1 Change Came In");
        assert_eq!(
            e.sentence,
            "It's for your notes. Your settings were already up to date."
        );
        assert_eq!(e.acts, Acts::Done);
        assert_eq!(e.note, None);
    }

    #[test]
    fn changes_in_both_are_counted_for_each() {
        let p = pulled(
            0,
            &["home/x"],
            vec![
                (false, Got::Came(vec![commit("a")])),
                (true, Got::Came(vec![commit("b"), commit("c")])),
            ],
        );
        let e = ending(&facts(Cmd::Pull, true, &[], Some(&p)));
        assert_eq!(e.head, "3 Changes Came In");
        assert_eq!(
            e.sentence,
            "1 is for your settings and 2 are for your notes."
        );
        assert_eq!(e.acts, Acts::Apply { apps: false });
    }

    #[test]
    fn nothing_new_and_offline_say_so() {
        let p = pulled(0, &[], vec![(false, Got::UpToDate), (true, Got::UpToDate)]);
        let e = ending(&facts(Cmd::Pull, true, &[], Some(&p)));
        assert_eq!(e.head, "Already Up to Date");
        assert_eq!(e.acts, Acts::Done);
        let off = Got::Failed("couldn't reach GitHub".into());
        let p = pulled(1, &[], vec![(false, off.clone()), (true, off)]);
        let e = ending(&facts(Cmd::Pull, false, &[], Some(&p)));
        assert_eq!(e.head, "Couldn't Reach GitHub");
        assert_eq!(e.acts, Acts::Retry);
        assert_eq!(e.icon, "network-offline-symbolic");
    }

    #[test]
    fn a_repo_that_couldnt_be_pulled_says_why() {
        let p = pulled(
            1,
            &[],
            vec![
                (
                    false,
                    Got::Failed("this computer has its own new changes too".into()),
                ),
                (true, Got::UpToDate),
            ],
        );
        let e = ending(&facts(Cmd::Pull, false, &[], Some(&p)));
        assert_eq!(e.head, "Didn't Finish");
        assert_eq!(
            e.sentence,
            "Your settings couldn't be updated: this computer has its own new changes too."
        );
        assert_eq!(e.acts, Acts::Retry);
    }

    #[test]
    fn a_failed_step_is_named_with_why() {
        let steps = [
            step("Fonts", Some(Outcome::Done)),
            step(
                "GNOME extensions",
                Some(Outcome::Failed("extensions.gnome.org didn't answer".into())),
            ),
        ];
        let e = ending(&facts(Cmd::Install, false, &steps, None));
        assert_eq!(e.head, "One Part Didn't Finish");
        assert_eq!(
            e.sentence,
            "GNOME extensions didn't finish. Everything else is done."
        );
        assert_eq!(e.rows_title, "Didn't Finish");
        assert_eq!(e.rows.len(), 1);
        assert!(e.rows[0].bad);
        assert_eq!(e.acts, Acts::Retry);
        assert_eq!(
            what(&steps[1], Mode::Developer),
            "extensions.gnome.org didn't answer"
        );
    }

    #[test]
    fn install_says_everything_is_in_place() {
        let steps = [
            step("Fonts", Some(Outcome::Done)),
            step("Links", Some(Outcome::Done)),
        ];
        let e = ending(&facts(Cmd::Install, true, &steps, None));
        assert_eq!(e.head, "Everything Was Already in Place");
        assert_eq!(e.sentence, "Nothing needed changing.");
        assert!(e.rows.is_empty());
    }

    #[test]
    fn install_names_the_parts_that_changed() {
        let mut flatpaks = step("Flatpak apps", Some(Outcome::Done));
        flatpaks.changed = vec!["Readest".into()];
        let mut code = step("VS Code extensions", Some(Outcome::Done));
        code.changed = vec![
            "catppuccin.catppuccin-vsc".into(),
            "rust-lang.rust-analyzer".into(),
        ];
        let steps = [
            step("Fonts", Some(Outcome::Done)),
            code,
            flatpaks,
            step("Links", Some(Outcome::Done)),
            step("Obsidian", Some(Outcome::Skipped("not chosen".into()))),
        ];
        let e = ending(&facts(Cmd::Install, true, &steps, None));
        assert_eq!(e.head, "2 Parts Needed a Change");
        assert_eq!(e.sentence, "The other 2 were already right.");
        assert_eq!(e.rows_title, "What Changed");
        let rows: Vec<(&str, &str)> = e
            .rows
            .iter()
            .map(|r| (r.title.as_str(), r.sub.as_str()))
            .collect();
        // In Plain mode, an extension's ID is counted, and an app's name is shown.
        assert_eq!(
            rows,
            [
                ("VS Code extensions", "2 changes"),
                ("Flatpak apps", "Readest")
            ]
        );
        for r in &e.rows {
            assert!(dot_core::plain::is_plain(&r.sub), "{}", r.sub);
        }
        assert!(dot_core::plain::is_plain(&e.head) && dot_core::plain::is_plain(&e.sentence));
    }

    #[test]
    fn a_part_that_changed_says_what_in_each_mode() {
        let ids = [
            "a.b".to_owned(),
            "c.d".to_owned(),
            "e.f".to_owned(),
            "g.h".to_owned(),
        ];
        assert_eq!(changes_shown(&ids, Mode::Developer), "a.b, c.d and 2 more");
        assert_eq!(changes_shown(&ids, Mode::Plain), "4 changes");
        assert_eq!(
            changes_shown(&["Readest".to_owned()], Mode::Plain),
            "Readest"
        );
        assert_eq!(
            changes_shown(&["wallpaper and lock screen set".to_owned()], Mode::Plain),
            "Wallpaper and lock screen set"
        );
    }

    #[test]
    fn apps_list_what_was_set_up_and_count_what_was_already_done() {
        let mut already = step("Install: Chrome", Some(Outcome::Done));
        already.already = true;
        let steps = [
            step("Install: Steam", Some(Outcome::Done)),
            step(TOGETHER, Some(Outcome::Done)),
            already,
            step("Set up: weekly updates", Some(Outcome::Done)),
            step("Install: VLC", Some(Outcome::Skipped("not chosen".into()))),
        ];
        let e = ending(&facts(Cmd::Apps, true, &steps, None));
        assert_eq!(e.head, "2 Things Set Up");
        assert_eq!(
            e.rows.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(),
            ["Install: Steam", "Set up: weekly updates"]
        );
        assert_eq!(e.same.as_deref(), Some("1 other thing was already done."));
        assert_eq!(
            e.sentence,
            "Apps update along with the rest of Ubuntu from now on."
        );
    }

    #[test]
    fn one_app_from_the_apps_page_is_named() {
        let steps = [
            step("Install: ONLYOFFICE", Some(Outcome::Done)),
            step(TOGETHER, Some(Outcome::Done)),
        ];
        let e = ending(&facts(Cmd::AppsOne, true, &steps, None));
        assert_eq!(e.head, "ONLYOFFICE Is Installed");
        assert!(e.rows.is_empty());
    }

    #[test]
    fn cancelled_changes_nothing_and_can_start_again() {
        let mut f = facts(Cmd::Apps, true, &[], None);
        f.cancelled = true;
        let e = ending(&f);
        assert_eq!(e.head, "Nothing Changed");
        assert_eq!(e.sentence, "Nothing was set up.");
        assert_eq!(e.acts, Acts::Again);
    }

    #[test]
    fn an_error_before_any_step_is_the_sentence() {
        let mut f = facts(Cmd::Apps, false, &[], None);
        f.error = Some("Needs curl first");
        let e = ending(&f);
        assert_eq!(e.head, "Didn't Finish");
        assert_eq!(e.sentence, "Needs curl first");
        assert_eq!(e.acts, Acts::Retry);
    }

    #[test]
    fn every_ending_reads_plain() {
        let p = pulled(
            0,
            &["home/x"],
            vec![(false, Got::Came(vec![commit("x")])), (true, Got::UpToDate)],
        );
        for e in [
            ending(&facts(Cmd::Pull, true, &[], Some(&p))),
            ending(&facts(
                Cmd::Install,
                true,
                &[step("a", Some(Outcome::Done))],
                None,
            )),
            ending(&facts(Cmd::Upgrade, true, &[], None)),
            ending(&facts(Cmd::Sources, true, &[], None)),
        ] {
            for text in [&e.head, &e.sentence].into_iter().chain(e.note.as_ref()) {
                assert!(dot_core::plain::is_plain(text), "{text}");
            }
        }
    }

    #[test]
    fn each_step_says_what_it_did() {
        let mut s = step("Flatpak apps", Some(Outcome::Done));
        assert_eq!(what(&s, Mode::Plain), "Done");
        s.last = step_line("• 1 new: Readest", Mode::Plain);
        assert_eq!(what(&s, Mode::Plain), "1 new: Readest");
        s.already = true;
        assert_eq!(what(&s, Mode::Plain), "Already done");
        let skipped = step("VLC", Some(Outcome::Skipped("not chosen".into())));
        assert_eq!(what(&skipped, Mode::Plain), "Not chosen");
        assert_eq!(what(&step("Fonts", None), Mode::Plain), "Not started");
        // Plain doesn't show a line with a path in it. Developer does.
        assert_eq!(step_line("linked: ~/.config/bat", Mode::Plain), None);
        assert!(step_line("linked: ~/.config/bat", Mode::Developer).is_some());
    }

    #[test]
    fn the_intro_leaves_the_password_to_the_bar() {
        let header = [
            "Switches app update sources back on, updates everything, puts back apps".to_owned(),
            "the NVIDIA driver. Needs your password once.".to_owned(),
        ];
        let (text, note) = intro(Cmd::Upgrade, Mode::Developer, &header);
        assert!(text.ends_with("the NVIDIA driver."), "{text}");
        assert_eq!(note, Some("Needs your password once"));
        let (text, _) = intro(Cmd::Upgrade, Mode::Plain, &header);
        assert!(dot_core::plain::is_plain(&text), "{text}");
    }
}
