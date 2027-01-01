//! The words of the pages with live progress (Get Changes, Your Settings and Desktop, Apps and
//! Firewall, the upgrade): what each says while it runs, what a step did, and how it ended.

use super::command::Kind;
use super::messages::{Say, plain_or_short, said};
use super::mode::Mode;
use super::words;
use crate::pull::{Commit, Got, Pulled};
use crate::ui::Outcome;

/// The commands with this page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cmd {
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
    pub fn of(kind: &Kind) -> Option<Cmd> {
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
    pub fn running(self, mode: Mode) -> String {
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
pub const TOGETHER: &str = "Install: the apps above, together";

/// A step as the page knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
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
pub enum Tone {
    Ok,
    Warn,
    Dim,
}

/// The buttons at the end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Acts {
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
pub struct Row {
    pub title: String,
    pub sub: String,
    pub bad: bool,
}

/// How it ended, in words: everything the end of the page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ending {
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
pub struct Facts<'a> {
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
pub fn why_shown(why: &str, mode: Mode) -> String {
    plain_or_short(Say::Warn, &said(why, mode), mode).0
}

pub fn ending(f: &Facts) -> Ending {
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

pub fn whose(notes: bool) -> &'static str {
    if notes { "your notes" } else { "your settings" }
}

pub fn pull_ending(f: &Facts) -> Ending {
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
                after.push(if f.mode == Mode::Plain && !crate::plain::is_plain(&why) {
                    format!("{who} couldn't be updated. What happened is under Details.")
                } else {
                    format!("{who} couldn't be updated: {}.", why.trim_end_matches('.'))
                })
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

pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// What a step did, in a few words: what it last said, or how it ended.
pub fn what(step: &Step, mode: Mode) -> String {
    match &step.outcome {
        None => "Not started".into(),
        Some(Outcome::Failed(why)) => why_shown(why, mode),
        Some(Outcome::Skipped(why)) => why_shown(why, mode),
        Some(Outcome::Done) if step.already => "Already done".into(),
        Some(Outcome::Done) => step.last.clone().unwrap_or_else(|| "Done".into()),
    }
}

/// A line a step said, as its "what it did": None when Plain can't show it.
pub fn step_line(line: &str, mode: Mode) -> Option<String> {
    let line = line.strip_prefix("• ").unwrap_or(line).trim();
    if line.is_empty() {
        return None;
    }
    let shown = said(line, mode);
    (mode == Mode::Developer || crate::plain::is_plain(&shown)).then_some(shown)
}

/// What a part changed, in a line: in Developer mode as it said it, and in Plain mode the same
/// when it's in plain words (an app's name), else how many ("2 changes").
pub fn changes_shown(changed: &[String], mode: Mode) -> String {
    let shown: Vec<String> = changed.iter().map(|c| said(c, mode)).collect();
    let id = |c: &str| !c.contains(' ') && c.contains(['.', '@', '/']);
    let readable =
        mode == Mode::Developer || shown.iter().all(|c| crate::plain::is_plain(c) && !id(c));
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
pub fn checklist_look(kind: &str) -> (&'static str, &'static str) {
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
pub fn icon(cmd: Cmd) -> &'static str {
    match cmd {
        Cmd::Pull => "dot-cloud-down-symbolic",
        Cmd::Install => "preferences-desktop-symbolic",
        Cmd::Apps | Cmd::AppsOne => "dot-apps-symbolic",
        Cmd::Upgrade | Cmd::Sources => "software-update-available-symbolic",
    }
}

/// The page's intro over a question, from the command's own words.
pub fn intro(cmd: Cmd, mode: Mode, header: &[String]) -> (String, Option<&'static str>) {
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

/// "20 already done", with Show Them: what's done is folded away, a chip each when shown.
pub fn done_line(n: usize) -> String {
    format!("{n} already done")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pull::RepoPulled;

    #[test]
    fn the_done_line() {
        assert_eq!(done_line(20), "20 already done");
        assert_eq!(words::sentence("weekly updates"), "Weekly updates");
    }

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
            assert!(crate::plain::is_plain(&r.sub), "{}", r.sub);
        }
        assert!(crate::plain::is_plain(&e.head) && crate::plain::is_plain(&e.sentence));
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
                assert!(crate::plain::is_plain(text), "{text}");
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
        assert!(crate::plain::is_plain(&text), "{text}");
    }
}
