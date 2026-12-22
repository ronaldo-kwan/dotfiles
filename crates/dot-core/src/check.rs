//! dot check: is this computer still set up the way ~/code/github/dotfiles describes? It
//! changes nothing unless you say yes to a fix, and never commits by itself.
//!
//! - [`Mode::Full`]: links, tools, apps, firewall, Flatpaks, extensions, typography, signing, backups,
//!   scheduled jobs, Obsidian, unsaved changes; if anything is wrong, asks whether to fix it,
//!   then offers each fix in order (asks before each; Enter = yes, except for saving to
//!   GitHub, the last one: Enter = no).
//! - [`Mode::Fix`]: the same, without the first question.
//! - [`Mode::Notify`]: only "anything to save? backups off or not running?", as a desktop
//!   notification (the weekly reminder, dotfiles-reminder.service).
//!
//! The exit code is 1 if anything needs attention. (bin/check.sh did this before the app;
//! the lines are worded the same, so what you knew from it still fits.)

use crate::applied;
use crate::apps::{self, Apps, Status};
use crate::brave;
use crate::choices::{Choices, list_of};
use crate::fonts;
use crate::fresh::TOOLS;
use crate::git;
use crate::install;
use crate::links;
use crate::paths::Paths;
use crate::pull;
use crate::push;
use crate::repo;
use crate::root::Root;
use crate::snapshot;
use crate::step::{Ctx, have, output, works};
use crate::style::Style;
use crate::typography::{self as ty, Off};
use crate::ui::{
    self, Answer, Event, FixStep, Fixing, Mark, Outcome, Question, Rank, StepName, Ui,
};
use dot_privileged::{AptAction, Op};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Full,
    Fix,
    Notify,
}

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub mode: Mode,
    /// Someone is there to ask whether to fix what's wrong (a terminal, not "yes to
    /// everything"): else a full check ends with how to fix it later.
    pub can_ask: bool,
}

/// The fixes, in the order they're offered: pull first, so everything after works on the
/// latest version; the dot app and the tools before what needs them; apps before dot
/// install (VS Code's extensions, Obsidian); saving to GitHub last, after anything that
/// changed files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fix {
    Pull,
    Tools,
    /// The apps' update sources, switched off by an Ubuntu upgrade.
    Sources,
    App,
    Apps,
    Install,
    Ssh,
    BraveExt,
    Backups,
    GhKeys,
    Restart,
    NvidiaKernel,
    Save,
    Push,
}

/// The GitHub CLI's scopes that can add SSH keys to your account: dot ssh needs them
/// briefly; left in place, a leaked gh token could add someone else's key.
pub const GH_KEY_SCOPES: &str = "admin:public_key,admin:ssh_signing_key";

/// Added by Ubuntu itself (language support adds dictionaries for your languages).
const UBUNTU_AUTO_PACKAGES: &[&str] = &[
    "language-pack-*",
    "hunspell-*",
    "hyphen-*",
    "mythes-*",
    "wbritish",
    "wamerican",
];

/// The weekly reminder mentions backups from this many on.
const BACKUPS_PILED_UP: usize = 5;

// --- What it looks at ------------------------------------------------------------------

/// The packages installed by hand in apt's history (not as a dependency, and not by
/// Ubuntu's installer or its automatic updates), sorted, once each.
pub fn installed_by_hand(history: &str) -> Vec<String> {
    let mut mine = false;
    let mut out = std::collections::BTreeSet::new();
    for line in history.lines() {
        if line.starts_with("Commandline:") {
            mine = ![
                "force-unsafe-io",
                "pkgDepCache::AutoInstall",
                "unattended-upgrade",
            ]
            .iter()
            .any(|m| line.contains(m));
        } else if let Some(list) = line.strip_prefix("Install: ")
            && mine
        {
            for part in list.split("), ") {
                if !part.contains("automatic") {
                    let name = part.split([':', ' ']).next().unwrap_or_default();
                    if !name.is_empty() {
                        out.insert(name.to_owned());
                    }
                }
            }
        }
    }
    out.into_iter().collect()
}

/// The Ubuntu packages you installed yourself (apt, App Center, a .deb) that are still
/// installed, other than the terminal tools, dot apps' own, the ones Ubuntu adds by itself
/// and the dev choice's: the apps setup/apt-packages.txt could hold, in `sort`'s order.
pub fn by_hand(paths: &Paths) -> Vec<String> {
    let mut known: Vec<String> = TOOLS
        .iter()
        .chain(apps::own_packages().iter())
        .chain(UBUNTU_AUTO_PACKAGES)
        .map(|s| (*s).to_owned())
        .collect();
    known.push("dotfiles".into()); // the dot app itself, which bootstrap.sh installs
    known.extend(apps::dev_packages(&paths.setup())); // the "dev" choice's tools
    let manual = output("apt-mark", &["showmanual"]).unwrap_or_default();
    let mut history = std::fs::read_to_string("/var/log/apt/history.log").unwrap_or_default();
    let mut old: Vec<PathBuf> = std::fs::read_dir("/var/log/apt")
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let n = p.file_name().unwrap_or_default().to_string_lossy();
            n.starts_with("history.log.") && n.ends_with(".gz")
        })
        .collect();
    old.sort();
    for f in old {
        if let Some(text) = output("zcat", &[&f.to_string_lossy()]) {
            history += &text;
        }
    }
    let unsaved: Vec<String> = installed_by_hand(&history)
        .into_iter()
        .filter(|p| manual.lines().any(|m| m == p)) // removed, or only a dependency
        .filter(|p| !known.iter().any(|k| apps::glob(k, p)))
        .collect();
    sorted_as_sort_does(unsaved)
}

/// In the order `sort` puts them (by this computer's language, not byte by byte: "rustc"
/// before "rust-clippy"), as the lists dot check shows always were.
fn sorted_as_sort_does(lines: Vec<String>) -> Vec<String> {
    if lines.len() < 2 {
        return lines;
    }
    let sorted = Command::new("sort")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .and_then(|mut c| {
            use std::io::Write;
            c.stdin
                .take()
                .expect("piped")
                .write_all((lines.join("\n") + "\n").as_bytes())?;
            c.wait_with_output()
        });
    match sorted {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout)
            .lines()
            .map(str::to_owned)
            .collect(),
        _ => lines,
    }
}

/// The sources apt labels as Ubuntu's own (o=Ubuntu, so any mirror), from `apt-cache
/// policy`: "<address> <suite/part>" each.
pub fn ubuntu_sources(policy: &str) -> Vec<String> {
    let addr = regex::Regex::new(r"^(https?|ftp|file|cdrom|mirror\+[a-z]+):").expect("a regex");
    let mut src = String::new();
    let mut out = Vec::new();
    for line in policy.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() >= 3 && addr.is_match(f[1]) {
            src = format!("{} {}", f[1], f[2]);
        } else if line.starts_with(' ')
            && line.trim_start().starts_with("release ")
            && line.contains("o=Ubuntu,")
        {
            out.push(src.clone());
        }
    }
    out
}

/// Can Ubuntu's own archive install it? Apps that only come from their maker's source, a
/// PPA or a downloaded .deb can't go in setup/apt-packages.txt: a new computer doesn't have
/// that source.
fn from_ubuntu(package: &str, ubuntu: &[String]) -> bool {
    output("apt-cache", &["madison", package])
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let place = l.split('|').nth(2)?;
            let mut w = place.split_whitespace();
            Some(format!("{} {}", w.next()?, w.next()?))
        })
        .any(|s| ubuntu.contains(&s))
}

/// Which of these packages Ubuntu's own archive has (the rest come only from a maker's
/// source, a PPA or a .deb).
pub fn ubuntus_own(packages: &[String]) -> std::collections::BTreeSet<String> {
    if packages.is_empty() {
        return Default::default();
    }
    let ubuntu = ubuntu_sources(&output("apt-cache", &["policy"]).unwrap_or_default());
    packages
        .iter()
        .filter(|p| from_ubuntu(p, &ubuntu))
        .cloned()
        .collect()
}

/// What differs between two folders, as names: "file", "folder/new (new)", "gone (gone)".
pub fn differences(a: &Path, b: &Path) -> Vec<String> {
    fn walk(a: &Path, b: &Path, rel: &Path, out: &mut Vec<String>) {
        let names = |d: &Path| -> std::collections::BTreeSet<std::ffi::OsString> {
            std::fs::read_dir(d)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.file_name())
                .collect()
        };
        let (na, nb) = (names(a), names(b));
        for n in na.union(&nb) {
            let (pa, pb, r) = (a.join(n), b.join(n), rel.join(n));
            let shown = r.to_string_lossy().into_owned();
            match (na.contains(n), nb.contains(n)) {
                (true, false) => out.push(format!("{shown} (gone)")),
                (false, true) => out.push(format!("{shown} (new)")),
                _ => {
                    if pa.is_dir() && pb.is_dir() {
                        walk(&pa, &pb, &r, out);
                    } else if std::fs::read(&pa).ok() != std::fs::read(&pb).ok() {
                        out.push(shown);
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(a, b, Path::new(""), &mut out);
    out
}

/// Fresh snapshots, written into a copy of setup/ (so looking doesn't change it): the copy
/// (kept while the TempDir lives), and the ones a save leaves out ([`snapshot::Written`]).
fn fresh_snapshots(paths: &Paths) -> Option<(tempfile::TempDir, Vec<&'static str>)> {
    let tmp = tempfile::tempdir().ok()?;
    let ok = Command::new("cp")
        .arg("-r")
        .arg(paths.setup())
        .arg(tmp.path().join("setup"))
        .status()
        .is_ok_and(|s| s.success());
    if !ok {
        return None;
    }
    let written = snapshot::write(paths, &tmp.path().join("setup"));
    Some((tmp, written.waiting))
}

/// How the snapshots compare with this computer.
#[derive(Default)]
struct Snapshots {
    /// Changed here since they were saved.
    stale: Vec<String>,
    /// Changed by another computer, and not applied here yet: a save leaves them out.
    waiting: Vec<&'static str>,
}

fn compare_snapshots(paths: &Paths) -> Snapshots {
    fresh_snapshots(paths)
        .map(|(tmp, waiting)| Snapshots {
            stale: differences(&paths.setup(), &tmp.path().join("setup")),
            waiting,
        })
        .unwrap_or_default()
}

/// Backups dot install made when it replaced a file: <name>.orig (yours from before the
/// dotfiles), <name>.orig.<date> and <name>.prev (replaced later). Not a problem, just
/// listed so they don't pile up unseen.
pub fn dotfiles_backups(paths: &Paths) -> Vec<PathBuf> {
    let home = &paths.home;
    let mut out = Vec::new();
    let all = Choices::from("", "", None).packages();
    for f in links::config_files(&paths.config_dir(), &all) {
        let at = home.join(&f.rel);
        let orig = PathBuf::from(format!("{}.orig", at.display()));
        if std::fs::symlink_metadata(&orig).is_ok() {
            out.push(orig);
        }
        let dir = at.parent().expect("in the home folder");
        let prefix = format!(
            "{}.orig.",
            at.file_name().unwrap_or_default().to_string_lossy()
        );
        let mut dated: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(&prefix))
            .map(|e| e.path())
            .collect();
        dated.sort();
        out.extend(dated);
    }
    let cfg = home.join(".config");
    let ends = |dir: &Path, end: &str| -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.to_string_lossy().ends_with(end))
            .collect();
        v.sort();
        v
    };
    for name in ["mimeapps.list", "monitors.xml"] {
        for ext in ["orig", "prev"] {
            out.push(cfg.join(format!("{name}.{ext}")));
        }
    }
    for ext in ["orig", "prev"] {
        out.push(cfg.join(format!("qBittorrent/qBittorrent.conf.{ext}")));
    }
    for ext in [".orig", ".prev"] {
        out.extend(ends(&cfg.join("qBittorrent/themes"), ext));
    }
    for ext in [".desktop.orig", ".desktop.prev"] {
        out.extend(ends(&cfg.join("autostart"), ext));
    }
    let mut flatpak_apps: Vec<PathBuf> = std::fs::read_dir(home.join(".var/app"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    flatpak_apps.sort();
    for ext in ["orig", "prev"] {
        for app in &flatpak_apps {
            out.push(app.join(format!("config/fontconfig/fonts.conf.{ext}")));
        }
    }
    out.retain(|p| std::fs::symlink_metadata(p).is_ok());
    out
}

/// Backups (Déjà Dup): is "Back Up Automatically" on, and does it back up?
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Backups {
    /// On, and the last backup was this many days ago.
    On(i64),
    /// On, but the last backup was more than twice its interval ago.
    Late(i64),
    /// On, but no backup has finished yet: nowhere to back up to (a new computer is like
    /// this until you connect Google Drive; setup/ doesn't save when this computer last
    /// backed up).
    Never,
    Off,
}

/// How backups stand, from what Backups' settings say (None: it isn't installed).
pub fn backups_state() -> Option<Backups> {
    output("gsettings", &["list-keys", "org.gnome.DejaDup"])?;
    backups_from(|k| {
        output("gsettings", &["get", "org.gnome.DejaDup", k])
            .unwrap_or_default()
            .trim()
            .to_owned()
    })
}

/// How backups stand, from Backups' settings as `get` gives them (as gsettings shows them).
pub fn backups_from(get: impl Fn(&str) -> String) -> Option<Backups> {
    if get("periodic") != "true" {
        return Some(Backups::Off);
    }
    let last = get("last-backup").replace('\'', "");
    // (Not date -d on an empty value: that's midnight today.)
    let when = (!last.is_empty())
        .then(|| output("date", &["-d", &last, "+%s"]))
        .flatten()
        .and_then(|s| s.trim().parse::<i64>().ok());
    let Some(when) = when else {
        return Some(Backups::Never);
    };
    let period: i64 = get("periodic-period")
        .split_whitespace()
        .last()
        .and_then(|p| p.parse().ok())
        .unwrap_or(7);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let days = (now - when) / 86400;
    Some(if days > 2 * period {
        Backups::Late(days)
    } else {
        Backups::On(days)
    })
}

fn ago(days: i64) -> String {
    match days {
        0 => "today".into(),
        1 => "yesterday".into(),
        n => format!("{n} days ago"),
    }
}

/// "uncommitted", "unpushed", "uncommitted and unpushed", or "" when it's all on GitHub.
pub fn repo_state(dir: &Path) -> String {
    let mut s = Vec::new();
    if git::output(dir, &["status", "--porcelain"]).is_some_and(|o| !o.trim().is_empty()) {
        s.push("uncommitted");
    }
    if git::output(dir, &["log", "--oneline", "@{u}.."]).is_some_and(|o| !o.trim().is_empty()) {
        s.push("unpushed");
    }
    s.join(" and ")
}

/// The GitHub CLI's sign-in: Some(true) if it can add SSH keys, Some(false) if not, None if
/// gh isn't signed in.
pub fn gh_can_add_keys() -> Option<bool> {
    if !have("gh") || !works("gh", &["auth", "status"]) {
        return None;
    }
    let headers = output("gh", &["api", "-i", "user"]).unwrap_or_default();
    let scopes = headers
        .lines()
        .find(|l| l.to_ascii_lowercase().starts_with("x-oauth-scopes:"))
        .unwrap_or_default()
        .to_owned();
    Some(scopes.contains("admin:public_key") || scopes.contains("admin:ssh_signing_key"))
}

// --- The check ---------------------------------------------------------------------------

/// Why a problem matters: the sentence the terminal prints, and, when that one has
/// developer's words in it, the plain sentence the window's Plain mode shows instead.
/// It also says how much the problem matters: most can wait.
#[derive(Clone, Copy)]
struct Why<'a> {
    text: &'a str,
    plain: Option<&'a str>,
    rank: Rank,
}

impl<'a> Why<'a> {
    /// A sentence for the terminal, and its plain twin for Plain mode.
    const fn both(text: &'a str, plain: &'a str) -> Why<'a> {
        Why {
            text,
            plain: Some(plain),
            rank: Rank::CanWait,
        }
    }

    /// One sentence for both.
    const fn one(text: &'a str) -> Why<'a> {
        Why {
            text,
            plain: None,
            rank: Rank::CanWait,
        }
    }

    /// You could lose work, or can't save, until it's fixed.
    const fn important(self) -> Why<'a> {
        Why {
            rank: Rank::Important,
            ..self
        }
    }

    /// An extra: fine to leave.
    const fn nice(self) -> Why<'a> {
        Why {
            rank: Rank::Nice,
            ..self
        }
    }
}

impl<'a> From<&'a str> for Why<'a> {
    fn from(text: &'a str) -> Why<'a> {
        Why::one(text)
    }
}

/// What a full check found, for the fixes after it.
struct Found<'a> {
    paths: &'a Paths,
    ui: &'a dyn Ui,
    problems: usize,
    /// Each fix's ✘ lines (text, plain title, whether a developer's), shown before it's
    /// offered.
    why: BTreeMap<Fix, Vec<(String, String, bool)>>,
    missing_tools: Vec<String>,
    brave_missing: Vec<(String, String)>,
    app_tag: String,
    /// For a kernel without the NVIDIA module: the newest other kernel with one, and
    /// whether Ubuntu has published this one's.
    nvidia: (String, bool),
    /// True while the rows are a developer's only (the "dev" choice's).
    dev: bool,
}

/// What to do for a fix that has no button, in plain words: None for a fix with one.
/// `nvidia_ready`: whether Ubuntu has published the NVIDIA module for this kernel.
pub fn plain_hint(fix: Fix, nvidia_ready: bool) -> Option<&'static str> {
    match fix {
        Fix::Tools | Fix::GhKeys => Some("Open a terminal and type the command under Details"),
        Fix::Restart => {
            Some("Restart the computer; with Secure Boot, follow the blue screen that appears")
        }
        Fix::NvidiaKernel if nvidia_ready => Some("Install Ubuntu's updates, then restart"),
        Fix::NvidiaKernel => {
            Some("Until Ubuntu publishes it, start the older version from the boot menu")
        }
        Fix::BraveExt => Some("Fix opens their pages in Brave, for you to add them"),
        _ => None,
    }
}

/// An app's name for the plain wording: without its brackets and what follows a colon or
/// comma, with a capital: "Docker on the NVIDIA card".
fn plain_app(e: &apps::Entry) -> String {
    let short = apps::short(e.name);
    let short = short.split([':', ',']).next().unwrap_or(short).trim();
    let name = match e.choice {
        "dev" => "Tools for building this app",
        "pkg:docker.io" => "Docker for your account",
        _ => short,
    };
    let mut chars = name.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

impl Found<'_> {
    fn section(&self, title: &str) {
        self.ui.event(Event::Section(title.into()));
    }

    fn ok(&self, text: impl Into<String>, plain: &str) {
        self.ui.event(Event::Check {
            mark: Mark::Ok,
            text: text.into(),
            why: None,
            plain_why: None,
            fix: None,
            plain: plain.into(),
            plain_fix: None,
            dev: self.dev,
            rank: Rank::default(),
            step: None,
        });
    }

    fn info(&self, text: impl Into<String>, plain: &str) {
        self.ui.event(Event::Check {
            mark: Mark::Info,
            text: text.into(),
            why: None,
            plain_why: None,
            fix: None,
            plain: plain.into(),
            plain_fix: None,
            dev: self.dev,
            rank: Rank::default(),
            step: None,
        });
    }

    /// A ✘ line, with why it matters in a plain sentence; the fix is shown and collected
    /// for the fixes.
    fn bad<'w>(
        &mut self,
        text: impl Into<String>,
        plain: impl Into<String>,
        why: impl Into<Why<'w>>,
        fix: Option<Fix>,
    ) {
        let why = why.into();
        let text = text.into();
        let plain = plain.into();
        let hint = fix.map(|f| self.hint(f));
        let plain_fix = fix
            .and_then(|f| plain_hint(f, self.nvidia.1))
            .map(str::to_owned);
        if let Some(f) = fix {
            self.why
                .entry(f)
                .or_default()
                .push((text.clone(), plain.clone(), self.dev));
        }
        self.problems += 1;
        let step = fix.and_then(fix_step);
        self.ui.event(Event::Check {
            mark: Mark::Bad,
            text,
            why: Some(why.text.into()),
            plain_why: why.plain.map(str::to_owned),
            fix: hint,
            plain,
            plain_fix,
            dev: self.dev,
            rank: why.rank,
            step,
        });
    }

    /// Something you may set up or not: not a problem, and not fixed by the fixes, but it
    /// says what sets it up (the window shows that as a button).
    fn optional<'w>(
        &self,
        text: impl Into<String>,
        plain: &str,
        why: impl Into<Why<'w>>,
        fix: Fix,
    ) {
        let why = why.into();
        self.ui.event(Event::Check {
            mark: Mark::Info,
            text: text.into(),
            why: Some(why.text.into()),
            plain_why: why.plain.map(str::to_owned),
            fix: Some(self.hint(fix)),
            plain: plain.into(),
            plain_fix: plain_hint(fix, self.nvidia.1).map(str::to_owned),
            dev: self.dev,
            rank: Rank::default(),
            step: None,
        });
    }

    /// ok if nothing's missing, else one ✘ line, with why it matters.
    fn missing<'w>(
        &mut self,
        what: &str,
        plain_ok: &str,
        plain_bad: &str,
        why: impl Into<Why<'w>>,
        fix: Fix,
        items: &[String],
    ) {
        if items.is_empty() {
            self.ok(what, plain_ok);
        } else {
            self.bad(
                format!("{what}: missing {}", items.join(" ")),
                plain_bad,
                why,
                Some(fix),
            );
        }
    }

    /// What fixes it, as the ✘ line shows it.
    fn hint(&self, fix: Fix) -> String {
        match fix {
            Fix::Tools => format!("sudo apt install {}", self.missing_tools.join(" ")),
            Fix::Apps => "dot apps".into(),
            Fix::Install => "dot install".into(),
            Fix::Ssh => "dot ssh".into(),
            Fix::Sources => "dot upgrade --sources-only".into(),
            Fix::App => format!("bash {}/scripts/install-app.sh", self.paths.tilde(&self.paths.dotfiles)),
            Fix::Backups => "open Backups: connect where to back up (Google Drive), turn on Back Up Automatically, then dot push".into(),
            Fix::Save | Fix::Push => "dot push".into(),
            Fix::Pull => "dot pull".into(),
            Fix::Restart => "restart; with Secure Boot, enrol the key on the blue MOK screen".into(),
            Fix::NvidiaKernel => {
                let (old, ready) = &self.nvidia;
                if *ready {
                    "Ubuntu has it now: sudo apt update && sudo apt full-upgrade, then restart".into()
                } else {
                    let old = if old.is_empty() { "the previous kernel" } else { old };
                    format!("Ubuntu hasn't published it yet; meanwhile start {old} (boot menu: Advanced options for Ubuntu), later run sudo apt update && sudo apt full-upgrade")
                }
            }
            Fix::GhKeys => format!("gh auth refresh -h github.com --remove-scopes {GH_KEY_SCOPES}"),
            Fix::BraveExt => "the fixes open their Chrome Web Store pages in Brave, to add them".into(),
        }
    }

    fn has(&self, fix: Fix) -> bool {
        self.why.contains_key(&fix)
    }
}

fn chosen_entry(choices: &Choices, choice: &str) -> bool {
    match choice.strip_suffix('*') {
        Some(prefix) => choices.chosen_any(prefix),
        None => choices.chosen(choice),
    }
}

/// The dot app release pinned in dist/app.pin: its tag ("v3.6.1"), or "" when none is.
pub fn pinned_app(paths: &Paths) -> String {
    let pin = std::fs::read_to_string(paths.dotfiles.join("dist/app.pin")).unwrap_or_default();
    pin.lines()
        .find_map(|l| l.strip_prefix("tag="))
        .unwrap_or_default()
        .trim()
        .to_owned()
}

/// The dot app installed from its .deb: its version without the Debian revision ("3.6.0").
/// None when it isn't installed from its .deb (a build of your own).
fn installed_app() -> Option<(String, String)> {
    if !apps::installed("dotfiles") {
        return None;
    }
    let version = output("dpkg-query", &["-W", "-f=${Version}", "dotfiles"]).unwrap_or_default();
    let short = version
        .rsplit_once('-')
        .map_or(version.as_str(), |(v, _)| v)
        .to_owned();
    Some((version, short))
}

/// A newer dot app pinned than the one installed: (installed, pinned), as ("3.6.0",
/// "3.6.1"). None when it's the pinned one or newer, not installed from its .deb, or
/// nothing is pinned. The window offers to update when there is.
pub fn app_update(paths: &Paths) -> Option<(String, String)> {
    let (version, short) = installed_app()?;
    let pinned = pinned_app(paths).trim_start_matches('v').to_owned();
    (!pinned.is_empty() && works("dpkg", &["--compare-versions", &version, "lt", &pinned]))
        .then_some((short, pinned))
}

/// The dot app: installed (from its .deb: dot install, dot apps and the window are in it),
/// and not older than the release pinned in dist/app.pin (dot pull can bring a newer pin)?
fn check_app(f: &mut Found) {
    f.section("The dot app");
    f.app_tag = pinned_app(f.paths);
    if let Some((_, short)) = installed_app() {
        match app_update(f.paths) {
            Some((short, pinned)) => f.bad(
                format!("the dot app is {short}, older than the pinned one ({pinned})"),
                "A newer version of this app is ready to install",
                Why::both(
                    "This window and the dot commands miss what the newer release fixed or added.",
                    "This window misses what the newer release fixed or added.",
                ),
                Some(Fix::App),
            ),
            None => f.ok(format!("the dot app {short}"), "This app is up to date"),
        }
    } else if let Ok(exe) = std::env::current_exe() {
        f.info(
            format!(
                "the dot app: {}, not from its .deb (a build of your own?)",
                exe.display()
            ),
            "This app was built on this computer",
        );
    }
}

fn check_links(f: &mut Found, choices: &Choices) {
    f.section("Config links");
    let packages = choices.packages();
    let home = &f.paths.home;
    let broken: Vec<String> = links::config_files(&f.paths.config_dir(), &packages)
        .into_iter()
        .filter(|c| {
            let here = std::fs::canonicalize(home.join(&c.rel)).ok();
            here.is_none() || here != std::fs::canonicalize(&c.source).ok()
        })
        .map(|c| format!("~/{}", c.rel.display()))
        .collect();
    f.missing(
        &format!("all config files linked ({})", packages.join(" ")),
        "Your settings files are in place",
        "Some settings files aren't in place",
        Why::both(
            "These programs use this computer's own settings instead of the ones in your dotfiles.",
            "These programs use this computer's own settings instead of the ones you saved.",
        ),
        Fix::Install,
        &broken,
    );
    if choices.chosen("claude-md") {
        let file = crate::claude::settings_file(home);
        if crate::claude::credit_off(&file) {
            f.ok(
                "Claude Code: no AI credit in commits",
                "Claude doesn't add its name to your work",
            );
        } else {
            f.bad(
                format!(
                    "Claude Code credits itself in commits ({})",
                    f.paths.tilde(&file)
                ),
                "Claude adds its name to your work",
                Why::both(
                    "It adds a Co-Authored-By line to every commit you make with it.",
                    "It adds a line naming Claude to everything you save with it.",
                )
                .nice(),
                Some(Fix::Install),
            );
        }
    }
    let backups = dotfiles_backups(f.paths);
    if !backups.is_empty() {
        f.info(
            format!(
                "{} backup(s) of files the dotfiles replaced; look through them and delete what you don't need:",
                backups.len()
            ),
            "Old copies of replaced files are still on this computer",
        );
        let mut lines: Vec<String> = backups
            .iter()
            .take(10)
            .map(|b| format!("      {}", f.paths.tilde(b)))
            .collect();
        if backups.len() > 10 {
            lines.push(format!("      … and {} more", backups.len() - 10));
        }
        f.ui.event(Event::Text(lines.join("\n")));
    }
}

fn check_tools(f: &mut Found, choices: &Choices) {
    f.section("Terminal tools");
    f.missing_tools = TOOLS
        .iter()
        .filter(|t| !apps::installed(t))
        .map(|t| (*t).to_owned())
        .collect();
    let missing = f.missing_tools.clone();
    f.missing(
        &format!("{} tools installed", TOOLS.len()),
        "The terminal tools are installed",
        "Some terminal tools are missing",
        "Your terminal's prompt, aliases and shortcuts use them.",
        Fix::Tools,
        &missing,
    );
    // The fonts dot install downloads: installed, and the pinned version?
    let home = f.paths.home.clone();
    if !choices.chosen("terminal") {
        f.info(
            "RobotoMono Nerd Font: not chosen",
            "The terminal's icon font isn't chosen",
        );
    } else if fonts::nerd_font_current(&home) {
        f.ok(
            format!("RobotoMono Nerd Font {}", fonts::NERD_FONT_VERSION),
            "The terminal's icon font is installed",
        );
    } else if fonts::has_font("RobotoMono Nerd Font") {
        f.bad(
            format!(
                "RobotoMono Nerd Font: not the pinned version ({})",
                fonts::NERD_FONT_VERSION
            ),
            "The terminal's icon font is out of date",
            "An older version: some icons in the terminal may look wrong.",
            Some(Fix::Install),
        );
    } else {
        f.bad(
            "RobotoMono Nerd Font not installed",
            "The terminal's icon font isn't installed",
            "Without it, the icons in the terminal show as empty boxes.",
            Some(Fix::Install),
        );
    }
    if !choices.chosen("desktop") {
        f.info(
            "Roboto Mono: not chosen",
            "The Roboto Mono font isn't chosen",
        );
    } else if fonts::roboto_mono_current(&home) {
        f.ok("Roboto Mono", "The Roboto Mono font is installed");
    } else if fonts::has_font("Roboto Mono") {
        f.bad(
            "Roboto Mono: not the pinned version",
            "The Roboto Mono font is out of date",
            Why::both(
                "An older version than the one your dotfiles use.",
                "An older version than the one your settings use.",
            ),
            Some(Fix::Install),
        );
    } else {
        f.bad(
            "Roboto Mono not installed",
            "The Roboto Mono font isn't installed",
            "The terminal and VS Code use it for their text.",
            Some(Fix::Install),
        );
    }
    if choices.chosen("terminal") && have("batcat") {
        if links::bat_theme_ok() {
            f.ok(
                "bat: Catppuccin Mocha theme",
                "Files shown in the terminal use your colours",
            );
        } else {
            f.bad(
                "bat doesn't know its Catppuccin theme yet",
                "Files shown in the terminal miss your colours",
                Why::one(
                    "Files shown with bat miss your Catppuccin colours until it learns the theme.",
                )
                .nice(),
                Some(Fix::Install),
            );
        }
    }
}

/// The saved GNOME extensions (setup/gnome-extensions.txt) that aren't as saved here, from
/// `gnome-extensions list --enabled`: the ones that should be on and aren't, and the ones
/// switched off for every computer (a "-uuid" line) that are on.
pub(crate) fn extensions_out_of_step(list: &str, enabled: &str) -> (Vec<String>, Vec<String>) {
    let on = |uuid: &str| enabled.lines().any(|l| l.trim() == uuid);
    let (mut should_be_on, mut should_be_off) = (Vec::new(), Vec::new());
    for l in crate::applist::lines(list) {
        if l.off && on(l.id) {
            should_be_off.push(l.id.to_owned());
        } else if !l.off && !on(l.id) {
            should_be_on.push(l.id.to_owned());
        }
    }
    (should_be_on, should_be_off)
}

/// Why an app or system job that isn't set up matters.
const APP_WHY: Why<'static> = Why::both(
    "Your dotfiles set it up, but it isn't on this computer yet.",
    "Your saved list includes it, but it isn't on this computer yet.",
);

fn check_apps(f: &mut Found, choices: &Choices) {
    f.section("Apps and system jobs (dot apps)");
    // An Ubuntu release upgrade switches off every app's own update source: they'd quietly
    // stop updating.
    let sources = Path::new(crate::upgrade::SOURCES_DIR);
    if sources.is_dir() {
        let off = crate::upgrade::switched_off(sources);
        if off.is_empty() {
            f.ok(
                "app update sources on",
                "Your apps will keep getting updates",
            );
        } else {
            f.bad(
                format!(
                    "app update sources switched off (an Ubuntu upgrade does this): {}",
                    off.join(", ")
                ),
                "Some apps have stopped getting updates",
                "Those apps stop getting updates, security fixes included.",
                Some(Fix::Sources),
            );
        }
    }
    let ui = ui::Recorder::default();
    let ctx = Ctx {
        paths: f.paths,
        choices,
        ui: &ui,
        dry_run: true,
    };
    let root = Root::new(true);
    let Ok(tmp) = tempfile::tempdir() else {
        return;
    };
    let a = Apps::new(&ctx, &root, tmp.path().into());
    for e in apps::entries() {
        f.dev = e.choice == "dev";
        if !chosen_entry(choices, e.choice) {
            f.info(
                format!("{}: not chosen", e.name),
                &format!("{}: not chosen", plain_app(&e)),
            );
            continue;
        }
        let name = plain_app(&e);
        let (status, lines) = a.check(&e);
        // Each note on its own, its spaces tidied: "a; b".
        let said = lines
            .iter()
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join("; ");
        // Steam on the NVIDIA card is an extra: games run without it, on the built-in one.
        let app_why = if e.name.starts_with("Steam on the NVIDIA card") {
            APP_WHY.nice()
        } else {
            APP_WHY
        };
        match status {
            Status::Todo if said.is_empty() => f.bad(
                e.name,
                format!("{name}: not set up"),
                app_why,
                Some(Fix::Apps),
            ),
            Status::Todo if e.choice == "dev" => f.bad(
                format!("{}: {said}", e.name),
                format!("{name}: not set up"),
                Why::both(
                    "Building the dot app here may fail, or make a .deb unlike the released one.",
                    "Building this app here may fail, or make a copy unlike the released one.",
                )
                .nice(),
                Some(Fix::Apps),
            ),
            Status::Todo => f.bad(
                format!("{}: {said}", e.name),
                format!("{name}: not set up"),
                app_why,
                Some(Fix::Apps),
            ),
            // "not needed", or a hint
            _ if !said.is_empty() => f.info(
                format!("{}: {said}", e.name),
                &format!("{name}: nothing to do"),
            ),
            _ => f.ok(e.name, &format!("{name}: set up")),
        }
    }
    f.dev = false;
    // The NVIDIA driver: running? If not, is it because this kernel has no NVIDIA module?
    // (Ubuntu sometimes installs a new kernel days before the NVIDIA module for it.)
    if apps::has_nvidia() && have("nvidia-smi") {
        let module_for = |k: &str| works("modinfo", &["-k", k, "nvidia"]);
        if works("nvidia-smi", &[]) {
            f.ok(
                "NVIDIA driver running (nvidia-smi)",
                "The NVIDIA graphics card is working",
            );
            return;
        }
        let kernel = output("uname", &["-r"])
            .unwrap_or_default()
            .trim()
            .to_owned();
        if module_for(&kernel) {
            f.bad(
                "NVIDIA driver installed but not running",
                "The NVIDIA graphics card isn't working yet",
                "The computer uses basic graphics instead of the NVIDIA card. Restarting usually starts it.",
                Some(Fix::Restart),
            );
            return;
        }
        // The newest other installed kernel that has a module: start that one meanwhile.
        let mut kernels: Vec<String> = std::fs::read_dir("/boot")
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                e.file_name()
                    .to_string_lossy()
                    .strip_prefix("vmlinuz-")
                    .map(str::to_owned)
            })
            .collect();
        kernels.sort_by(|a, b| version_cmp(b, a));
        let old = kernels
            .into_iter()
            .find(|k| *k != kernel && module_for(k))
            .unwrap_or_default();
        // Has Ubuntu published the module for this kernel yet? (the installed driver series,
        // linux-modules-nvidia-595-open-, say, with this kernel's version)
        let suffix = format!("-{}", if old.is_empty() { "none" } else { &old });
        let series = output(
            "dpkg-query",
            &["-W", "-f=${Package}\n", "linux-modules-nvidia-*"],
        )
        .unwrap_or_default()
        .lines()
        .find_map(|p| p.strip_suffix(&suffix).map(str::to_owned));
        let ready = series.is_some_and(|s| {
            output("apt-cache", &["policy", &format!("{s}-{kernel}")])
                .unwrap_or_default()
                .lines()
                .any(|l| {
                    l.trim_start()
                        .strip_prefix("Candidate: ")
                        .is_some_and(|c| c.starts_with(|ch: char| ch.is_ascii_digit()))
                })
        });
        f.nvidia = (old, ready);
        f.bad(
            format!("no NVIDIA driver module for this kernel ({kernel}) yet, so the NVIDIA card isn't used"),
            "The NVIDIA graphics card isn't used yet",
            "Games and apps that need the NVIDIA card run slowly or not at all until Ubuntu publishes it.",
            Some(Fix::NvidiaKernel),
        );
    }
}

/// Compares two version strings as `sort -V` does, near enough for kernel versions:
/// numbers as numbers, the rest as text.
fn version_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let parts = |s: &str| -> Vec<(u64, String)> {
        let re = regex::Regex::new(r"(\d+)|(\D+)").expect("a regex");
        re.captures_iter(s)
            .map(|c| match c.get(1) {
                Some(n) => (n.as_str().parse().unwrap_or(0), String::new()),
                None => (0, c[2].to_owned()),
            })
            .collect()
    };
    parts(a).cmp(&parts(b))
}

/// `enabled`: `gnome-extensions list --enabled`, when the desktop is chosen and there's
/// gnome-extensions to ask.
fn check_flatpaks(f: &mut Found, choices: &Choices, enabled: Option<String>) {
    f.section("Flatpaks and extensions");
    let list = |name: &str| {
        list_of(&std::fs::read_to_string(f.paths.setup().join(name)).unwrap_or_default())
    };
    if have("flatpak") {
        let apps = choices.chosen_from(&list("flatpaks.txt"), "flatpak:");
        let there = crate::step::flatpak_apps();
        let missing: Vec<String> = apps
            .iter()
            .filter(|a| !there.contains(a))
            .cloned()
            .collect();
        if !apps.is_empty() {
            f.missing(
                &format!("{} Flatpak apps", apps.len()),
                "Your saved apps are installed",
                "Some of your saved apps are missing",
                "Apps you saved from Flathub that this computer doesn't have yet.",
                Fix::Install,
                &missing,
            );
        }
    } else if choices.chosen_any("flatpak:") {
        // (It's one of the terminal tools too, so it's usually there already.)
        if !f.missing_tools.iter().any(|t| t == "flatpak") {
            f.missing_tools.push("flatpak".into());
        }
        f.bad(
            "flatpak isn't installed",
            "Your saved apps can't be installed yet",
            "Without it, the apps you saved from Flathub can't be installed.",
            Some(Fix::Tools),
        );
    } else {
        f.info(
            "Flatpak apps: not chosen",
            "Saved apps from Flathub aren't chosen",
        );
    }
    if let Some(enabled) = enabled {
        let saved = std::fs::read_to_string(f.paths.setup().join("gnome-extensions.txt"))
            .unwrap_or_default();
        let (should_be_on, should_be_off) = extensions_out_of_step(&saved, &enabled);
        f.missing(
            "GNOME extensions enabled",
            "Your desktop add-ons are switched on",
            "Some desktop add-ons are switched off",
            "Your desktop is missing what they add, like the clipboard history.",
            Fix::Install,
            &should_be_on,
        );
        // Switched off on the Add-ons page for every computer, but on here (switched off on
        // another computer, say): dot install switches them off.
        if !should_be_off.is_empty() {
            f.bad(
                format!(
                    "GNOME extensions saved as off, but on: {}",
                    should_be_off.join(" ")
                ),
                "Some desktop add-ons should be switched off",
                "You switched them off on the Add-ons page for every computer.",
                Some(Fix::Install),
            );
        }
    }
    if have("code") && choices.chosen("app:code") {
        let installed = crate::step::vscode_extensions().unwrap_or_default();
        let missing: Vec<String> = list("vscode-extensions.txt")
            .into_iter()
            .filter(|e| !installed.lines().any(|l| l.eq_ignore_ascii_case(e)))
            .collect();
        f.missing(
            "VS Code extensions",
            "Your VS Code extensions are installed",
            "Some VS Code extensions are missing",
            "VS Code is missing extensions you saved, like its theme.",
            Fix::Install,
            &missing,
        );
    }
}

/// Typography: every app uses the fonts the dotfiles set for it (Roboto for text, Roboto
/// Mono for monospace, RobotoMono Nerd Font in the terminals and the code editor), each
/// compared with the dotfiles' own file for it, so the check follows a font you change.
fn check_typography(f: &mut Found, choices: &Choices) {
    f.section("Typography");
    let paths = f.paths;
    let read = |p: &Path| std::fs::read_to_string(p).ok();
    let setup = paths.setup();
    let home_files = paths.config_dir();
    // An app's row: ✔ with its fonts, or ✘ with what's off and why it matters.
    let row = |f: &mut Found,
               app: &str,
               settings: &[(&str, Option<String>, Option<String>)],
               (plain_ok, plain_bad): (&str, &str),
               why: &str,
               fix: Option<Fix>| {
        let offs: Vec<Off> = ty::compare(settings);
        if offs.is_empty() {
            let wants: Vec<Option<String>> = settings.iter().map(|s| s.2.clone()).collect();
            f.ok(ty::fine(app, &wants), plain_ok);
        } else {
            f.bad(ty::describe(app, &offs), plain_bad, why, fix);
        }
    };

    // The desktop: GNOME's fonts, which GNOME's own apps (and many others) follow.
    if choices.chosen("desktop") && have("gsettings") {
        let dconf = read(&setup.join("gnome-desktop.dconf")).unwrap_or_default();
        let want = |section: &str, key: &str| ty::dconf_value(&dconf, section, key);
        let get = |schema: &str, key: &str| {
            output("gsettings", &["get", schema, key]).map(|v| ty::unquote(&v))
        };
        let (i, w) = (
            "org.gnome.desktop.interface",
            "org.gnome.desktop.wm.preferences",
        );
        row(
            f,
            "GNOME",
            &[
                (
                    "text",
                    get(i, "font-name"),
                    want("desktop/interface", "font-name"),
                ),
                (
                    "documents",
                    get(i, "document-font-name"),
                    want("desktop/interface", "document-font-name"),
                ),
                (
                    "monospace",
                    get(i, "monospace-font-name"),
                    want("desktop/interface", "monospace-font-name"),
                ),
                (
                    "title bars",
                    get(w, "titlebar-font"),
                    want("desktop/wm/preferences", "titlebar-font"),
                ),
            ],
            (
                "The desktop uses your fonts",
                "The desktop uses other fonts than yours",
            ),
            "Apps that follow the desktop's fonts show different text from the rest.",
            Some(Fix::Install),
        );
    }

    // What fontconfig gives an app or a website that asks for "sans-serif" or "monospace".
    let fonts_conf = read(&home_files.join("fontconfig/.config/fontconfig/fonts.conf"));
    if choices.chosen("desktop")
        && have("fc-match")
        && let Some(conf) = &fonts_conf
    {
        let prefers = ty::fontconfig_prefers(conf);
        let settings: Vec<(&str, Option<String>, Option<String>)> = prefers
            .iter()
            .map(|(generic, want)| {
                let has =
                    output("fc-match", &[generic.as_str(), "family"]).map(|v| v.trim().to_owned());
                (generic.as_str(), has, Some(want.clone()))
            })
            .collect();
        row(
            f,
            "apps that don't name a font",
            &settings,
            (
                "Apps without a font of their own use yours",
                "Apps without a font of their own use another",
            ),
            "Apps and websites that don't name a font get a different one from the rest.",
            Some(Fix::Install),
        );
    }

    // Flatpak apps read fontconfig from their own folder: each has a copy of fonts.conf.
    if choices.chosen("desktop")
        && have("flatpak")
        && let Some(conf) = &fonts_conf
    {
        let apps = crate::step::flatpak_apps();
        let off: Vec<String> = apps
            .iter()
            .filter(|a| {
                read(
                    &paths
                        .home
                        .join(format!(".var/app/{a}/config/fontconfig/fonts.conf")),
                )
                .as_ref()
                    != Some(conf)
            })
            .cloned()
            .collect();
        if !apps.is_empty() {
            if off.is_empty() {
                f.ok(
                    format!("{} Flatpak apps use the same fonts", apps.len()),
                    "Your saved apps use your fonts",
                );
            } else {
                f.bad(
                    format!("Flatpak apps with other fonts: {}", off.join(", ")),
                    "Some saved apps use other fonts than yours",
                    "These Flatpak apps show their text in a different font from the rest.",
                    Some(Fix::Install),
                );
            }
        }
    }

    // The terminals: Ghostty, and GNOME's own (Ptyxis).
    if choices.chosen("terminal")
        && let (Some(want), Some(has)) = (
            read(&home_files.join("ghostty/.config/ghostty/config")),
            read(&paths.home.join(".config/ghostty/config")),
        )
    {
        row(
            f,
            "Ghostty",
            &[
                (
                    "its font",
                    ty::ghostty_value(&has, "font-family"),
                    ty::ghostty_value(&want, "font-family"),
                ),
                (
                    "its size",
                    ty::ghostty_value(&has, "font-size"),
                    ty::ghostty_value(&want, "font-size"),
                ),
            ],
            (
                "The terminal uses your fonts",
                "The terminal uses other fonts than yours",
            ),
            "The terminal doesn't match the code editor, and its icons may show as empty boxes.",
            Some(Fix::Install),
        );
    }
    if choices.chosen("desktop") && have("ptyxis") && have("dconf") {
        let dconf = read(&setup.join("desktop-settings.dconf")).unwrap_or_default();
        let dread = |key: &str| {
            output("dconf", &["read", &format!("/org/gnome/Ptyxis/{key}")]).map(|v| ty::unquote(&v))
        };
        let has = if dread("use-system-font").as_deref() == Some("false") {
            dread("font-name")
        } else {
            Some("the desktop's monospace font".into())
        };
        row(
            f,
            "Ptyxis (GNOME's terminal)",
            &[(
                "its font",
                has,
                ty::dconf_value(&dconf, "org/gnome/Ptyxis", "font-name"),
            )],
            (
                "The terminal uses your fonts",
                "The terminal uses other fonts than yours",
            ),
            "The terminal doesn't match the code editor, and its icons may show as empty boxes.",
            Some(Fix::Install),
        );
    }

    // VS Code: the editor and its terminal.
    if choices.chosen("app:code")
        && let (Some(want), Some(has)) = (
            read(&home_files.join("vscode/.config/Code/User/settings.json"))
                .and_then(|t| ty::json(&t)),
            read(&paths.home.join(".config/Code/User/settings.json")).and_then(|t| ty::json(&t)),
        )
    {
        let pair = |key: &str| (ty::json_str(&has, &[key]), ty::json_str(&want, &[key]));
        let (editor, terminal) = (
            pair("editor.fontFamily"),
            pair("terminal.integrated.fontFamily"),
        );
        row(
            f,
            "VS Code",
            &[
                ("the editor", editor.0, editor.1),
                ("its terminal", terminal.0, terminal.1),
            ],
            (
                "VS Code uses your fonts",
                "VS Code uses other fonts than yours",
            ),
            "The editor doesn't match the terminal, and its icons may show as empty boxes.",
            Some(Fix::Install),
        );
    }

    // Obsidian: your notes. dot install only adds its settings to a vault without any, so
    // a font changed there is set back by hand.
    if choices.chosen("notes")
        && let (Some(want), Some(has)) = (
            read(&setup.join("apps/obsidian/appearance.json")).and_then(|t| ty::json(&t)),
            read(&paths.vault.join(".obsidian/appearance.json")).and_then(|t| ty::json(&t)),
        )
    {
        let pair = |key: &str| (ty::json_str(&has, &[key]), ty::json_str(&want, &[key]));
        let (ui, text, mono) = (
            pair("interfaceFontFamily"),
            pair("textFontFamily"),
            pair("monospaceFontFamily"),
        );
        row(
            f,
            "Obsidian",
            &[
                ("the interface", ui.0, ui.1),
                ("your notes", text.0, text.1),
                ("code", mono.0, mono.1),
            ],
            (
                "Obsidian uses your fonts",
                "Obsidian uses other fonts than yours",
            ),
            "Your notes don't match the rest. Set them in Obsidian: Settings › Appearance › Font.",
            None,
        );
    }

    // Brave: the fonts for websites that don't choose their own.
    let prefs = paths
        .home
        .join(".config/BraveSoftware/Brave-Origin/Default/Preferences");
    if choices.chosen("app:brave-origin")
        && let (Some(want), Some(has)) = (
            read(&setup.join("apps/brave-settings.json")).and_then(|t| ty::json(&t)),
            read(&prefs).and_then(|t| ty::json(&t)),
        )
    {
        let pair = |kind: &str| {
            (
                ty::json_str(&has, &["webkit", "webprefs", "fonts", kind, "Zyyy"]),
                ty::json_str(&want, &["webkit.webprefs", "fonts", kind, "Zyyy"]),
            )
        };
        let (standard, sans, serif, fixed) = (
            pair("standard"),
            pair("sansserif"),
            pair("serif"),
            pair("fixed"),
        );
        row(
            f,
            "Brave",
            &[
                ("its standard font", standard.0, standard.1),
                ("sans-serif", sans.0, sans.1),
                ("serif", serif.0, serif.1),
                ("fixed-width", fixed.0, fixed.1),
            ],
            (
                "Websites in Brave use your fonts",
                "Websites in Brave show other fonts than yours",
            ),
            "Websites that don't choose their own fonts look different from the rest.",
            Some(Fix::Install),
        );
    }
}

fn check_safety(f: &mut Found, choices: &Choices, gh: Option<bool>) {
    f.section("Obsidian, safety, backups and reminder");
    let (paths, home) = (f.paths, &f.paths.home);
    if !choices.chosen("notes") {
        f.info("Obsidian vault: not chosen", "Your notes aren't chosen");
    } else if paths.vault.join(".git").is_dir() {
        f.ok(
            format!("Obsidian vault: {}", paths.tilde(&paths.vault)),
            "Your notes are on this computer",
        );
    } else if gh.is_none() {
        // dot install can't clone it without the sign-in (a new computer, until you do it).
        f.bad(
            "Obsidian vault not cloned: sign in to GitHub first (gh auth login), then dot install",
            "Your notes aren't on this computer yet",
            Why::one(
                "Your notes aren't on this computer, and GitHub needs you signed in to send them.",
            )
            .important(),
            None,
        );
    } else {
        f.bad(
            "Obsidian vault not cloned",
            "Your notes aren't on this computer yet",
            Why::one("Your notes aren't on this computer yet.").important(),
            Some(Fix::Install),
        );
    }
    // The hooks: the secret check and the check on commit messages in both repos; the checks
    // before pushing only run in the dotfiles.
    for d in [&paths.dotfiles, &paths.vault] {
        if !d.join(".git").is_dir() || !choices.chosen("safety") {
            continue;
        }
        let hooks_path = git::output(d, &["config", "core.hooksPath"]).unwrap_or_default();
        let hooks_path = hooks_path.trim();
        let mut hooks = vec!["pre-commit", "commit-msg"];
        let mut what = "secret check before commits, check on commit messages".to_owned();
        if d == &paths.dotfiles {
            hooks.push("pre-push");
            what += ", checks before pushing";
        }
        let dir = std::fs::canonicalize(d.join(hooks_path)).ok();
        let on = !hooks_path.is_empty()
            && hooks.iter().all(|h| {
                dir.as_ref().is_some_and(|dir| {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::metadata(dir.join(h))
                        .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
                })
            });
        let mine = if d == &paths.dotfiles {
            "settings"
        } else {
            "notes"
        };
        if on {
            f.ok(
                format!("{what}: {}", paths.tilde(d)),
                &format!("Your {mine} are checked for secrets before saving"),
            );
        } else {
            f.bad(
                format!("{what} not switched on for {}", paths.tilde(d)),
                format!("Your {mine} aren't checked for secrets before saving"),
                Why::both(
                    "Without them, a password or key could be committed and pushed by mistake.",
                    "Without them, a password or key could be saved to GitHub by mistake.",
                )
                .important(),
                Some(Fix::Install),
            );
        }
    }
    let git_config = |k: &str| {
        output("git", &["config", "--get", k])
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    if git_config("user.email").is_empty() {
        f.bad(
            "git doesn't know your name and email",
            "Your name and email aren't set up for saving",
            Why::both(
                "Commits can't be made until git knows who you are.",
                "Nothing can be saved until your name and email are set.",
            )
            .important(),
            Some(Fix::Install),
        );
    } else {
        f.ok(
            format!("git name and email set ({})", git_config("user.name")),
            "Your name and email are set up for saving",
        );
    }
    if choices.chosen("safety") {
        if home.join(".config/git/signing.gitconfig").is_file()
            && home.join(".ssh/id_ed25519.pub").is_file()
        {
            f.ok(
                "commits signed with this computer's SSH key",
                "Your saved work is signed by this computer",
            );
        } else {
            // Optional: saving works without it (the remote is HTTPS); it only gets your
            // commits a Verified badge on GitHub.
            f.optional(
                "commits aren't signed (optional: they'd show as Verified on GitHub)",
                "Your saved work isn't signed (optional)",
                "Saving works without it.",
                Fix::Ssh,
            );
        }
    }
    match gh {
        Some(true) => f.bad(
            "the GitHub CLI can still add SSH keys to your account",
            "Programs here can still add keys to your GitHub account",
            Why::one(
                "Anything that runs the GitHub CLI could add a key that gets into your account.",
            )
            .important(),
            Some(Fix::GhKeys),
        ),
        Some(false) => f.ok(
            "the GitHub CLI isn't allowed to add SSH keys to your account",
            "Programs here can't add keys to your GitHub account",
        ),
        None => {}
    }
    let period = || {
        output(
            "gsettings",
            &["get", "org.gnome.DejaDup", "periodic-period"],
        )
        .unwrap_or_default()
        .trim()
        .to_owned()
    };
    match backups_state() {
        Some(Backups::On(days)) => f.ok(
            format!(
                "automatic backups (every {} days; the last one {})",
                period(),
                ago(days)
            ),
            "Backups run by themselves",
        ),
        Some(Backups::Late(days)) => f.bad(
            format!(
                "automatic backups: the last one was {}, though they're meant to run every {} days",
                ago(days),
                period()
            ),
            "Your last backup is too old",
            Why::one("What you changed since then isn't backed up.").important(),
            Some(Fix::Backups),
        ),
        Some(Backups::Never) => f.bad(
            "automatic backups haven't run yet (nowhere to back up to: a new computer needs Google Drive connected)",
            "Backups haven't started yet",
            Why::one("Nothing on this computer is backed up yet.").important(),
            Some(Fix::Backups),
        ),
        Some(Backups::Off) => f.bad(
            "automatic backups are off",
            "Automatic backups are off",
            Why::one("Nothing new on this computer is being backed up.").important(),
            Some(Fix::Backups),
        ),
        None => {}
    }
    if have("systemctl") && choices.chosen("safety") {
        if works(
            "systemctl",
            &["--user", "is-enabled", "dotfiles-reminder.timer"],
        ) {
            f.ok(
                "weekly reminder to save settings (dotfiles-reminder.timer)",
                "You get a weekly reminder to save",
            );
        } else {
            f.bad(
                "weekly reminder not switched on",
                "The weekly reminder to save is off",
                "Once a week it tells you if anything on this computer isn't saved.",
                Some(Fix::Install),
            );
        }
    }
}

fn check_saved(f: &mut Found, choices: &Choices, repos: &[PathBuf], snapshots: &Snapshots) {
    let Snapshots { stale, waiting } = snapshots;
    f.section("Saved settings");
    let paths = f.paths;
    // Extensions and themes saved from Brave (setup/apps/brave-settings.json) that this
    // computer's Brave doesn't have: they aren't installed for you, so the fix opens their
    // pages.
    let saved = paths.setup().join("apps/brave-settings.json");
    if choices.chosen("app:brave-origin") && apps::installed("brave-origin") && saved.is_file() {
        let prefs = paths
            .home
            .join(".config/BraveSoftware/Brave-Origin/Default/Preferences");
        f.brave_missing = brave::missing(&saved, &prefs).unwrap_or_default();
        if !f.brave_missing.is_empty() {
            let names: Vec<&str> = f.brave_missing.iter().map(|(_, n)| n.as_str()).collect();
            f.bad(
                format!(
                    "Brave extensions you saved that aren't added here: {}",
                    names.join(", ")
                ),
                "Some Brave extensions you saved aren't added here",
                "Brave doesn't add them by itself: the fix opens each one's page.",
                Some(Fix::BraveExt),
            );
        } else if std::fs::read_to_string(&saved)
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|v| v.get("extensions").cloned())
            .is_some_and(|e| e.as_array().is_some_and(|a| !a.is_empty()))
        {
            f.ok(
                "Brave extensions: all the saved ones are added",
                "Your saved Brave extensions are all added",
            );
        }
    }
    if !waiting.is_empty() {
        f.bad(
            format!(
                "changed on another computer, not applied here yet: {}",
                applied::names(waiting)
            ),
            "Some settings from another computer aren't applied here yet",
            "Until they are, a save leaves them out; applying them replaces this computer's own.",
            Some(Fix::Install),
        );
    }
    if stale.is_empty() {
        if waiting.is_empty() {
            f.ok(
                "snapshots match this computer",
                "Your saved settings match this computer",
            );
        }
    } else {
        f.bad(
            format!("snapshots out of date: {}", stale.join(", ")),
            "Some settings changed since they were saved",
            Why::one(
                "Other computers would get the old settings until the snapshots are saved again.",
            )
            .important(),
            Some(Fix::Save),
        );
    }
    for d in repos {
        let name = paths.tilde(d);
        let mine = if d == &paths.dotfiles {
            "settings"
        } else {
            "notes"
        };
        let state = repo_state(d);
        if state.is_empty() {
            f.ok(
                format!("{name}: everything committed and pushed"),
                &format!("Your {mine} are saved to GitHub"),
            );
        } else {
            f.bad(
                format!("{name}: {state} changes"),
                format!("Your {mine} have changes that aren't saved yet"),
                Why::one(
                    "What you changed here isn't on GitHub yet, so other computers can't get it.",
                )
                .important(),
                Some(Fix::Push),
            );
        }
        let n = repo::behind(d);
        if n > 0 {
            let s = if n > 1 { "s" } else { "" };
            f.bad(
                format!("{name}: GitHub has {n} new commit{s} from another computer"),
                format!("GitHub has newer {mine} from another computer"),
                "What you changed on another computer isn't on this one yet.",
                Some(Fix::Pull),
            );
        } else {
            f.ok(
                format!("{name}: nothing new on GitHub"),
                &format!("Your {mine} have nothing newer on GitHub"),
            );
        }
    }
}

/// The repos there are: the dotfiles, and the notes if cloned.
fn repos(paths: &Paths) -> Vec<PathBuf> {
    [&paths.dotfiles, &paths.vault]
        .into_iter()
        .filter(|d| d.join(".git").is_dir())
        .cloned()
        .collect()
}

/// The weekly reminder: what's unsaved, and backups, as one desktop notification. 1 if
/// there's something, else 0.
fn notify(paths: &Paths, ui: &dyn Ui) -> u8 {
    let repos = repos(paths);
    let fetch = {
        let repos = repos.clone();
        std::thread::spawn(move || repo::fetch(&repos, 10))
    };
    let stale = compare_snapshots(paths).stale;
    let mut msgs = Vec::new();
    if !stale.is_empty() {
        msgs.push(format!(
            "Settings changed since your last save ({} files). Run: dot push",
            stale.len()
        ));
    }
    match backups_state() {
        Some(Backups::Off) => msgs.push(
            "Automatic backups are off. Open Backups and turn on Back Up Automatically.".into(),
        ),
        Some(Backups::Never) => msgs.push(
            "Automatic backups haven't run yet. Open Backups and connect Google Drive.".into(),
        ),
        Some(Backups::Late(days)) => msgs.push(format!(
            "The last backup was {}. Open Backups to see why.",
            ago(days)
        )),
        _ => {}
    }
    // Only once they've piled up: a few backups (your .orig from before) are expected.
    let backups = dotfiles_backups(paths);
    if backups.len() >= BACKUPS_PILED_UP {
        msgs.push(format!(
            "{} backups of files the dotfiles replaced (.orig, .prev). See them: dot check",
            backups.len()
        ));
    }
    let _ = fetch.join();
    for d in &repos {
        let name = paths.tilde(d);
        let state = repo_state(d);
        if !state.is_empty() {
            msgs.push(format!("{name} has {state} changes."));
        }
        let n = repo::behind(d);
        if n > 0 {
            let s = if n > 1 { "s" } else { "" };
            msgs.push(format!(
                "GitHub has {n} new commit{s} for {name}. Run: dot pull"
            ));
        }
    }
    if msgs.is_empty() {
        ui.event(Event::Text("Snapshots up to date, nothing unsaved.".into()));
        return 0;
    }
    let body = format!(
        "{}\nNothing was committed. Details: dot check",
        msgs.join("\n")
    );
    if have("notify-send") {
        let _ = Command::new("notify-send")
            .args([
                "-i",
                "emblem-synchronizing",
                "Dotfiles: things to do",
                &body,
            ])
            .stdin(Stdio::null())
            .status();
    }
    ui.event(Event::Text(body));
    1
}

/// Runs dot check. The exit code: 0 all good (or all fixed), 1 something needs attention.
pub fn run(paths: &Paths, ui: &dyn Ui, root: &Root, o: &Options) -> u8 {
    if o.mode == Mode::Notify {
        return notify(paths, ui);
    }
    let choices = Choices::load(&paths.choices_file());
    let repos = repos(paths);
    // GitHub is the slow part: both repos fetched, and the GitHub CLI's sign-in asked, in
    // the background now, so they're done by the time the end of the check needs them.
    let fetch = {
        let repos = repos.clone();
        std::thread::spawn(move || repo::fetch(&repos, 10))
    };
    let gh = std::thread::spawn(gh_can_add_keys);
    let (title, what) = if o.mode == Mode::Fix {
        (
            "Health check and fix",
            "Checks this computer against ~/code/github/dotfiles, then offers to fix what's wrong.",
        )
    } else {
        (
            "Health check",
            "Is this computer still set up the way ~/code/github/dotfiles says? Asks before fixing anything.",
        )
    };
    ui.event(Event::Header {
        title: title.into(),
        lines: vec![what.into()],
    });
    let mut f = Found {
        paths,
        ui,
        problems: 0,
        why: BTreeMap::new(),
        missing_tools: Vec::new(),
        brave_missing: Vec::new(),
        app_tag: String::new(),
        nvidia: (String::new(), false),
        dev: false,
    };
    std::thread::scope(|scope| {
        // The slowest look, which changes nothing and asks nothing, started now and taken
        // at the end: fresh snapshots to compare with setup/.
        let snapshots = scope.spawn(|| compare_snapshots(paths));
        // And what's asked once and kept: the graphics cards, VS Code's extensions.
        scope.spawn(apps::has_nvidia);
        let extensions = scope.spawn(|| {
            (have("gnome-extensions") && choices.chosen("desktop"))
                .then(|| output("gnome-extensions", &["list", "--enabled"]).unwrap_or_default())
        });
        check_app(&mut f);
        check_links(&mut f, &choices);
        check_tools(&mut f, &choices);
        check_apps(&mut f, &choices);
        check_flatpaks(&mut f, &choices, extensions.join().ok().flatten());
        check_typography(&mut f, &choices);
        // What's left needs GitHub's answers, which can take a while on a slow network.
        ui.event(Event::Waiting(
            "Still asking GitHub about your keys and saved settings…".into(),
        ));
        let gh = gh.join().ok().flatten();
        check_safety(&mut f, &choices, gh);
        let _ = fetch.join();
        let snapshots = snapshots.join().unwrap_or_default();
        check_saved(&mut f, &choices, &repos, &snapshots);
    });

    let s = if ui.captures_output() {
        Style::choose(false, true, "", "")
    } else {
        Style::for_stdout()
    };
    // How it ended, for the terminal: the window says it in its own words, at the top.
    let say = |text: String| {
        if !ui.captures_output() {
            ui.event(Event::Text(text));
        }
    };
    if f.problems == 0 {
        say(format!("\n{}{}✔ All good.{}", s.ok, s.b, s.n));
        return 0;
    }
    let things = if f.problems == 1 {
        "thing needs"
    } else {
        "things need"
    };
    say(format!(
        "\n{}{}✘ {} {things} attention.{}",
        s.err, s.b, f.problems, s.n
    ));
    // The fixes ask before each one: with no one to ask (no terminal, or "yes to
    // everything" from a script that ran this one), none runs.
    if !o.can_ask {
        let how = if o.mode == Mode::Fix {
            "Fix them in a terminal: dot check --fix"
        } else {
            "Fix them later: dot check"
        };
        say(format!("  {}{how}{}", s.dim, s.n));
        return 1;
    }
    if o.mode != Mode::Fix
        && ui.ask(Question::YesNo {
            text: "Fix them one by one (asks before each)?".into(),
            yes: "Fix One by One",
            no: "Not Now",
            default: true,
        }) != Answer::Yes
    {
        say(format!("  {}Fix them later: dot check{}", s.dim, s.n));
        return 1;
    }
    fix(&f, root, &s);
    say(format!("\n  {}Check again: dot check{}", s.dim, s.n));
    1
}

// --- The fixes -------------------------------------------------------------------------

struct Fixes<'a> {
    f: &'a Found<'a>,
    s: &'a Style,
    results: Vec<(String, Outcome, u64)>,
    /// The next step's place in the plan (its id: the window lights up that row).
    next: usize,
}

impl Fixes<'_> {
    fn text(&self, t: impl Into<String>) {
        self.f.ui.event(Event::Text(t.into()));
    }

    fn next_id(&mut self) -> String {
        self.next += 1;
        (self.next - 1).to_string()
    }

    /// The ✘ lines a fix fixes. The window gets them with the step's question in plain
    /// words, which it asks in their place.
    fn why(&self, fix: Fix) {
        let found = self.f.why.get(&fix).cloned().unwrap_or_default();
        let lines: Vec<String> = found.iter().map(|(text, _, _)| text.clone()).collect();
        if self.f.ui.captures_output() {
            self.f
                .ui
                .event(Event::Fixing(plain(fix, &found, self.f.hint(fix))));
            return;
        }
        if lines.is_empty() {
            return;
        }
        let s = self.s;
        let mut out = vec![format!("    {}This fixes:{}", s.dim, s.n)];
        out.extend(lines.iter().map(|l| format!("      {}✘{} {l}", s.err, s.n)));
        self.text(out.join("\n"));
    }

    /// One fix as its own step: shows what it would change, then asks (`default`: what
    /// Enter means); no skips it.
    fn step(
        &mut self,
        title: &str,
        question: &str,
        yes: &'static str,
        default: bool,
        preview: impl FnOnce(&Self),
        run: impl FnOnce(&Self) -> Result<(), String>,
    ) -> bool {
        let ui = self.f.ui;
        let id = self.next_id();
        ui.event(Event::Begin {
            id: id.clone(),
            label: title.into(),
            plain: step_name(title).plain,
        });
        let start = Instant::now();
        preview(self);
        let yes = ui.ask(Question::YesNo {
            text: question.into(),
            yes,
            no: "Skip",
            default,
        }) == Answer::Yes;
        let outcome = if !yes {
            Outcome::Skipped("you chose not to".into())
        } else {
            match run(self) {
                Ok(()) => Outcome::Done,
                Err(why) => Outcome::Failed(why),
            }
        };
        let done = outcome == Outcome::Done;
        ui.event(Event::End {
            id: id.clone(),
            outcome: outcome.clone(),
        });
        self.results
            .push((title.into(), outcome, start.elapsed().as_secs()));
        done
    }

    /// A fix that needs a terminal (a browser sign-in, or sudo's password), in the window:
    /// skipped, saying where to do it instead. True if it was.
    fn terminal_only(&mut self, fix: Fix, title: &str, instead: &str) -> bool {
        let ui = self.f.ui;
        if !ui.captures_output() {
            return false;
        }
        let id = self.next_id();
        ui.event(Event::Begin {
            id: id.clone(),
            label: title.into(),
            plain: step_name(title).plain,
        });
        self.why(fix);
        let outcome = Outcome::Skipped(format!("it needs a terminal: {instead}"));
        ui.event(Event::End {
            id: id.clone(),
            outcome: outcome.clone(),
        });
        self.results.push((title.into(), outcome, 0));
        true
    }

    fn run_command(&self, c: Command) -> Result<(), String> {
        match ui::run(self.f.ui, c) {
            Ok(st) if st.success() => Ok(()),
            Ok(st) => Err(format!("exit code {}", st.code().unwrap_or(1))),
            Err(e) => Err(e.to_string()),
        }
    }

    fn warn(&self, text: impl Into<String>) {
        self.f.ui.event(Event::Warn(text.into()));
    }
}

/// A fix step's question, what it does and what it shows while it runs, in words with no
/// command, path or file name in them: for the window's Plain mode. A fix that runs in a
/// terminal has no busy line.
pub fn plain_words(fix: Fix) -> (&'static str, &'static str, &'static str) {
    match fix {
        Fix::Pull => (
            "Get the changes from GitHub?",
            "Brings in what your other computers saved.",
            "Getting the changes…",
        ),
        Fix::Tools => (
            "Install the missing terminal tools?",
            "It asks for your password.",
            "Installing the terminal tools…",
        ),
        Fix::Sources => (
            "Switch the apps' update sources back on?",
            "An Ubuntu upgrade switched them off, so those apps stopped getting updates.",
            "Switching them back on…",
        ),
        Fix::App => (
            "Update this app?",
            "Its installer asks for your password, so it runs in a terminal.",
            "",
        ),
        Fix::Apps => (
            "Set up the missing apps?",
            "Installs the apps on your saved list that this computer doesn't have, and sets up \
             the firewall and scheduled jobs.",
            "Setting up the apps…",
        ),
        Fix::Install => (
            "Set up the links, extensions and settings?",
            "Links your settings files, adds the apps and GNOME extensions you saved, and \
             applies your saved settings.",
            "Setting things up…",
        ),
        Fix::Ssh => (
            "Set up your SSH key and signing?",
            "GitHub asks you to sign in, so it runs in a terminal.",
            "",
        ),
        Fix::BraveExt => (
            "Open the missing extensions' pages in Brave?",
            "Brave opens a Chrome Web Store page for each one.",
            "Opening Brave…",
        ),
        Fix::Backups => (
            "Open Backups to turn them on?",
            "Opens Backups. Switching on Back Up Automatically is up to you.",
            "Opening Backups…",
        ),
        Fix::GhKeys => (
            "Take back GitHub's permission to add SSH keys?",
            "You approve it in the browser, so it runs in a terminal.",
            "",
        ),
        Fix::Save => (
            "Update the saved copy of this computer's settings?",
            "Only the saved copy on this computer changes: nothing is saved to GitHub yet.",
            "Updating the saved copy…",
        ),
        Fix::Push => (
            "Save your changes to GitHub?",
            "Saves your settings and notes, so your other computers get them.",
            "Saving to GitHub…",
        ),
        // Not steps of their own: the fixes say these as warnings.
        Fix::Restart | Fix::NvidiaKernel => ("", "", ""),
    }
}

/// A fix step as the window asks it: in plain words, what it does, what it shows while it
/// runs, and what's left to you after (when it only opens something).
fn plain(fix: Fix, found: &[(String, String, bool)], hint: String) -> Fixing {
    let (ask, does, busy, yours) = match fix {
        Fix::Pull => (
            "Get the changes from GitHub?",
            "Runs dot pull: brings in what your other computers saved.",
            "Getting the changes…",
            None,
        ),
        Fix::Tools => (
            "Install the missing terminal tools?",
            "Installs them with apt: it asks for your password.",
            "Installing the terminal tools…",
            None,
        ),
        Fix::Sources => (
            "Switch the apps' update sources back on?",
            "An Ubuntu upgrade switched them off, so those apps stopped getting updates.",
            "Switching them back on…",
            None,
        ),
        Fix::App => (
            "Update the dot app?",
            "Its installer asks for your password, so it runs in a terminal.",
            "",
            None,
        ),
        Fix::Apps => (
            "Set up the missing apps?",
            "Runs dot apps: installs what your dotfiles list that this computer doesn't \
             have, and sets up the firewall and scheduled jobs.",
            "Setting up the apps…",
            None,
        ),
        Fix::Install => (
            "Set up the links, extensions and settings?",
            "Runs dot install: links your configs, adds the Flatpak apps and GNOME \
             extensions you saved, and applies your saved settings.",
            "Setting things up…",
            None,
        ),
        Fix::Ssh => (
            "Set up your SSH key and signed commits?",
            "GitHub asks you to sign in, so it runs in a terminal.",
            "",
            None,
        ),
        Fix::BraveExt => (
            "Open the missing extensions' pages in Brave?",
            "Brave opens a Chrome Web Store page for each one.",
            "Opening Brave…",
            Some("Click Add to Brave on each page"),
        ),
        Fix::Backups => (
            "Open Backups to turn them on?",
            "Opens Backups. Switching on Back Up Automatically is up to you.",
            "Opening Backups…",
            Some("Turn on Back Up Automatically in Backups"),
        ),
        Fix::GhKeys => (
            "Take back the GitHub CLI's permission to add SSH keys?",
            "You approve it in the browser, so it runs in a terminal.",
            "",
            None,
        ),
        Fix::Save => (
            "Copy this computer's settings into setup/?",
            "Only setup/ on this computer changes: nothing is saved to GitHub yet.",
            "Refreshing the snapshots…",
            None,
        ),
        Fix::Push => (
            "Save your changes to GitHub?",
            "Commits and pushes your dotfiles and notes, so your other computers get them.",
            "Saving to GitHub…",
            None,
        ),
        // Not steps of their own: the fixes say these as warnings.
        Fix::Restart | Fix::NvidiaKernel => ("", "", "", None),
    };
    let (plain_ask, plain_does, plain_busy) = plain_words(fix);
    Fixing {
        ask: ask.into(),
        does: does.into(),
        busy: busy.into(),
        plain_ask: plain_ask.into(),
        plain_does: plain_does.into(),
        plain_busy: plain_busy.into(),
        fixes: found.iter().map(|(text, _, _)| text.clone()).collect(),
        plain_fixes: found
            .iter()
            .filter(|(_, _, dev)| !dev)
            .map(|(_, plain, _)| plain.clone())
            .collect(),
        dev_fixes: found.iter().filter(|(_, _, dev)| *dev).count(),
        yours: yours.map(Into::into),
        hint,
    }
}

/// The commits waiting on GitHub for each repo (fetched during the check).
fn preview_pull(paths: &Paths, s: &Style) -> Vec<String> {
    let mut out = Vec::new();
    for d in repos(paths) {
        let log =
            git::output(&d, &["log", "--format=%h %s (%cr)", "HEAD..@{u}"]).unwrap_or_default();
        let log: Vec<&str> = log.lines().collect();
        if log.is_empty() {
            continue;
        }
        let stat = git::output(&d, &["diff", "--shortstat", "HEAD...@{u}"]).unwrap_or_default();
        let stat = stat.trim();
        let stat = if stat.is_empty() {
            String::new()
        } else {
            format!(" ({stat})")
        };
        out.push(format!("    {}{}{} gets:{stat}", s.b, paths.tilde(&d), s.n));
        out.extend(log.iter().take(15).map(|l| format!("      {l}")));
        if log.len() > 15 {
            out.push(format!(
                "      {}… and {} more{}",
                s.dim,
                log.len() - 15,
                s.n
            ));
        }
    }
    out
}

/// The fixes the window can't do (a browser sign-in, or sudo's password): it says where to
/// do them instead, without asking.
const APP_STEP: &str = "The dot app";

const SSH_STEP: &str = "SSH key and signed commits";
const GH_KEYS_STEP: &str = "GitHub CLI permissions";
pub const NEEDS_TERMINAL: [&str; 3] = [APP_STEP, SSH_STEP, GH_KEYS_STEP];

/// The Fix page's steps, in its order, with their keys for the window and their titles.
/// Save to GitHub comes last, after them ([`PUSH_STEP`]).
const STEPS: [(Fix, &str, &str); 11] = [
    (Fix::Pull, "pull", "Changes from GitHub"),
    (Fix::Tools, "tools", "Terminal tools"),
    (Fix::Sources, "sources", "Apps' update sources"),
    (Fix::App, "app", APP_STEP),
    (Fix::Apps, "apps", "Apps, firewall, scheduled jobs"),
    (
        Fix::Install,
        "install",
        "Links, extensions, settings, safety checks",
    ),
    (Fix::Ssh, "ssh", SSH_STEP),
    (Fix::BraveExt, "brave", "Brave extensions"),
    (Fix::Backups, "backups", "Automatic backups"),
    (Fix::GhKeys, "gh-keys", GH_KEYS_STEP),
    (Fix::Save, "save", "Snapshots"),
];
const PUSH_STEP: &str = "Save to GitHub";

/// The Fix page's step that fixes a problem with this fix; none for a restart or a kernel
/// Ubuntu hasn't published, which the fixes only say.
fn fix_step(fix: Fix) -> Option<FixStep> {
    if fix == Fix::Push {
        return Some(push_step());
    }
    let (i, (_, key, title)) = STEPS.iter().enumerate().find(|(_, (f, ..))| *f == fix)?;
    Some(FixStep {
        key,
        order: i as u8,
        name: step_name(title),
        // These only open something: what's left is up to you.
        yours: matches!(fix, Fix::BraveExt | Fix::Backups),
    })
}

fn push_step() -> FixStep {
    FixStep {
        key: "push",
        order: STEPS.len() as u8,
        name: StepName::new(PUSH_STEP),
        yours: false,
    }
}

/// The steps the Fix page runs for these problems' steps, in its order, once each: after the
/// snapshots are refreshed it saves to GitHub too.
pub fn fix_plan<'a>(steps: impl IntoIterator<Item = &'a FixStep>) -> Vec<FixStep> {
    let mut plan: Vec<FixStep> = Vec::new();
    for s in steps {
        if !plan.iter().any(|p| p.key == s.key) {
            plan.push(s.clone());
        }
    }
    if plan.iter().any(|p| p.key == "save") && !plan.iter().any(|p| p.key == "push") {
        plan.push(push_step());
    }
    plan.sort_by_key(|p| p.order);
    plan
}

/// A fix step's name for the window: its plain words when the title has a command in it.
fn step_name(title: &str) -> StepName {
    StepName::maybe_plain(
        title,
        match title {
            APP_STEP => Some("The Dotfiles app"),
            SSH_STEP => Some("Your GitHub key and signed saves"),
            "Links, extensions, settings, safety checks" => {
                Some("Your settings, extensions and safety checks")
            }
            _ => None,
        },
    )
}

fn fix(f: &Found, root: &Root, s: &Style) {
    let ui = f.ui;
    let paths = f.paths;
    let mut x = Fixes {
        f,
        s,
        results: Vec::new(),
        next: 0,
    };
    // The steps' titles, so the terminal numbers them.
    let mut titles: Vec<StepName> = Vec::new();
    for (fix, _, title) in STEPS {
        if f.has(fix) {
            titles.push(step_name(title));
        }
    }
    let unsaved_changes = |paths: &Paths| repos(paths).iter().any(|d| !repo_state(d).is_empty());
    let may_push = unsaved_changes(paths) || f.has(Fix::Save);
    if may_push {
        titles.push(StepName::new(PUSH_STEP));
    }
    ui.event(Event::Plan(titles));

    if f.has(Fix::Pull) {
        x.step(
            "Changes from GitHub",
            "Run dot pull?",
            "Get Changes",
            true,
            |x| {
                x.why(Fix::Pull);
                let lines = preview_pull(paths, s);
                if !lines.is_empty() {
                    x.text(lines.join("\n"));
                }
            },
            |x| {
                let ui = x.f.ui;
                let pulled = pull::run(paths, &ui::Nested::new(ui));
                if pulled.code != 0 {
                    return Err("couldn't get the changes".into());
                }
                // Applied now, unless a fix below does it anyway.
                let ask = |text: &str, yes| {
                    ui.ask(Question::YesNo {
                        text: text.into(),
                        yes,
                        no: "Not Now",
                        default: true,
                    }) == Answer::Yes
                };
                if !pulled.changed.is_empty()
                    && !f.has(Fix::Install)
                    && ask(
                        "Apply the changes to this computer now (dot install)?",
                        "Apply",
                    )
                {
                    install_here(paths, ui)?;
                }
                if pulled.apps_changed()
                    && !f.has(Fix::Apps)
                    && ask(
                        "The app list changed. Install the new apps too (dot apps)?",
                        "Install",
                    )
                {
                    apps_here(paths, ui, root)?;
                }
                Ok(())
            },
        );
    }
    if f.has(Fix::Tools) {
        let tools = f.missing_tools.clone();
        x.step(
            "Terminal tools",
            &format!("Install {}?", tools.join(" ")),
            "Install",
            true,
            |x| x.why(Fix::Tools),
            |_| {
                let op = Op::AptGet {
                    action: AptAction::Install,
                    packages: tools.clone(),
                };
                if root.run(ui, op) {
                    Ok(())
                } else {
                    Err("apt-get install didn't work".into())
                }
            },
        );
    }
    if f.has(Fix::Sources) {
        x.step(
            "Apps' update sources",
            "Switch them back on?",
            "Switch On",
            true,
            |x| x.why(Fix::Sources),
            |x| {
                let choices = Choices::load(&paths.choices_file());
                let ctx = Ctx {
                    paths,
                    choices: &choices,
                    ui: x.f.ui,
                    dry_run: false,
                };
                match crate::upgrade::reenable_sources(
                    &ctx,
                    root,
                    Path::new(crate::upgrade::SOURCES_DIR),
                ) {
                    Outcome::Failed(why) => Err(why),
                    _ => Ok(()),
                }
            },
        );
    }
    if f.has(Fix::App)
        && !x.terminal_only(
            Fix::App,
            APP_STEP,
            &format!(
                "bash {}/scripts/install-app.sh",
                paths.tilde(&paths.dotfiles)
            ),
        )
    {
        let tag = if f.app_tag.is_empty() {
            "none pinned"
        } else {
            &f.app_tag
        };
        x.step(
            APP_STEP,
            &format!("Install the pinned dot app ({tag})?"),
            "Install",
            true,
            |x| x.why(Fix::App),
            |x| {
                let mut c = Command::new("bash");
                c.arg(paths.dotfiles.join("scripts/install-app.sh"));
                x.run_command(c)
            },
        );
    }
    if f.has(Fix::Apps) {
        x.step(
            "Apps, firewall, scheduled jobs",
            "Run dot apps?",
            "Set Up",
            true,
            |x| x.why(Fix::Apps),
            |x| apps_here(paths, x.f.ui, root),
        );
    }
    if f.has(Fix::Install) {
        x.step(
            "Links, extensions, settings, safety checks",
            "Run dot install?",
            "Set Up",
            true,
            |x| x.why(Fix::Install),
            |x| install_here(paths, x.f.ui),
        );
    }
    if f.has(Fix::Ssh) && !x.terminal_only(Fix::Ssh, SSH_STEP, "SSH and signing, on the main page")
    {
        x.step(
            SSH_STEP,
            "Run dot ssh?",
            "Run",
            true,
            |x| x.why(Fix::Ssh),
            |x| match crate::ssh::run(paths, &ui::Nested::new(x.f.ui)) {
                0 => Ok(()),
                _ => Err("some of dot ssh didn't work".into()),
            },
        );
    }
    if f.has(Fix::BraveExt) {
        let missing = f.brave_missing.clone();
        x.step(
            "Brave extensions",
            "Open their Chrome Web Store pages in Brave?",
            "Open Pages",
            true,
            |x| x.why(Fix::BraveExt),
            |x| {
                let urls: Vec<String> = missing
                    .iter()
                    .map(|(id, _)| format!("https://chromewebstore.google.com/detail/{id}"))
                    .collect();
                open_detached("brave-origin-stable", &urls)?;
                x.f.ui.event(Event::Line(format!(
                    "• Brave is opening {} page(s): click Add to Brave on each, then run dot check again",
                    urls.len()
                )));
                Ok(())
            },
        );
    }
    if f.has(Fix::Backups) {
        x.step(
            "Automatic backups",
            "Open Backups to set them up?",
            "Open Backups",
            true,
            |x| x.why(Fix::Backups),
            |x| {
                open_detached("deja-dup", &[])?;
                x.f.ui.event(Event::Line(
                    "• Backups is opening: connect Google Drive if asked, turn on Back Up Automatically, then run dot push".into(),
                ));
                Ok(())
            },
        );
    }
    if f.has(Fix::GhKeys)
        && !x.terminal_only(
            Fix::GhKeys,
            GH_KEYS_STEP,
            &format!("gh auth refresh -h github.com --remove-scopes {GH_KEY_SCOPES}"),
        )
    {
        x.step(
            GH_KEYS_STEP,
            "Remove its permission to add SSH keys (approve in the browser)?",
            "Remove",
            true,
            |x| x.why(Fix::GhKeys),
            |x| {
                let mut c = Command::new("gh");
                c.args([
                    "auth",
                    "refresh",
                    "-h",
                    "github.com",
                    "--remove-scopes",
                    GH_KEY_SCOPES,
                ]);
                x.run_command(c)
            },
        );
    }
    if f.has(Fix::Restart) {
        x.warn("The NVIDIA driver needs a restart (and with Secure Boot, the blue MOK screen).");
    }
    if f.has(Fix::NvidiaKernel) {
        x.warn(format!("NVIDIA: {}", f.hint(Fix::NvidiaKernel)));
    }
    // Saving last, after anything above that changed files, in two steps, each asked on its
    // own: the snapshots (only setup/ here changes), then GitHub (commit and push, your
    // notes too). Pushing publishes, so for that one Enter means no.
    let mut refreshed = None;
    if f.has(Fix::Save) {
        refreshed = Some(x.step(
            "Snapshots",
            "Refresh the snapshots in setup/ from this computer?",
            "Refresh",
            true,
            |x| preview_save(x, paths),
            |x| {
                let written = snapshot::write(paths, &paths.setup());
                written.result?;
                x.f.ui
                    .event(Event::Line("✔ setup/ now matches this computer".into()));
                if !written.waiting.is_empty() {
                    let left_out = push::left_out(&written.waiting);
                    x.f.ui.event(Event::Line(format!("! {left_out}")));
                }
                Ok(())
            },
        ));
    }
    let push = push_options(refreshed);
    if unsaved_changes(paths) {
        x.step(
            PUSH_STEP,
            "Commit and push this to GitHub (dot push)?",
            "Save",
            false,
            |x| preview_push(x, paths, refreshed == Some(true)),
            |x| match push::run(paths, &ui::Nested::new(x.f.ui), &push) {
                0 => Ok(()),
                _ => Err("couldn't save to GitHub".into()),
            },
        );
    }
    ui.event(Event::Summary(x.results));
}

/// dot push's options for the last fix (no questions: the fix asked): when you said no to
/// refreshing the snapshots, saving mustn't refresh them either. (`refreshed`: whether they
/// were, if that was asked.)
pub fn push_options(refreshed: Option<bool>) -> push::Options {
    push::Options {
        yes: true,
        snapshot: refreshed != Some(false),
        ..push::Options::default()
    }
}

/// dot install, inside a fix: its steps as lines under the fix's.
fn install_here(paths: &Paths, ui: &dyn Ui) -> Result<(), String> {
    let o = install::Options {
        yes: true,
        ..install::Options::default()
    };
    match install::run(paths, &ui::Nested::new(ui), &o) {
        0 => Ok(()),
        _ => Err("some of dot install didn't work".into()),
    }
}

/// dot apps, inside a fix (its checklist asks what to set up).
fn apps_here(paths: &Paths, ui: &dyn Ui, root: &Root) -> Result<(), String> {
    match apps::run(paths, &ui::Nested::new(ui), root, &apps::Options::default()) {
        0 => Ok(()),
        _ => Err("some of dot apps didn't work".into()),
    }
}

/// The snapshot settings that would change, line by line (written into a copy, as the check
/// does, so looking doesn't change setup/).
fn preview_save(x: &Fixes, paths: &Paths) {
    let s = x.s;
    x.why(Fix::Save);
    if let Some((tmp, _)) = fresh_snapshots(paths) {
        let diff = Command::new("diff")
            .args(["-ru", "-U0", "setup"])
            .arg(tmp.path().join("setup"))
            .current_dir(&paths.dotfiles)
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
            .replace(
                &tmp.path().join("setup").to_string_lossy().into_owned(),
                "setup",
            );
        let lines = git::diff_lines(&diff, 30, "dot push --dry-run", s);
        if !lines.is_empty() {
            let mut out = vec![format!("    {}The snapshots would get:{}", s.dim, s.n)];
            out.extend(lines.iter().map(|l| format!("  {l}")));
            x.text(out.join("\n"));
        }
    }
    x.text(format!(
        "    {}(only setup/ on this computer changes: nothing is saved to GitHub yet){}",
        s.dim, s.n
    ));
}

/// What dot push would save, without changing anything yet.
fn preview_push(x: &Fixes, paths: &Paths, refreshed: bool) {
    let s = x.s;
    x.why(Fix::Push);
    if refreshed {
        // the step before: now it's for saving them
        if !x.f.has(Fix::Push) {
            x.text(format!("    {}This saves:{}", s.dim, s.n));
        }
        x.text(format!(
            "      {}✔{} the snapshots refreshed above",
            s.ok, s.n
        ));
    }
    for d in repos(paths) {
        let files = git::output(&d, &["status", "--short"]).unwrap_or_default();
        let unpushed = git::output(&d, &["log", "--format=%h %s", "@{u}.."]).unwrap_or_default();
        if files.trim().is_empty() && unpushed.trim().is_empty() {
            continue;
        }
        let mut out = vec![format!("    {}{}{} would get:", s.b, paths.tilde(&d), s.n)];
        if !files.trim().is_empty() {
            out.push(format!("    {}Changed files:{}", s.dim, s.n));
            out.extend(files.lines().take(12).map(|l| format!("      {l}")));
            if d == paths.dotfiles {
                let diff = git::output(&d, &["diff", "HEAD", "-U0", "--no-color", "--no-ext-diff"])
                    .unwrap_or_default();
                let all = format!("git -C {} diff", paths.tilde(&d));
                out.extend(
                    git::diff_lines(&diff, 30, &all, s)
                        .iter()
                        .map(|l| format!("  {l}")),
                );
            }
        }
        if !unpushed.trim().is_empty() {
            out.push(format!("    {}Commits not on GitHub yet:{}", s.dim, s.n));
            out.extend(unpushed.lines().map(|l| format!("      {l}")));
        }
        x.text(out.join("\n"));
    }
    x.text(format!(
        "    {}(dot push writes the message from what changed, then commits and pushes to GitHub){}",
        s.dim, s.n
    ));
}

/// Starts a program on its own (it keeps running after dot check ends).
fn open_detached(program: &str, args: &[String]) -> Result<(), String> {
    Command::new("setsid")
        .arg(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("couldn't start {program}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every fix the window asks has its question in plain words and says what it does;
    /// the ones it runs say what they're doing, and the ones that only open something say
    /// what's left to you.
    #[test]
    fn each_fix_asks_in_plain_words() {
        use Fix::*;
        for fix in [
            Pull, Tools, Sources, App, Apps, Install, Ssh, BraveExt, Backups, GhKeys, Save, Push,
        ] {
            let p = plain(
                fix,
                &[("a problem".into(), "A problem".into(), false)],
                "dot apps".into(),
            );
            assert!(p.ask.ends_with('?'), "{fix:?}: {}", p.ask);
            assert!(!p.does.is_empty(), "{fix:?}");
            let terminal = matches!(fix, App | Ssh | GhKeys);
            assert_eq!(p.busy.is_empty(), terminal, "{fix:?}");
            assert_eq!(p.fixes, ["a problem"]);
            // Plain says it in plain words, with a busy line exactly when the other does.
            for text in [&p.plain_ask, &p.plain_does, &p.plain_busy] {
                assert!(crate::plain::is_plain(text), "{fix:?}: {text}");
            }
            assert!(p.plain_ask.ends_with('?'), "{fix:?}: {}", p.plain_ask);
            assert_eq!(p.plain_busy.is_empty(), p.busy.is_empty(), "{fix:?}");
            assert_eq!(p.ask_in(true), p.plain_ask);
            assert_eq!(p.does_in(false), p.does);
            assert_eq!(p.busy_in(true), p.plain_busy);
        }
        assert!(plain(Backups, &[], String::new()).yours.is_some());
        assert!(plain(Apps, &[], String::new()).yours.is_none());
    }

    mod kernels {
        use super::*;
        use proptest::prelude::*;

        /// Kernel versions as Ubuntu names them: 6.17.0-8-generic, 6.8.0-1012-oem.
        fn kernel() -> impl Strategy<Value = String> {
            (
                1u32..8,
                0u32..20,
                0u32..3,
                0u32..1200,
                prop_oneof![Just("generic"), Just("oem"), Just("lowlatency")],
            )
                .prop_map(|(a, b, c, d, e)| format!("{a}.{b}.{c}-{d}-{e}"))
        }

        proptest! {
            #![proptest_config(crate::cases(64))]
            /// Invariant: kernels are put in the order `sort -V` puts them (dot check takes
            /// the newest one before this kernel as the one to start instead).
            #[test]
            fn kernels_in_sort_v_order(set in proptest::collection::btree_set(kernel(), 2..8)) {
                let mut ours: Vec<String> = set.into_iter().collect();
                ours.sort_by(|a, b| version_cmp(a, b));
                let out = Command::new("sh")
                    .args(["-c", &format!("printf '%s\\n' {} | sort -V", ours.join(" "))])
                    .output()
                    .unwrap();
                let theirs: Vec<String> = String::from_utf8(out.stdout).unwrap().lines().map(str::to_owned).collect();
                prop_assert_eq!(ours, theirs);
            }
        }
    }

    #[test]
    fn apps_installed_by_hand_from_apts_history() {
        let history = "\
Start-Date: 2026-01-01
Commandline: apt-get -o APT::Status-Fd=4 --force-unsafe-io install ubuntu-desktop
Install: firefox:amd64 (1.0), gedit:amd64 (2.0)

Commandline: apt install vlc htop
Install: vlc:amd64 (3.0), libvlc5:amd64 (3.0, automatic), htop:amd64 (3.3)

Commandline: /usr/bin/unattended-upgrade
Install: linux-image-7.1:amd64 (7.1)

Commandline: packagekit role='install-packages'
Install: gnome-tweaks:amd64 (46)
";
        assert_eq!(installed_by_hand(history), ["gnome-tweaks", "htop", "vlc"]);
    }

    #[test]
    fn extensions_out_of_step_with_the_list() {
        let list = "blur-my-shell@aunetx\n-caffeine@patapon.info  # off on every computer\nclipboard-indicator@tudmotu.com\n# tiling-assistant@ubuntu.com\n";
        // Caffeine is saved as off but is on here; Clipboard Indicator should be on.
        let (should_be_on, should_be_off) = extensions_out_of_step(
            list,
            "blur-my-shell@aunetx\ncaffeine@patapon.info\ntiling-assistant@ubuntu.com\n",
        );
        assert_eq!(should_be_on, ["clipboard-indicator@tudmotu.com"]);
        assert_eq!(should_be_off, ["caffeine@patapon.info"]);
        // All as saved: nothing.
        let (on, off) = extensions_out_of_step(
            list,
            "blur-my-shell@aunetx\nclipboard-indicator@tudmotu.com\n",
        );
        assert!(on.is_empty() && off.is_empty());
    }

    #[test]
    fn ubuntus_own_sources_from_apt_cache_policy() {
        let policy = "\
Package files:
 100 /var/lib/dpkg/status
     release a=now
 500 http://archive.ubuntu.com/ubuntu resolute/universe amd64 Packages
     release v=26.04,o=Ubuntu,a=resolute,n=resolute,l=Ubuntu,c=universe,b=amd64
     origin archive.ubuntu.com
 500 https://dl.google.com/linux/chrome/deb stable/main amd64 Packages
     release v=1.0,o=Google LLC,a=stable,n=stable,l=Google,c=main,b=amd64
";
        assert_eq!(
            ubuntu_sources(policy),
            ["http://archive.ubuntu.com/ubuntu resolute/universe"]
        );
    }

    #[test]
    fn what_differs_between_two_setup_folders() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("a"), t.path().join("b"));
        for d in [&a, &b] {
            std::fs::create_dir_all(d.join("apps")).unwrap();
            std::fs::write(d.join("same.txt"), "x").unwrap();
        }
        std::fs::write(a.join("changed.dconf"), "1").unwrap();
        std::fs::write(b.join("changed.dconf"), "2").unwrap();
        std::fs::write(b.join("apps/new.json"), "{}").unwrap();
        std::fs::write(a.join("gone.txt"), "").unwrap();
        assert_eq!(
            differences(&a, &b),
            ["apps/new.json (new)", "changed.dconf", "gone.txt (gone)"]
        );
    }

    #[test]
    fn kernels_newest_first() {
        let mut k = vec!["7.0.0-9-generic", "7.0.0-44-generic", "6.19.0-1-generic"];
        k.sort_by(|a, b| version_cmp(b, a));
        assert_eq!(
            k,
            ["7.0.0-44-generic", "7.0.0-9-generic", "6.19.0-1-generic"]
        );
    }

    fn paths_in(home: &Path, dotfiles: &Path) -> Paths {
        Paths {
            home: home.into(),
            dotfiles: dotfiles.into(),
            vault: home.join("no-vault"),
        }
    }

    fn repo_dir() -> PathBuf {
        PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo test sets it"))
            .join("../..")
    }

    #[test]
    fn backups_on_off_never_and_late() {
        let date = |days: i64| {
            output(
                "date",
                &["-d", &format!("-{days} days"), "--iso-8601=seconds"],
            )
            .unwrap()
            .trim()
            .to_owned()
        };
        let with = |periodic: &str, last: String, interval: &str| {
            backups_from(|k| match k {
                "periodic" => periodic.to_owned(),
                "last-backup" => format!("'{last}'"),
                "periodic-period" => interval.to_owned(),
                _ => String::new(),
            })
        };
        assert_eq!(with("false", String::new(), "7"), Some(Backups::Off));
        // On, but none has run yet (a new computer): never, not on.
        assert_eq!(with("true", String::new(), "7"), Some(Backups::Never));
        assert_eq!(with("true", date(3), "7"), Some(Backups::On(3)));
        // More than twice the interval ago is late; a month-long interval isn't, at 20 days.
        assert_eq!(with("true", date(20), "7"), Some(Backups::Late(20)));
        assert_eq!(with("true", date(20), "30"), Some(Backups::On(20)));
    }

    #[test]
    fn the_backups_dot_install_made_are_listed() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path();
        std::fs::create_dir_all(home.join(".config/qBittorrent")).unwrap();
        for f in [
            ".bashrc.orig",
            ".bashrc.orig.20261122-101010",
            ".config/qBittorrent/qBittorrent.conf.prev",
            ".bashrc.mine",
        ] {
            std::fs::write(home.join(f), "").unwrap();
        }
        let paths = paths_in(home, &repo_dir());
        let mut found: Vec<String> = dotfiles_backups(&paths)
            .iter()
            .map(|p| p.strip_prefix(home).unwrap().to_string_lossy().into_owned())
            .collect();
        found.sort();
        assert_eq!(
            found,
            [
                ".bashrc.orig",
                ".bashrc.orig.20261122-101010",
                ".config/qBittorrent/qBittorrent.conf.prev"
            ]
        );
    }

    #[test]
    fn saying_no_to_the_snapshots_keeps_the_push_from_refreshing_them() {
        assert!(push_options(None).snapshot && push_options(None).yes);
        assert!(push_options(Some(true)).snapshot);
        assert!(!push_options(Some(false)).snapshot);
    }

    #[test]
    fn the_commits_a_pull_would_bring() {
        let t = tempfile::tempdir().unwrap();
        let git = |dir: &Path, args: &[&str]| {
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
        };
        let remote = t.path().join("remote.git");
        let (laptop, desktop) = (t.path().join("laptop"), t.path().join("desktop"));
        let s = |p: &Path| p.to_string_lossy().into_owned();
        git(t.path(), &["init", "-q", "--bare", &s(&remote)]);
        git(t.path(), &["clone", "-q", &s(&remote), &s(&laptop)]);
        std::fs::write(laptop.join("a"), "a\n").unwrap();
        git(&laptop, &["add", "a"]);
        git(&laptop, &["commit", "-qm", "first"]);
        git(&laptop, &["push", "-q", "origin", "HEAD"]);
        git(t.path(), &["clone", "-q", &s(&remote), &s(&desktop)]);
        for m in ["Add Steam", "Update dock"] {
            let mut text = std::fs::read_to_string(desktop.join("a")).unwrap();
            text += m;
            text += "\n";
            std::fs::write(desktop.join("a"), text).unwrap();
            git(&desktop, &["commit", "-qam", m]);
        }
        git(&desktop, &["push", "-q"]);
        git(&laptop, &["fetch", "-q"]);
        let plain = Style::choose(false, true, "", "");
        let lines = preview_pull(&paths_in(t.path(), &laptop), &plain).join("\n");
        assert!(
            lines.contains("Add Steam") && lines.contains("Update dock"),
            "{lines}"
        );
        assert!(lines.contains("1 file changed, 2 insertions"), "{lines}");
        assert_eq!(repo::behind(&laptop), 2);
    }

    #[test]
    fn an_entry_for_any_ubuntu_app_is_chosen_with_any_of_them() {
        let c = Choices::from("terminal pkg:vlc", "", None);
        assert!(chosen_entry(&c, "pkg:*"));
        assert!(!chosen_entry(&c, "app:chrome"));
        assert!(chosen_entry(&Choices::default(), "app:chrome")); // nothing chosen: everything
    }

    #[test]
    fn a_problem_says_why_it_matters() {
        let t = tempfile::tempdir().unwrap();
        let paths = paths_in(t.path(), &t.path().join("dotfiles"));
        let ui = ui::Recorder::default();
        let mut f = Found {
            paths: &paths,
            ui: &ui,
            problems: 0,
            why: BTreeMap::new(),
            missing_tools: vec![],
            brave_missing: vec![],
            app_tag: String::new(),
            nvidia: (String::new(), false),
            dev: false,
        };
        f.missing(
            "Fonts",
            "Fonts are in place",
            "Fonts are missing",
            "Text looks wrong.",
            Fix::Install,
            &[],
        );
        f.missing(
            "Tools",
            "Tools are in place",
            "Tools are missing",
            "Shortcuts fail.",
            Fix::Tools,
            &["bat".to_owned()],
        );
        f.optional(
            "commits aren't signed",
            "Your work isn't signed",
            "Saving works without it.",
            Fix::Ssh,
        );
        let checks: Vec<(Mark, String, Option<String>)> = ui
            .events()
            .into_iter()
            .filter_map(|e| match e {
                Event::Check {
                    mark, text, why, ..
                } => Some((mark, text, why)),
                _ => None,
            })
            .collect();
        assert_eq!(
            checks,
            [
                (Mark::Ok, "Fonts".to_owned(), None),
                (
                    Mark::Bad,
                    "Tools: missing bat".to_owned(),
                    Some("Shortcuts fail.".to_owned())
                ),
                (
                    Mark::Info,
                    "commits aren't signed".to_owned(),
                    Some("Saving works without it.".to_owned())
                ),
            ]
        );
        assert_eq!(f.problems, 1, "only the ✘ line is a problem");
    }

    /// The plain title, plain fix and developer flag of every row a full check gives, run
    /// over a folder of its own (the real setup/ files, a home with nothing in it).
    /// A row: mark, technical title, plain title, plain fix, developer-only, the why Plain
    /// shows (the plain one when there is one).
    type Row = (Mark, String, String, Option<String>, bool, Option<String>);

    fn plain_rows() -> &'static Vec<Row> {
        static ROWS: std::sync::OnceLock<Vec<Row>> = std::sync::OnceLock::new();
        ROWS.get_or_init(plain_rows_once)
    }

    fn plain_rows_once() -> Vec<Row> {
        let t = tempfile::tempdir().unwrap();
        let dotfiles = t.path().join("dotfiles");
        std::fs::create_dir_all(&dotfiles).unwrap();
        for e in std::fs::read_dir(repo_dir()).unwrap().flatten() {
            let name = e.file_name();
            if name == "setup" {
                // A copy: the check writes fresh snapshots into a copy of it, which must
                // never be the real folder.
                let copied = Command::new("cp")
                    .arg("-r")
                    .arg(e.path())
                    .arg(dotfiles.join("setup"))
                    .status()
                    .unwrap();
                assert!(copied.success());
            } else if name != ".git" && name != "target" {
                let from = std::fs::canonicalize(e.path()).unwrap();
                std::os::unix::fs::symlink(from, dotfiles.join(name)).unwrap();
            }
        }
        let home = t.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        let paths = paths_in(&home, &dotfiles);
        let ui = ui::Recorder::default();
        run(&paths, &ui, &Root::new(true), &Options::default());
        ui.events()
            .into_iter()
            .filter_map(|e| match e {
                Event::Check {
                    mark,
                    text,
                    plain,
                    plain_fix,
                    dev,
                    why,
                    plain_why,
                    ..
                } => Some((mark, text, plain, plain_fix, dev, plain_why.or(why))),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn every_check_has_a_plain_title() {
        let checks = plain_rows();
        assert!(checks.len() > 10, "only {} rows", checks.len());
        for (_, text, plain, ..) in checks.iter() {
            assert!(!plain.is_empty(), "{text}");
            assert!(plain.chars().next().unwrap().is_uppercase(), "{plain}");
            assert!(plain.chars().count() < 80, "{plain}");
            assert!(crate::plain::is_plain(plain), "{plain}");
        }
    }

    #[test]
    fn every_why_it_matters_is_plain() {
        let mut seen = 0;
        let mut bad: Vec<String> = Vec::new();
        for (_, _, _, _, dev, why) in plain_rows().iter() {
            if *dev {
                continue;
            }
            if let Some(why) = why {
                seen += 1;
                if !crate::plain::is_plain(why) {
                    bad.push(why.clone());
                }
            }
        }
        bad.sort();
        bad.dedup();
        assert!(bad.is_empty(), "not plain: {bad:#?}");
        assert!(seen > 0, "no why sentences in the check");
    }

    #[test]
    fn every_apps_plain_name_is_plain() {
        for e in apps::entries() {
            for name in [
                format!("{}: not chosen", plain_app(&e)),
                format!("{}: not set up", plain_app(&e)),
                format!("{}: nothing to do", plain_app(&e)),
            ] {
                assert!(crate::plain::is_plain(&name), "{name}");
                assert!(name.chars().count() < 80, "{name}");
                assert!(name.starts_with(|c: char| c.is_uppercase()), "{name}");
            }
        }
    }

    #[test]
    fn buttonless_fixes_have_plain_hints() {
        for fix in [
            Fix::Tools,
            Fix::GhKeys,
            Fix::Restart,
            Fix::NvidiaKernel,
            Fix::BraveExt,
        ] {
            for ready in [true, false] {
                let h = plain_hint(fix, ready).unwrap();
                assert!(crate::plain::is_plain(h), "{h}");
            }
        }
        assert_eq!(plain_hint(Fix::Install, false), None);
        assert_eq!(plain_hint(Fix::Apps, true), None);
    }

    #[test]
    fn only_the_dev_choice_rows_are_dev() {
        let checks = plain_rows();
        let dev: Vec<&str> = checks
            .iter()
            .filter(|c| c.4)
            .map(|c| c.1.as_str())
            .collect();
        assert!(!dev.is_empty(), "no dev rows");
        // Chosen or not, every row of the dev entry is a dev row.
        for t in &dev {
            assert!(t.starts_with("Development tools"), "{t}");
        }
        for c in checks
            .iter()
            .filter(|c| c.1.starts_with("Development tools"))
        {
            assert!(c.4, "{}", c.1);
        }
        assert!(
            checks
                .iter()
                .any(|c| !c.4 && !c.1.starts_with("Development tools")),
            "everything is dev"
        );
    }

    /// The arguments of a call's parentheses, split at the top level; `from` is just past
    /// the opening one. Strings are skipped over whole.
    fn call_args(code: &str, from: usize) -> Vec<&str> {
        let (mut depth, mut start, mut in_str) = (1, from, false);
        let mut args = Vec::new();
        let mut chars = code[from..].char_indices();
        while let Some((i, c)) = chars.next() {
            let at = from + i;
            if in_str {
                match c {
                    '\\' => {
                        chars.next();
                    }
                    '"' => in_str = false,
                    _ => {}
                }
                continue;
            }
            match c {
                '"' => in_str = true,
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => {
                    depth -= 1;
                    if depth == 0 {
                        args.push(code[start..at].trim());
                        return args;
                    }
                }
                ',' if depth == 1 => {
                    args.push(code[start..at].trim());
                    start = at + 1;
                }
                _ => {}
            }
        }
        args
    }

    /// Every plain title written as a string literal in the check's own code reads plainly.
    /// Skipped: titles built with format! (checked by the run above) and titles that
    /// are a variable.
    #[test]
    fn the_plain_titles_in_the_source_are_plain() {
        let source = include_str!("check.rs");
        let code = &source[..source.find("#[cfg(test)]").unwrap_or(source.len())];
        let mut titles: Vec<String> = Vec::new();
        let literal = |a: &str| -> Option<String> {
            let a = a.trim().trim_start_matches('&');
            (a.starts_with('"') && a.ends_with('"') && a.len() >= 2)
                .then(|| a[1..a.len() - 1].to_owned())
        };
        // (call, which arguments are plain titles)
        for (call, which) in [
            (".ok(", &[1][..]),
            (".info(", &[1]),
            (".bad(", &[1]),
            (".optional(", &[1]),
            (".missing(", &[1, 2]),
        ] {
            for (at, _) in code.match_indices(call) {
                let args = call_args(code, at + call.len());
                titles.extend(
                    which
                        .iter()
                        .filter_map(|&i| args.get(i).and_then(|a| literal(a))),
                );
            }
        }
        // The typography rows: row(f, app, settings, (ok, bad), why, fix).
        let row = regex::Regex::new(r"\brow\(").unwrap();
        let mut whys: Vec<String> = Vec::new();
        // What Plain shows of a why argument: the plain twin of Why::both(text, plain), or
        // the sentence itself.
        let plain_why = |a: &str| -> Option<String> {
            let a = a.trim();
            if let Some(rest) = a.strip_prefix("Why::both(") {
                return call_args(rest, 0).get(1).and_then(|p| literal(p));
            }
            if let Some(rest) = a.strip_prefix("Why::one(") {
                return call_args(rest, 0).first().and_then(|p| literal(p));
            }
            literal(a)
        };
        for m in row.find_iter(code) {
            let args = call_args(code, m.end());
            if let Some(pair) = args.get(3) {
                let inner = call_args(pair.trim_start_matches('('), 0);
                titles.extend(inner.iter().filter_map(|a| literal(a)));
            }
            whys.extend(args.get(4).and_then(|a| plain_why(a)));
        }
        // The why arguments: bad(text, plain, why, fix), optional(text, plain, why, fix),
        // missing(what, ok, bad, why, fix, items).
        for (call, i) in [(".bad(", 2), (".optional(", 2), (".missing(", 3)] {
            for (at, _) in code.match_indices(call) {
                let args = call_args(code, at + call.len());
                whys.extend(args.get(i).and_then(|a| plain_why(a)));
            }
        }
        let app_why = code.find("const APP_WHY").unwrap();
        let app_why = &code[app_why..app_why + code[app_why..].find(";\n").unwrap()];
        whys.extend(plain_why(app_why.split_once("= ").unwrap().1));
        assert!(whys.len() >= 30, "found only {} whys", whys.len());
        let bad: Vec<&String> = whys.iter().filter(|w| !crate::plain::is_plain(w)).collect();
        assert!(bad.is_empty(), "whys that aren't plain: {bad:#?}");
        // plain_app's own names.
        let from = code.find("fn plain_app").unwrap();
        let body = &code[from..code[from..].find("\n}\n").unwrap() + from];
        let names = regex::Regex::new(r#"=> "([^"]+)""#).unwrap();
        titles.extend(names.captures_iter(body).map(|c| c[1].to_owned()));
        assert!(titles.len() >= 60, "found only {}", titles.len());
        for t in titles {
            assert!(!t.is_empty());
            assert!(t.starts_with(|c: char| c.is_uppercase()), "{t}");
            assert!(t.chars().count() < 80, "{t}");
            assert!(crate::plain::is_plain(&t), "{t}");
        }
    }

    /// Which problems are important and which are extras, by their plain titles as the
    /// source writes them: the rest can wait.
    #[test]
    fn the_important_problems_and_the_extras() {
        let source = include_str!("check.rs");
        let code = &source[..source.find("#[cfg(test)]").unwrap_or(source.len())];
        let (mut important, mut nice) = (Vec::new(), Vec::new());
        for (at, _) in code.match_indices(".bad(") {
            let args = call_args(code, at + 5);
            let (Some(title), Some(why)) = (args.get(1), args.get(2)) else {
                continue;
            };
            let title = title
                .trim()
                .trim_start_matches("format!(")
                .trim_end_matches(')');
            let title = title.trim().trim_matches('"').to_owned();
            if why.trim_end().ends_with(".important()") {
                important.push(title);
            } else if why.trim_end().ends_with(".nice()") {
                nice.push(title);
            }
        }
        assert_eq!(
            important,
            [
                "Your notes aren't on this computer yet",
                "Your notes aren't on this computer yet",
                "Your {mine} aren't checked for secrets before saving",
                "Your name and email aren't set up for saving",
                "Programs here can still add keys to your GitHub account",
                "Your last backup is too old",
                "Backups haven't started yet",
                "Automatic backups are off",
                "Some settings changed since they were saved",
                "Your {mine} have changes that aren't saved yet",
            ]
        );
        assert_eq!(
            nice,
            [
                "Claude adds its name to your work",
                "Files shown in the terminal miss your colours",
                "{name}: not set up",
            ]
        );
        // The other extra: Steam on the NVIDIA card, by its entry's name.
        assert!(code.contains("e.name.starts_with(\"Steam on the NVIDIA card\")"));
        assert!(
            crate::apps::entries()
                .iter()
                .any(|e| e.name.starts_with("Steam on the NVIDIA card"))
        );
        assert_eq!(Why::one("a").rank, Rank::CanWait);
        assert_eq!(Why::both("a", "b").important().rank, Rank::Important);
        assert_eq!(APP_WHY.nice().plain, APP_WHY.plain);
    }

    /// A problem's plain fix is set exactly for the fixes with no button.
    #[test]
    fn a_problem_carries_its_plain_fix() {
        let t = tempfile::tempdir().unwrap();
        let paths = paths_in(t.path(), &t.path().join("dotfiles"));
        let ui = ui::Recorder::default();
        let mut f = Found {
            paths: &paths,
            ui: &ui,
            problems: 0,
            why: BTreeMap::new(),
            missing_tools: vec![],
            brave_missing: vec![],
            app_tag: String::new(),
            nvidia: (String::new(), true),
            dev: true,
        };
        f.bad("a", "A", "Why.", Some(Fix::NvidiaKernel));
        f.bad("b", "B", "Why.", Some(Fix::Install));
        let rows: Vec<(String, Option<String>, bool)> = ui
            .events()
            .into_iter()
            .filter_map(|e| match e {
                Event::Check {
                    plain,
                    plain_fix,
                    dev,
                    ..
                } => Some((plain, plain_fix, dev)),
                _ => None,
            })
            .collect();
        assert_eq!(
            rows,
            [
                (
                    "A".to_owned(),
                    Some("Install Ubuntu's updates, then restart".to_owned()),
                    true
                ),
                ("B".to_owned(), None, true),
            ]
        );
    }

    /// Every sentence the check gives for a problem is a plain sentence: a capital first,
    /// a full stop last, and short enough to read at a glance.
    #[test]
    fn the_sentences_read_as_sentences() {
        let source = include_str!("check.rs");
        let code = &source[..source.find("#[cfg(test)]").unwrap_or(source.len())];
        // The second string argument of each bad(…) / optional(…) / missing(…) call: the
        // string literals that end with a full stop and are followed by a fix, by
        // themselves or in a Why with its rank.
        let re = regex::Regex::new(
            r#""([^"]+)",?\s*(?:\)\s*\.(?:important|nice)\(\),\s*)?(?:Some\(Fix::|None\b|Fix::)"#,
        )
        .unwrap();
        let sentences: Vec<&str> = re
            .captures_iter(code)
            .map(|c| c.get(1).unwrap().as_str())
            .filter(|s| s.ends_with('.'))
            .collect();
        assert!(sentences.len() >= 25, "found {} sentences", sentences.len());
        for s in sentences {
            assert!(s.starts_with(|c: char| c.is_uppercase()), "{s}");
            assert!(s.len() <= 110, "too long to read at a glance: {s}");
        }
    }

    #[test]
    fn each_fix_is_a_step_of_the_plan_asked_first() {
        let t = tempfile::tempdir().unwrap();
        let paths = paths_in(t.path(), &t.path().join("dotfiles"));
        // You say no to dot install; SSH, in the window (the Recorder catches output, as
        // the window does), isn't even asked.
        let ui = ui::Recorder::answering(vec![Answer::No]);
        let mut why = BTreeMap::new();
        why.insert(
            Fix::Install,
            vec![(
                "fonts missing".to_owned(),
                "Fonts are missing".to_owned(),
                false,
            )],
        );
        why.insert(
            Fix::Ssh,
            vec![(
                "commits aren't signed".to_owned(),
                "Your work isn't signed".to_owned(),
                false,
            )],
        );
        let f = Found {
            paths: &paths,
            ui: &ui,
            problems: 2,
            why,
            missing_tools: vec![],
            brave_missing: vec![],
            app_tag: String::new(),
            nvidia: (String::new(), false),
            dev: false,
        };
        fix(
            &f,
            &Root::scripted(&[]),
            &Style::choose(false, true, "", ""),
        );
        let steps: Vec<(String, String)> = ui
            .events()
            .into_iter()
            .filter_map(|e| match e {
                Event::Begin { id, label, .. } => Some((id, label)),
                _ => None,
            })
            .collect();
        assert_eq!(
            steps,
            [
                (
                    "0".to_owned(),
                    "Links, extensions, settings, safety checks".to_owned()
                ),
                ("1".to_owned(), "SSH key and signed commits".to_owned())
            ]
        );
        let ends: Vec<Outcome> = ui
            .events()
            .into_iter()
            .filter_map(|e| match e {
                Event::End { outcome, .. } => Some(outcome),
                _ => None,
            })
            .collect();
        assert_eq!(ends[0], Outcome::Skipped("you chose not to".into()));
        assert!(
            matches!(&ends[1], Outcome::Skipped(why) if why.starts_with("it needs a terminal")),
            "{ends:?}"
        );
        assert_eq!(ui.asked.lock().unwrap().len(), 1); // only dot install was asked about
    }

    /// Each problem names the Fix page's step that fixes it, and the plan for some problems
    /// is those steps in the Fix page's order, once each, with Save to GitHub after the
    /// snapshots.
    #[test]
    fn the_steps_for_some_problems() {
        assert_eq!(fix_step(Fix::Restart), None, "a restart is only said");
        assert_eq!(fix_step(Fix::NvidiaKernel), None);
        let install = fix_step(Fix::Install).unwrap();
        assert_eq!(install.key, "install");
        assert_eq!(
            install.name.shown(true),
            "Your settings, extensions and safety checks"
        );
        assert!(!install.yours);
        assert!(
            fix_step(Fix::Backups).unwrap().yours,
            "it only opens Backups"
        );
        assert!(fix_step(Fix::BraveExt).unwrap().yours);
        let steps = [
            Fix::Save,
            Fix::Install,
            Fix::Install,
            Fix::Apps,
            Fix::Backups,
        ]
        .map(|f| fix_step(f).unwrap());
        let keys: Vec<_> = fix_plan(&steps).iter().map(|s| s.key).collect();
        assert_eq!(keys, ["apps", "install", "backups", "save", "push"]);
        let push = [fix_step(Fix::Push).unwrap(), fix_step(Fix::Save).unwrap()];
        let keys: Vec<_> = fix_plan(&push).iter().map(|s| s.key).collect();
        assert_eq!(keys, ["save", "push"], "Save to GitHub once, last");
        // Every fix the Fix page runs as a step of its own has one.
        for fix in [
            Fix::Pull,
            Fix::Tools,
            Fix::Sources,
            Fix::App,
            Fix::Apps,
            Fix::Install,
            Fix::Ssh,
            Fix::BraveExt,
            Fix::Backups,
            Fix::GhKeys,
            Fix::Save,
            Fix::Push,
        ] {
            assert!(fix_step(fix).is_some(), "{fix:?}");
        }
    }

    /// Every fix step the window lists reads in plain words when shown in Plain mode.
    #[test]
    fn step_names_are_plain_when_shown() {
        let t = tempfile::tempdir().unwrap();
        let paths = paths_in(t.path(), &t.path().join("dotfiles"));
        // Nothing is answered, so every step is asked about and none runs.
        let ui = ui::Recorder::default();
        let why = [
            Fix::Pull,
            Fix::Tools,
            Fix::Sources,
            Fix::App,
            Fix::Apps,
            Fix::Install,
            Fix::Ssh,
            Fix::BraveExt,
            Fix::Backups,
            Fix::GhKeys,
            Fix::Save,
        ]
        .into_iter()
        .map(|f| (f, vec![("a".to_owned(), "A".to_owned(), false)]))
        .collect();
        let f = Found {
            paths: &paths,
            ui: &ui,
            problems: 11,
            why,
            missing_tools: vec!["bat".to_owned()],
            brave_missing: vec![],
            app_tag: String::new(),
            nvidia: (String::new(), false),
            dev: false,
        };
        fix(
            &f,
            &Root::scripted(&[]),
            &Style::choose(false, true, "", ""),
        );
        let names = ui.step_names();
        assert!(names.len() >= 20, "{names:?}");
        for n in names {
            assert!(crate::plain::is_plain(n.shown(true)), "{n:?}");
        }
    }

    /// A step carries the plain titles of the problems it fixes and how many developer
    /// ones it fixes too; its technical lines still list both.
    #[test]
    fn fixing_carries_plain_fixes_and_dev_count() {
        let t = tempfile::tempdir().unwrap();
        let paths = paths_in(t.path(), &t.path().join("dotfiles"));
        let ui = ui::Recorder::answering(vec![Answer::No]);
        let mut f = Found {
            paths: &paths,
            ui: &ui,
            problems: 0,
            why: BTreeMap::new(),
            missing_tools: vec![],
            brave_missing: vec![],
            app_tag: String::new(),
            nvidia: (String::new(), false),
            dev: false,
        };
        f.bad(
            "ONLYOFFICE: missing",
            "ONLYOFFICE isn't installed",
            "Why.",
            Some(Fix::Install),
        );
        f.dev = true;
        f.bad(
            "build tools: missing",
            "Tools for building apps are missing",
            "Why.",
            Some(Fix::Install),
        );
        fix(
            &f,
            &Root::scripted(&[]),
            &Style::choose(false, true, "", ""),
        );
        let fixing = ui
            .events()
            .into_iter()
            .find_map(|e| match e {
                Event::Fixing(x) => Some(x),
                _ => None,
            })
            .unwrap();
        assert_eq!(fixing.plain_fixes, ["ONLYOFFICE isn't installed"]);
        assert_eq!(fixing.dev_fixes, 1);
        assert_eq!(
            fixing.fixes,
            ["ONLYOFFICE: missing", "build tools: missing"]
        );
    }

    #[test]
    fn fixes_are_offered_in_order() {
        let mut fixes = vec![
            Fix::Push,
            Fix::Install,
            Fix::Pull,
            Fix::Save,
            Fix::Tools,
            Fix::Apps,
        ];
        fixes.sort();
        assert_eq!(
            fixes,
            [
                Fix::Pull,
                Fix::Tools,
                Fix::Apps,
                Fix::Install,
                Fix::Save,
                Fix::Push
            ]
        );
    }
}
