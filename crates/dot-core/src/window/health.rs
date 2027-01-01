//! The Health page's words, counts and order: the check's events as sections and rows, the
//! steps Fix takes, and the tally the Overview shows.

use super::mode::Mode;
use super::words;
use crate::findings;
use crate::ui::{Event, FixStep, Mark, Rank};

/// One thing the check looked at.
pub struct Check {
    pub mark: Mark,
    pub text: String,
    /// For a problem, why it matters.
    pub why: Option<String>,
    /// The same, in plain words, when the sentence has developer's words in it.
    pub plain_why: Option<String>,
    pub fix: Option<String>,
    /// Plain mode's title for it ("" when the check gave none).
    pub plain: String,
    /// For a fix with no button: what to do, in plain words.
    pub plain_fix: Option<String>,
    /// One of the developer tools: Plain mode hides it.
    pub dev: bool,
    /// For a problem, how much it matters.
    pub rank: Rank,
    /// For a problem, the Fix page's step that fixes it.
    pub step: Option<FixStep>,
}

/// One of the check's sections and what it found.
pub struct Section {
    pub title: String,
    pub checks: Vec<Check>,
}

impl Section {
    pub fn count(&self, mark: Mark) -> usize {
        self.checks.iter().filter(|c| c.mark == mark).count()
    }

    /// Its checks that count: fine or needing you (notes don't).
    pub fn counted(&self) -> usize {
        self.count(Mark::Ok) + self.count(Mark::Bad)
    }
}

/// The sentence under "Checking This Computer…".
pub fn loading_about(mode: Mode) -> &'static str {
    match mode {
        Mode::Plain => "Is it still set up the way your settings say?",
        Mode::Developer => "Is it still set up the way the dotfiles say?",
    }
}

/// The check's events as sections. A check before any section gets one without a title.
pub fn sections(events: &[Event]) -> Vec<Section> {
    let mut out: Vec<Section> = Vec::new();
    for e in events {
        match e {
            Event::Section(title) => {
                let title = match title.rsplit_once(" (dot ") {
                    Some((what, _)) if title.ends_with(')') => what,
                    _ => title,
                };
                out.push(Section {
                    title: words::title(title),
                    checks: Vec::new(),
                });
            }
            Event::Check {
                mark,
                text,
                why,
                plain_why,
                fix,
                plain,
                plain_fix,
                dev,
                rank,
                step,
            } => {
                if out.is_empty() {
                    out.push(Section {
                        title: "Checks".into(),
                        checks: Vec::new(),
                    });
                }
                if let Some(s) = out.last_mut() {
                    s.checks.push(Check {
                        mark: *mark,
                        text: text.clone(),
                        why: why.clone(),
                        plain_why: plain_why.clone(),
                        fix: fix.clone(),
                        plain: plain.clone(),
                        plain_fix: plain_fix.clone(),
                        dev: *dev,
                        rank: *rank,
                        step: step.clone(),
                    });
                }
            }
            _ => {}
        }
    }
    out.retain(|s| !s.checks.is_empty());
    out
}

/// What a row says: its title, its subtitle's lines and, in Plain, what goes under Details.
#[derive(Debug, PartialEq)]
pub struct RowText {
    pub title: String,
    pub subtitle: Vec<String>,
    pub details: Option<String>,
}

/// A check's row words for the mode. Developer is as the row has always been. Plain: the
/// title is the check's plain one, the subtitle its section and why (a fix with no button
/// says what to do in plain words), and the technical text goes under Details.
/// `section`: the section it's in, said first (in Needs You).
pub fn row_text(c: &Check, section: Option<&str>, mode: Mode) -> RowText {
    row_text_for(c, section, mode, false)
}

/// `row_text`, for a command's page when `all_fixes`: Developer says "Fix: …" for every row
/// with a fix, optional notes included, as the page always has.
pub fn row_text_for(c: &Check, section: Option<&str>, mode: Mode, all_fixes: bool) -> RowText {
    let section = section.map(|s| words::section_title(s, mode));
    let (title, list) = words::split(&c.text);
    let button = c.fix.as_deref().and_then(fix_button);
    let how = match (c.mark, c.fix.as_deref(), button) {
        (Mark::Bad, Some(f), None) => Some(f),
        _ => None,
    };
    // Its section and why it matters first, then what the check listed, then how to fix
    // it by hand.
    let why = match mode {
        Mode::Plain => c.plain_why.as_deref().or(c.why.as_deref()),
        Mode::Developer => c.why.as_deref(),
    };
    let first = match (section, why) {
        (Some(s), Some(w)) => Some(format!("{s} · {w}")),
        (Some(s), None) => Some(s),
        (None, w) => w.map(str::to_owned),
    };
    if mode == Mode::Plain && !c.plain.is_empty() {
        let hand = how.and(c.plain_fix.clone());
        let details = match (how, &hand) {
            (Some(f), Some(_)) => format!("{}\nFix: {}", c.text, words::commands(f, mode)),
            _ => c.text.clone(),
        };
        return RowText {
            title: c.plain.clone(),
            subtitle: first.into_iter().chain(hand).collect(),
            details: Some(details),
        };
    }
    RowText {
        title,
        subtitle: first
            .into_iter()
            .chain(list)
            .chain(
                how.or(c.fix.as_deref().filter(|_| all_fixes))
                    .map(|f| format!("Fix: {}", words::commands(f, mode))),
            )
            .collect(),
        details: None,
    }
}

/// How many problems Plain mode hides (the developer tools'), or none in Developer mode.
pub fn hidden_problems(sections: &[Section], mode: Mode) -> usize {
    if mode == Mode::Developer {
        return 0;
    }
    sections
        .iter()
        .flat_map(|s| &s.checks)
        .filter(|c| c.dev && c.mark == Mark::Bad)
        .count()
}

/// The quiet row's title for the problems Plain mode hides.
pub fn quiet_title(n: usize) -> String {
    match n {
        1 => "1 developer item needs you".into(),
        n => format!("{n} developer items need you"),
    }
}

/// Whether a check shows in the mode: Plain leaves out the developer tools.
pub fn shown(c: &Check, mode: Mode) -> bool {
    mode == Mode::Developer || !c.dev
}

/// The section whose checks show under the tiles: the one picked, if it's still there.
/// None until a tile is picked: what needs you is already listed above them.
pub fn pick(sections: &[Section], before: Option<&str>) -> Option<usize> {
    before.and_then(|t| sections.iter().position(|s| s.title == t))
}

/// "1 problem", "14 problems".
pub fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// One of the Fix page's steps, as the steps card shows it.
#[derive(Debug, PartialEq)]
pub struct StepLine {
    pub key: &'static str,
    pub title: String,
    /// What it fixes: "14 problems, 2 important".
    pub fixes: String,
    /// It only opens something: you finish it.
    pub yours: bool,
}

/// What Fix does for the problems found: its steps, in its order. Every problem counts for
/// the steps (Fix fixes them all), but each step says only the problems the mode lists, and
/// in Plain how many developer items it fixes too.
pub fn step_lines(sections: &[Section], mode: Mode) -> Vec<StepLine> {
    let bad: Vec<&Check> = sections
        .iter()
        .flat_map(|s| &s.checks)
        .filter(|c| c.mark == Mark::Bad)
        .collect();
    findings::fix_plan(bad.iter().filter_map(|c| c.step.as_ref()))
        .into_iter()
        .map(|step| {
            let mine: Vec<&&Check> = bad
                .iter()
                .filter(|c| c.step.as_ref().is_some_and(|s| s.key == step.key))
                .collect();
            let listed = mine.iter().filter(|c| shown(c, mode)).count();
            let important = mine
                .iter()
                .filter(|c| shown(c, mode) && c.rank == Rank::Important)
                .count();
            let hidden = mine.len() - listed;
            let mut fixes = String::new();
            if listed > 0 {
                fixes = count(listed, "problem", "problems");
                if important > 0 {
                    fixes.push_str(&format!(", {important} important"));
                }
            }
            if hidden > 0 {
                let dev = count(hidden, "developer item", "developer items");
                fixes = if fixes.is_empty() {
                    dev
                } else {
                    format!("{fixes} and {dev}")
                };
            }
            if fixes.is_empty() {
                // Save to GitHub, after the snapshots: nothing of its own.
                fixes = "Sends the saved copy to GitHub".into();
            }
            StepLine {
                key: step.key,
                title: step.name.shown(mode == Mode::Plain).to_owned(),
                fixes,
                yours: step.yours,
            }
        })
        .collect()
}

/// The problems the mode lists that no step fixes (your notes, a restart): their titles.
pub fn by_hand(sections: &[Section], mode: Mode) -> Vec<String> {
    sections
        .iter()
        .flat_map(|s| &s.checks)
        .filter(|c| c.mark == Mark::Bad && c.step.is_none() && shown(c, mode))
        .map(|c| row_text(c, None, mode).title)
        .collect()
}

/// The button's label: how many steps Fix takes.
pub fn fix_label(steps: usize) -> String {
    format!("Fix in {}…", count(steps, "Step", "Steps"))
}

/// Under the button: how many of the listed problems the steps fix by themselves (not the
/// ones a step only opens something for, nor the ones no step fixes).
pub fn fix_reach(sections: &[Section], mode: Mode) -> String {
    let listed: Vec<&Check> = sections
        .iter()
        .flat_map(|s| &s.checks)
        .filter(|c| c.mark == Mark::Bad && shown(c, mode))
        .collect();
    let fixed = listed
        .iter()
        .filter(|c| c.step.as_ref().is_some_and(|s| !s.yours))
        .count();
    if fixed == listed.len() {
        format!("Fixes all {fixed}")
    } else {
        format!("Fixes {fixed} of {}", listed.len())
    }
}

/// A step's icon and its tile's colour, by its key.
pub fn step_look(key: &str) -> (&'static str, &'static str) {
    match key {
        "pull" => ("dot-cloud-down-symbolic", "teal"),
        "tools" => ("utilities-terminal-symbolic", "slate"),
        "sources" => ("software-update-available-symbolic", "orange"),
        "app" => ("package-x-generic-symbolic", "blue"),
        "apps" => ("dot-apps-symbolic", "purple"),
        "install" => ("preferences-system-symbolic", "blue"),
        "ssh" => ("channel-secure-symbolic", "green"),
        "brave" => ("web-browser-symbolic", "orange"),
        "backups" => ("security-high-symbolic", "green"),
        "gh-keys" => ("channel-secure-symbolic", "crimson"),
        "save" => ("document-save-symbolic", "brown"),
        "push" => ("dot-cloud-up-symbolic", "teal"),
        _ => ("emblem-system-symbolic", "slate"),
    }
}

/// A fine check's words in the grid of ticks: its title, without ": set up" (the tick
/// says that).
pub fn tick_label(title: &str) -> &str {
    title.strip_suffix(": set up").unwrap_or(title)
}

/// A section's icon, from what it is about.
pub fn icon(title: &str) -> &'static str {
    let t = title.to_lowercase();
    if t.contains("dot app") {
        "package-x-generic-symbolic"
    } else if t.contains("link") {
        "insert-link-symbolic"
    } else if t.contains("terminal") {
        "utilities-terminal-symbolic"
    } else if t.starts_with("apps") {
        "dot-apps-symbolic"
    } else if t.contains("flatpak") || t.contains("extension") {
        "dot-addons-symbolic"
    } else if t.contains("safety") || t.contains("backup") {
        "security-high-symbolic"
    } else if t.contains("typography") {
        "font-x-generic-symbolic"
    } else if t.contains("saved") {
        "dot-cloud-up-symbolic"
    } else {
        "emblem-system-symbolic"
    }
}

/// "1 needs you", "3 need you", "All fine".
pub fn status(bad: usize) -> String {
    match bad {
        0 => "All fine".into(),
        1 => "1 needs you".into(),
        n => format!("{n} need you"),
    }
}

/// The page's heading: how many checks are fine, of all that count.
pub fn headline(ok: usize, total: usize) -> String {
    if total == 1 {
        format!("{ok} of 1 Check Is Fine")
    } else {
        format!("{ok} of {total} Checks Are Fine")
    }
}

/// The sentence under the bar: how many of the problems shown are important, and how many
/// can wait (the nice-to-have ones too).
pub fn summary(important: usize, wait: usize) -> String {
    let wait_words = |w: usize| match w {
        1 => "1 can wait".to_owned(),
        w => format!("{w} can wait"),
    };
    match (important, wait) {
        (0, 0) => "Nothing needs you.".into(),
        (0, w) => format!("Nothing is urgent: {}.", wait_words(w)),
        (i, 0) => format!("{i} {} important.", if i == 1 { "is" } else { "are" }),
        (i, w) => format!(
            "{i} {} important, {}.",
            if i == 1 { "is" } else { "are" },
            wait_words(w)
        ),
    }
}

/// A problem's tag: its word and its colour's class.
pub fn rank_tag(rank: Rank) -> (&'static str, &'static str) {
    match rank {
        Rank::Important => ("Important", "error"),
        Rank::CanWait => ("Can wait", "warning"),
        Rank::Nice => ("Nice to have", "neutral"),
    }
}

/// Whether a fix is one of the Overview's own steps (Save, Get Changes): its card leaves
/// that problem out while the big button already offers it.
pub fn github_step(fix: Option<&str>) -> bool {
    matches!(fix, Some("dot push" | "dot pull"))
}

/// What the check found, for the Overview's This Computer card.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tally {
    pub ok: usize,
    /// The checks that count: fine or needing you.
    pub total: usize,
    /// Each problem shown in the mode: how much it matters, and whether the Overview's
    /// own button fixes it.
    pub problems: Vec<(Rank, bool)>,
}

pub fn tally(sections: &[Section], mode: Mode) -> Tally {
    let checks = || sections.iter().flat_map(|s| &s.checks);
    let ok = checks().filter(|c| c.mark == Mark::Ok).count();
    let bad = checks().filter(|c| c.mark == Mark::Bad).count();
    Tally {
        ok,
        total: ok + bad,
        problems: checks()
            .filter(|c| c.mark == Mark::Bad && shown(c, mode))
            .map(|c| (c.rank, github_step(c.fix.as_deref())))
            .collect(),
    }
}

/// A check as the sidebar's search finds it.
pub struct Found {
    pub title: String,
    pub mark: Mark,
    pub rank: Rank,
}

/// The button for a fix the check names: (label, command). None for fixes done by hand.
pub fn fix_button(fix: &str) -> Option<(&'static str, &'static str)> {
    Some(match fix {
        "dot install" => ("Fix", "install"),
        "dot apps" => ("Fix", "apps-setup"),
        "dot ssh" => ("Set Up…", "ssh"),
        "dot push" => ("Save", "push"),
        "dot pull" => ("Get Changes", "pull"),
        "dot upgrade --sources-only" => ("Switch On", "sources"),
        // Backups is off: opens it, to switch automatic backups on there.
        _ if fix.starts_with("open Backups") => ("Open Backups", "backups"),
        // A newer dot app is pinned: installs it (it asks for your password).
        _ if fix.ends_with("scripts/install-app.sh") => ("Update…", "app-update"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        Check, Mark, Rank, RowText, StepLine, Tally, by_hand, fix_button, fix_label, fix_reach,
        github_step, headline, hidden_problems, pick, quiet_title, rank_tag, row_text,
        row_text_for, sections, status, step_lines, summary, tally, tick_label,
    };
    use crate::ui::{Event, FixStep, StepName};
    use crate::window::mode::Mode;
    use crate::window::words;

    fn check(mark: Mark, text: &str) -> Event {
        Event::Check {
            mark,
            text: text.into(),
            why: None,
            plain_why: None,
            fix: None,
            plain: String::new(),
            plain_fix: None,
            dev: false,
            rank: Rank::default(),
            step: None,
        }
    }

    #[test]
    fn the_check_as_sections() {
        let events = vec![
            Event::Section("Config links".into()),
            check(Mark::Ok, "all config files linked"),
            check(Mark::Info, "1 backup(s) of files the dotfiles replaced"),
            Event::Section("Apps and system jobs (dot apps)".into()),
            check(Mark::Ok, "Steam"),
            check(Mark::Bad, "weekly automatic updates"),
            Event::Section("Nothing here".into()),
        ];
        let s = sections(&events);
        assert_eq!(s.len(), 2, "a section with no checks isn't shown");
        assert_eq!(s[0].title, "Config Links");
        assert_eq!(s[1].title, "Apps and System Jobs", "(dot apps) is dropped");
        assert_eq!(
            (s[0].count(Mark::Ok), s[0].counted()),
            (1, 1),
            "notes don't count"
        );
        assert_eq!((s[1].count(Mark::Bad), s[1].counted()), (1, 2));
        // No section is open until you pick one (Needs You lists the problems), and the
        // one you picked stays picked while it's there.
        assert_eq!(pick(&s, None), None);
        assert_eq!(pick(&s, Some("Config Links")), Some(0));
        assert_eq!(pick(&s, Some("Gone")), None);
        assert_eq!(pick(&[], None), None);
    }

    fn step(key: &'static str, order: u8, title: &str, yours: bool) -> FixStep {
        FixStep {
            key,
            order,
            name: StepName::new(title),
            yours,
        }
    }

    fn problem(plain: &str, rank: Rank, step: Option<FixStep>, dev: bool) -> Event {
        Event::Check {
            mark: Mark::Bad,
            text: plain.to_lowercase(),
            why: None,
            plain_why: None,
            fix: None,
            plain: plain.into(),
            plain_fix: None,
            dev,
            rank,
            step,
        }
    }

    /// Fix counts its steps, not the problems: each step says what it fixes, the ones that
    /// only open something say you finish them, and what no step fixes is yours.
    #[test]
    fn what_fix_does_step_by_step() {
        let install = step(
            "install",
            5,
            "Links, extensions, settings, safety checks",
            false,
        );
        let events = vec![
            Event::Section("Safety".into()),
            problem(
                "Your name isn't set",
                Rank::Important,
                Some(install.clone()),
                false,
            ),
            problem("Fonts are off", Rank::CanWait, Some(install.clone()), false),
            problem(
                "Backups are off",
                Rank::Important,
                Some(step("backups", 8, "Automatic backups", true)),
                false,
            ),
            problem("Your notes aren't here", Rank::Important, None, false),
            problem(
                "Settings changed",
                Rank::Important,
                Some(step("save", 10, "Snapshots", false)),
                false,
            ),
            Event::Section("Apps".into()),
            problem(
                "Build tools: not set up",
                Rank::Nice,
                Some(step("apps", 4, "Apps, firewall, scheduled jobs", false)),
                true,
            ),
        ];
        let s = sections(&events);
        let lines = step_lines(&s, Mode::Plain);
        let keys: Vec<_> = lines.iter().map(|l| l.key).collect();
        assert_eq!(
            keys,
            ["apps", "install", "backups", "save", "push"],
            "the Fix page's order"
        );
        assert_eq!(
            lines[0],
            StepLine {
                key: "apps",
                title: "Apps, firewall, scheduled jobs".into(),
                fixes: "1 developer item".into(),
                yours: false,
            },
            "Plain counts what it hides"
        );
        assert_eq!(lines[1].fixes, "2 problems, 1 important");
        assert!(lines[2].yours, "Backups only opens");
        assert_eq!(lines[3].fixes, "1 problem, 1 important");
        assert_eq!(lines[4].fixes, "Sends the saved copy to GitHub");
        assert_eq!(step_lines(&s, Mode::Developer)[0].fixes, "1 problem");
        assert_eq!(fix_label(lines.len()), "Fix in 5 Steps…");
        assert_eq!(fix_label(1), "Fix in 1 Step…");
        // Of the 5 Plain lists: Backups you finish, your notes you do yourself.
        assert_eq!(fix_reach(&s, Mode::Plain), "Fixes 3 of 5");
        assert_eq!(fix_reach(&s, Mode::Developer), "Fixes 4 of 6");
        assert_eq!(by_hand(&s, Mode::Plain), ["Your notes aren't here"]);
        let fixed = sections(&events[..3]);
        assert_eq!(fix_reach(&fixed, Mode::Plain), "Fixes all 2");
        assert_eq!(tick_label("Google Chrome: set up"), "Google Chrome");
        assert_eq!(tick_label("The firewall is on"), "The firewall is on");
    }

    fn check_with(mark: Mark, text: &str, plain: &str, dev: bool) -> Check {
        Check {
            mark,
            text: text.into(),
            why: Some("Why it matters.".into()),
            plain_why: None,
            fix: Some("dot install".into()),
            plain: plain.into(),
            plain_fix: None,
            dev,
            rank: Rank::default(),
            step: None,
        }
    }

    fn found(mark: Mark, text: &str, plain: &str, dev: bool) -> Vec<Event> {
        vec![
            Event::Section("Terminal tools".into()),
            Event::Check {
                mark,
                text: text.into(),
                why: None,
                plain_why: None,
                fix: None,
                plain: plain.into(),
                plain_fix: None,
                dev,
                rank: Rank::default(),
                step: None,
            },
        ]
    }

    #[test]
    fn developer_rows_read_as_today() {
        let long =
            "snapshots out of date: apps/qBittorrent (gone), desktop-settings.dconf, dock.txt";
        let mut c = check_with(Mark::Bad, long, "Some saved settings are old", false);
        c.fix = Some("restart".into());
        let t = row_text(&c, Some("Config Links"), Mode::Developer);
        assert_eq!(t.title, words::split(long).0);
        assert_eq!(
            t.subtitle,
            vec![
                "Config Links · Why it matters.".to_string(),
                "apps/qBittorrent (gone), desktop-settings.dconf, dock.txt".into(),
                "Fix: restart".into(),
            ]
        );
        assert_eq!(t.details, None);
    }

    #[test]
    fn a_command_page_says_every_fix_in_developer() {
        // A note you may set up has a fix, no button on a command's page: main said it.
        let mut c = check_with(Mark::Info, "commits aren't signed", "Not signed", false);
        c.fix = Some("dot ssh".into());
        let t = row_text_for(&c, None, Mode::Developer, true);
        assert_eq!(
            t.subtitle,
            vec![
                "Why it matters.".to_string(),
                "Fix: “SSH and Signing”".into()
            ]
        );
        // Health's rows keep theirs to the rows with no button.
        assert_eq!(
            row_text(&c, None, Mode::Developer).subtitle,
            vec!["Why it matters.".to_string()]
        );
        // A button's fix on a ✘ row is said on a command's page too.
        let c = check_with(Mark::Bad, "fonts missing", "Fonts are missing", false);
        assert_eq!(
            row_text_for(&c, None, Mode::Developer, true).subtitle,
            vec![
                "Why it matters.".to_string(),
                "Fix: “Configs and Desktop”".into()
            ]
        );
    }

    #[test]
    fn plain_shows_the_plain_why_and_developer_the_original() {
        let mut c = check_with(Mark::Bad, "x", "X is off", false);
        c.why = Some("Your dotfiles set it up.".into());
        c.plain_why = Some("Your saved list includes it.".into());
        assert_eq!(
            row_text(&c, None, Mode::Plain).subtitle,
            vec!["Your saved list includes it.".to_string()]
        );
        assert_eq!(
            row_text(&c, None, Mode::Developer).subtitle[0],
            "Your dotfiles set it up."
        );
    }

    #[test]
    fn plain_rows_use_plain_words() {
        let text = "some config files aren't linked";
        let mut c = check_with(
            Mark::Bad,
            text,
            "Some settings files aren't in place",
            false,
        );
        assert_eq!(
            row_text(&c, Some("Config links"), Mode::Plain),
            RowText {
                title: "Some settings files aren't in place".into(),
                subtitle: vec!["Your Settings Files · Why it matters.".into()],
                details: Some(text.into()),
            }
        );
        c.fix = Some("restart".into());
        c.plain_fix = Some("Restart the computer".into());
        let t = row_text(&c, Some("Config links"), Mode::Plain);
        assert_eq!(
            t.subtitle.last().map(String::as_str),
            Some("Restart the computer")
        );
        assert!(
            t.details
                .is_some_and(|d| d.contains(text) && d.contains("restart"))
        );
    }

    #[test]
    fn plain_hides_dev_problems_but_counts_them() {
        let mut events = found(
            Mark::Bad,
            "cargo-deb is missing",
            "Developer tools are missing",
            true,
        );
        events.push(check(Mark::Bad, "bat is missing"));
        let s = sections(&events);
        assert_eq!(hidden_problems(&s, Mode::Plain), 1);
        assert_eq!(hidden_problems(&s, Mode::Developer), 0);
        let bad: usize = s.iter().map(|s| s.count(Mark::Bad)).sum();
        assert_eq!(bad, 2, "the hidden row counts");
    }

    #[test]
    fn only_a_dev_problem() {
        let s = sections(&found(
            Mark::Bad,
            "cargo-deb is missing",
            "Developer tools are missing",
            true,
        ));
        assert_eq!(headline(0, 1), "0 of 1 Check Is Fine");
        assert_eq!(hidden_problems(&s, Mode::Plain), 1);
        // Plain shows no problem, so the This Computer card has none either.
        assert_eq!(tally(&s, Mode::Plain).problems, []);
        assert_eq!(tally(&s, Mode::Developer).problems.len(), 1);
    }

    #[test]
    fn quiet_titles() {
        assert_eq!(quiet_title(1), "1 developer item needs you");
        assert_eq!(quiet_title(2), "2 developer items need you");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn every_section_has_a_plain_name() {
        use crate::plain::is_plain;
        let source = include_str!("../ubuntu/check.rs");
        let mut n = 0;
        for part in source.split("f.section(\"").skip(1) {
            let title = part.split('"').next().unwrap_or_default();
            let plain = words::section_title(title, Mode::Plain);
            assert!(is_plain(&plain), "{title}: {plain}");
            assert_ne!(
                plain,
                words::section_title(title, Mode::Developer),
                "{title}"
            );
            n += 1;
        }
        assert_eq!(n, 8);
        assert_eq!(
            words::section_title("Config links", Mode::Plain),
            "Your Settings Files"
        );
    }

    #[test]
    fn the_words() {
        assert_eq!(status(0), "All fine");
        assert_eq!(status(1), "1 needs you");
        assert_eq!(status(3), "3 need you");
        assert_eq!(headline(27, 47), "27 of 47 Checks Are Fine");
        assert_eq!(headline(47, 47), "47 of 47 Checks Are Fine");
        assert_eq!(summary(0, 0), "Nothing needs you.");
        assert_eq!(summary(5, 15), "5 are important, 15 can wait.");
        assert_eq!(summary(1, 1), "1 is important, 1 can wait.");
        assert_eq!(summary(2, 0), "2 are important.");
        assert_eq!(summary(0, 3), "Nothing is urgent: 3 can wait.");
        assert_eq!(rank_tag(Rank::Important), ("Important", "error"));
        assert_eq!(rank_tag(Rank::CanWait).0, "Can wait");
        assert_eq!(rank_tag(Rank::Nice).0, "Nice to have");
    }

    /// The Overview's card counts what Health shows, and knows which of it its own big
    /// button already offers.
    #[test]
    fn the_tally_for_the_overview() {
        let ranked = |mark: Mark, fix: &str, rank: Rank| Event::Check {
            mark,
            text: "x".into(),
            why: None,
            plain_why: None,
            fix: Some(fix.into()),
            plain: "X".into(),
            plain_fix: None,
            dev: false,
            rank,
            step: None,
        };
        let events = vec![
            Event::Section("Saved settings".into()),
            ranked(Mark::Bad, "dot push", Rank::Important),
            ranked(Mark::Bad, "dot install", Rank::Nice),
            ranked(Mark::Ok, "", Rank::default()),
            ranked(Mark::Info, "dot ssh", Rank::default()),
        ];
        let t = tally(&sections(&events), Mode::Plain);
        assert_eq!(
            t,
            Tally {
                ok: 1,
                total: 3,
                problems: vec![(Rank::Important, true), (Rank::Nice, false)],
            }
        );
        assert!(github_step(Some("dot pull")));
        assert!(!github_step(Some("dot install")));
        assert!(!github_step(None));
    }

    #[test]
    fn the_fixes_with_buttons() {
        assert_eq!(fix_button("dot install"), Some(("Fix", "install")));
        assert_eq!(
            fix_button("dot upgrade --sources-only"),
            Some(("Switch On", "sources"))
        );
        assert_eq!(
            fix_button("bash ~/code/github/dotfiles/scripts/install-app.sh"),
            Some(("Update…", "app-update"))
        );
        assert_eq!(
            fix_button("open Backups: connect where to back up (Google Drive), then dot push"),
            Some(("Open Backups", "backups"))
        );
        assert_eq!(
            fix_button("restart, and with Secure Boot, enrol the key"),
            None
        );
    }
}
