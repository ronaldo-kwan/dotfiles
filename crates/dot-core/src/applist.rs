//! The window's Apps page: every app the dotfiles know of, and the ones you installed that
//! they don't, each with where it comes from and where it stands on this computer; and what
//! its buttons change.
//!
//! Where an app's place is written down:
//! - setup/apt-packages.txt (Ubuntu apps) and setup/flatpaks.txt (Flathub): saved, for every
//!   computer. A line "-name" keeps one off new computers on purpose (it stays where it is).
//! - The apps from their makers are dot apps' own ([`apps::APP_PARTS`]): saved by being there.
//! - setup/apps-removed.txt: removed on purpose, on every computer, by the words the choices
//!   use (pkg:vlc, flatpak:org.gnome.Boxes, app:steam). A computer that still has one is told
//!   so (here and by dot check), no list puts it on a new computer, and dot push doesn't save
//!   it again from a computer that still has it.
//! - ~/.config/dotfiles/choices, this computer's own: a line "-pkg:vlc" leaves one off this
//!   computer only (dot install, dot apps and dot check skip it here).
//!
//! [`list`] and [`plan`] only read and write text, so they're tested on made-up computers;
//! [`read`] asks this one.

use crate::apps;
use crate::choices::Choices;
use crate::paths::Paths;
use crate::root::Root;
use crate::ui::Ui;
use dot_privileged::{AptAction, Op};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::{Command, Stdio};

/// The apps removed on purpose, in setup/.
pub const REMOVED: &str = "apps-removed.txt";
const UBUNTU: &str = "apt-packages.txt";
const FLATPAKS: &str = "flatpaks.txt";
const REMOVED_HEADER: &str = "\
# Apps removed on purpose, from every computer (the window's Apps page writes this).
# A computer that still has one shows it as removed on another computer, and dot check
# says so; Install or Keep in the Apps page brings it back.
";

/// The files that say where each app stands, as text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lists {
    pub ubuntu: String,
    pub flatpaks: String,
    pub removed: String,
    /// ~/.config/dotfiles/choices (None: there's none, so everything is chosen).
    pub choices: Option<String>,
}

impl Lists {
    pub fn read(paths: &Paths) -> Lists {
        let read = |p: &Path| std::fs::read_to_string(p).ok();
        let setup = paths.setup();
        Lists {
            ubuntu: read(&setup.join(UBUNTU)).unwrap_or_default(),
            flatpaks: read(&setup.join(FLATPAKS)).unwrap_or_default(),
            removed: read(&setup.join(REMOVED)).unwrap_or_default(),
            choices: read(&paths.choices_file()),
        }
    }

    /// Writes the files that differ from `before`.
    pub fn write(&self, paths: &Paths, before: &Lists) -> Result<(), String> {
        let setup = paths.setup();
        let put = |p: &Path, text: &str| {
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            std::fs::write(p, text).map_err(|e| format!("couldn't write {}: {e}", p.display()))
        };
        if self.ubuntu != before.ubuntu {
            put(&setup.join(UBUNTU), &self.ubuntu)?;
        }
        if self.flatpaks != before.flatpaks {
            put(&setup.join(FLATPAKS), &self.flatpaks)?;
        }
        if self.removed != before.removed {
            put(&setup.join(REMOVED), &self.removed)?;
        }
        if self.choices != before.choices
            && let Some(text) = &self.choices
        {
            put(&paths.choices_file(), text)?;
        }
        Ok(())
    }

    /// The words of the apps removed on purpose.
    pub fn removed(&self) -> BTreeSet<String> {
        words(&self.removed)
    }

    /// What this computer takes, from its choices file alone.
    pub fn choices(&self) -> Choices {
        Choices::from("", "", self.choices.clone())
    }

    /// Does setup/apt-packages.txt have this package (saved, or kept off new computers), or
    /// was it removed on purpose?
    pub fn knows_package(&self, package: &str) -> bool {
        lines(&self.ubuntu).any(|l| l.id == package)
            || self.removed().contains(&format!("pkg:{package}"))
    }
}

/// An entry of a list: its ID, whether it's a "-id" line, and its comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line<'a> {
    pub id: &'a str,
    pub off: bool,
    pub comment: &'a str,
}

/// A list's entries (not its comment lines and blank lines).
pub fn lines(text: &str) -> impl Iterator<Item = Line<'_>> {
    text.lines().filter_map(entry_of)
}

fn entry_of(line: &str) -> Option<Line<'_>> {
    let (body, comment) = line.split_once('#').unwrap_or((line, ""));
    let word = body.split_whitespace().next()?;
    let (id, off) = match word.strip_prefix('-') {
        Some(id) => (id, true),
        None => (word, false),
    };
    (!id.is_empty()).then_some(Line {
        id,
        off,
        comment: comment.trim(),
    })
}

/// The IDs a list has as entries (not "-id" ones).
pub fn words(text: &str) -> BTreeSet<String> {
    lines(text)
        .filter(|l| !l.off)
        .map(|l| l.id.to_owned())
        .collect()
}

/// The text without any line for this ID, saved or kept off (every line ends in a newline).
fn without_id(text: &str, id: &str) -> String {
    text.lines()
        .filter(|l| entry_of(l).is_none_or(|e| e.id != id))
        .map(|l| format!("{l}\n"))
        .collect()
}

/// An entry's line, its comment lined up as in setup/apt-packages.txt.
fn entry_line(id: &str, off: bool, comment: &str) -> String {
    let word = if off { format!("-{id}") } else { id.to_owned() };
    let comment = comment.replace(['\n', '\r'], " ");
    let comment = comment.trim();
    if comment.is_empty() {
        format!("{word}\n")
    } else {
        format!("{word:<30} # {comment}\n")
    }
}

/// Saved for every computer: its line (in its place by name if `sorted`, else at the end),
/// instead of a "-id" one. A line that's there already stays as it is.
pub fn saved(text: &str, id: &str, comment: &str, sorted: bool) -> String {
    if lines(text).any(|l| l.id == id && !l.off) && !lines(text).any(|l| l.id == id && l.off) {
        return text.to_owned();
    }
    let rest = without_id(text, id);
    let line = entry_line(id, false, comment);
    if !sorted {
        return rest + &line;
    }
    let mut out = String::new();
    let mut placed = false;
    for l in rest.lines() {
        if !placed && entry_of(l).is_some_and(|e| e.id > id) {
            out += &line;
            placed = true;
        }
        out += l;
        out += "\n";
    }
    if !placed {
        out += &line;
    }
    out
}

/// Kept off new computers: a "-id" line instead of its line.
pub fn kept_off(text: &str, id: &str, comment: &str) -> String {
    without_id(text, id) + &entry_line(id, true, comment)
}

/// In the list of apps removed on purpose (which starts with what it is, when new).
pub fn with_removed(text: &str, word: &str) -> String {
    if words(text).contains(word) {
        return text.to_owned();
    }
    let mut out = if text.trim().is_empty() {
        REMOVED_HEADER.to_owned()
    } else {
        without_id(text, word)
    };
    out += &entry_line(word, false, "");
    out
}

/// This computer leaves it off: a "-word" line in its choices file.
pub fn left_off_here(choices: Option<&str>, word: &str) -> Option<String> {
    let text = choices.unwrap_or_default();
    if Choices::from("", "", Some(text.to_owned()))
        .skip
        .iter()
        .any(|s| s == word)
    {
        return choices.map(str::to_owned);
    }
    let mut out: String = text.lines().map(|l| format!("{l}\n")).collect();
    out += &format!("-{word}\n");
    Some(out)
}

/// No "-word" line for it in the choices file (other words on such a line stay).
pub fn not_left_off(choices: Option<&str>, word: &str) -> Option<String> {
    let text = choices?;
    let mut out = String::new();
    for l in text.lines() {
        if let Some(rest) = l.strip_prefix('-') {
            let kept: Vec<&str> = rest.split_whitespace().filter(|w| *w != word).collect();
            if kept.len() != rest.split_whitespace().count() {
                if !kept.is_empty() {
                    out += &format!("-{}\n", kept.join(" "));
                }
                continue;
            }
        }
        out += l;
        out += "\n";
    }
    Some(out)
}

/// This computer takes it: no "-word" line, and the word itself when the file names only
/// some things (the website's choices).
pub fn chosen_here(choices: Option<&str>, word: &str) -> Option<String> {
    let mut out = not_left_off(choices, word)?;
    if !Choices::from("", "", Some(out.clone())).chosen(word) {
        out += &format!("{word}\n");
    }
    Some(out)
}

/// Where an app comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    /// Its maker's own update source, which dot apps adds (Chrome, VS Code, Steam…).
    Maker,
    /// Ubuntu's own archive: setup/apt-packages.txt.
    Ubuntu,
    /// Flathub: setup/flatpaks.txt.
    Flathub,
    /// Installed from a PPA or a downloaded .deb: no list can hold it.
    Other,
}

impl Source {
    pub const ALL: [Source; 4] = [
        Source::Maker,
        Source::Ubuntu,
        Source::Flathub,
        Source::Other,
    ];

    /// How the choices name its apps: "app:", "pkg:", "flatpak:".
    pub fn prefix(self) -> &'static str {
        match self {
            Source::Maker => "app:",
            Source::Ubuntu | Source::Other => "pkg:",
            Source::Flathub => "flatpak:",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Source::Maker => "From their makers",
            Source::Ubuntu => "From Ubuntu",
            Source::Flathub => "From Flathub",
            Source::Other => "From elsewhere",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Source::Maker => "Each from its maker's own update source, checked before it's added",
            Source::Ubuntu => "Ubuntu's own apps: setup/apt-packages.txt",
            Source::Flathub => "Flatpak apps: setup/flatpaks.txt",
            Source::Other => {
                "From a PPA or a downloaded .deb: a new computer can't get these from a list"
            }
        }
    }
}

/// Where an app stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum State {
    /// Saved, and on this computer.
    Installed,
    /// Saved, and not on this computer yet.
    Missing,
    /// Saved, but this computer leaves it off.
    LeftOffHere,
    /// Kept off new computers on purpose ("-name" in its list).
    NotForNew,
    /// On this computer, in no list: a new computer wouldn't get it.
    NotSaved,
    /// Removed on purpose, but still on this computer.
    RemovedElsewhere,
    /// Removed on purpose, and not here either.
    Removed,
}

impl State {
    pub fn text(self) -> &'static str {
        match self {
            State::Installed => "Installed",
            State::Missing => "Not on this computer",
            State::LeftOffHere => "Left off this computer",
            State::NotForNew => "Not for new computers",
            State::NotSaved => "Not saved",
            State::RemovedElsewhere => "Removed on another computer",
            State::Removed => "Removed",
        }
    }

    /// Something to do about it here?
    pub fn wants_attention(self) -> bool {
        matches!(
            self,
            State::Missing | State::NotSaved | State::RemovedElsewhere
        )
    }
}

/// One app, as the page shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    /// As the choices name it: "pkg:vlc", "flatpak:org.gnome.Boxes", "app:steam".
    pub word: String,
    /// The package or Flatpak ID.
    pub id: String,
    pub name: String,
    /// The list's comment for it, if any.
    pub about: String,
    pub source: Source,
    pub state: State,
    pub installed: bool,
    /// What removing it removes: its packages (the installed ones), or the Flatpak app.
    pub packages: Vec<String>,
    /// Its icon's name, from its .desktop file (a Flatpak's is its ID).
    pub icon: Option<String>,
}

/// What a button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    /// Install it here (and save it again if it was removed on purpose).
    Install,
    /// Remove it from this computer, or from every computer (the page asks which).
    Remove,
    /// Save it, so new computers get it.
    Save,
    /// Keep it here, but not on new computers.
    KeepOff,
    /// Saved, but not on this computer.
    LeaveOffHere,
    /// Not on this computer anyway: remove it from every computer.
    Forget,
    /// Removed on another computer: keep it after all (saved again).
    Keep,
}

impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Action::Install => "Install",
            Action::Remove => "Remove…",
            Action::Save => "Save",
            Action::KeepOff => "Don't save",
            Action::LeaveOffHere => "Leave off this computer",
            Action::Forget => "Remove from every computer",
            Action::Keep => "Keep it",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Action::Install => "Install it on this computer",
            Action::Remove => "Remove it from this computer, or from every computer",
            Action::Save => "New computers get it too",
            Action::KeepOff => "Keep it here, but don't put it on new computers",
            Action::LeaveOffHere => "Keep it saved, but don't put it on this computer",
            Action::Forget => "No computer gets it, and any that has it is told to remove it",
            Action::Keep => "Save it again, so it stays here and new computers get it",
        }
    }
}

/// What the buttons offer for an app, the main one first.
pub fn actions(app: &App) -> Vec<Action> {
    use Action::*;
    let can_save = matches!(app.source, Source::Ubuntu | Source::Flathub);
    match app.state {
        State::Installed => vec![Remove],
        State::Missing => vec![Install, LeaveOffHere, Forget],
        State::LeftOffHere => vec![Install, Forget],
        State::NotForNew if app.installed => vec![Save, Remove],
        State::NotForNew => vec![Install, Save, Forget],
        State::NotSaved if can_save => vec![Save, KeepOff, Remove],
        State::NotSaved => vec![KeepOff, Remove],
        State::RemovedElsewhere => vec![Remove, Keep],
        State::Removed if app.source == Source::Other => vec![],
        State::Removed => vec![Install],
    }
}

/// A change to the lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Save,
    KeepOff,
    /// Out of its list, into the removed ones, and not left off here (no need any more).
    Forget,
    Unremove,
    LeaveOffHere,
    ChooseHere,
}

/// What a button does: the changes to the lists, and whether it installs or removes the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub changes: Vec<Change>,
    pub install: bool,
    pub uninstall: bool,
}

/// The plan for an action. `everywhere`: for Remove, from every computer (else this one).
pub fn plan(app: &App, action: Action, everywhere: bool) -> Plan {
    let mut p = Plan {
        changes: vec![],
        install: false,
        uninstall: false,
    };
    let saves = app.source != Source::Maker;
    match action {
        Action::Install => {
            p.install = true;
            p.changes = vec![Change::ChooseHere, Change::Unremove];
            if app.state == State::Removed && saves {
                p.changes.push(Change::Save);
            }
        }
        Action::Remove => {
            p.uninstall = true;
            // Removed on another computer already: only this one to go.
            p.changes = match app.state {
                State::RemovedElsewhere => vec![],
                _ if everywhere => vec![Change::Forget],
                // Saved: left off this computer, so nothing puts it back here.
                State::Installed => vec![Change::LeaveOffHere],
                _ => vec![],
            };
        }
        Action::Save => p.changes = vec![Change::Save],
        Action::KeepOff => p.changes = vec![Change::KeepOff],
        Action::LeaveOffHere => p.changes = vec![Change::LeaveOffHere],
        Action::Forget => p.changes = vec![Change::Forget],
        Action::Keep => {
            p.changes = vec![Change::Unremove];
            if saves {
                p.changes.push(Change::Save);
            }
        }
    }
    p
}

/// The lists after a change for this app.
pub fn edited(lists: &Lists, app: &App, change: Change) -> Lists {
    let mut l = lists.clone();
    let comment = if app.name != app.id && app.source == Source::Ubuntu {
        app.name.as_str()
    } else {
        ""
    };
    fn list(l: &mut Lists, source: Source) -> Option<&mut String> {
        match source {
            Source::Ubuntu | Source::Other => Some(&mut l.ubuntu),
            Source::Flathub => Some(&mut l.flatpaks),
            Source::Maker => None,
        }
    }
    // flatpaks.txt is kept sorted, and without comments (dot push writes it from the apps).
    let sorted = app.source == Source::Flathub;
    let comment = if sorted { "" } else { comment };
    match change {
        Change::Save => {
            if let Some(t) = list(&mut l, app.source) {
                *t = saved(t, &app.id, comment, sorted);
            }
        }
        Change::KeepOff => {
            if let Some(t) = list(&mut l, app.source) {
                *t = kept_off(t, &app.id, comment);
            }
        }
        Change::Forget => {
            if let Some(t) = list(&mut l, app.source) {
                *t = without_id(t, &app.id);
            }
            l.removed = with_removed(&l.removed, &app.word);
            l.choices = not_left_off(l.choices.as_deref(), &app.word);
        }
        Change::Unremove => {
            if words(&l.removed).contains(&app.word) {
                l.removed = without_id(&l.removed, &app.word);
            }
        }
        Change::LeaveOffHere => l.choices = left_off_here(l.choices.as_deref(), &app.word),
        Change::ChooseHere => l.choices = chosen_here(l.choices.as_deref(), &app.word),
    }
    l
}

/// What this computer has, for [`list`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    pub lists: Lists,
    /// The Ubuntu packages installed (of those that matter here).
    pub packages: BTreeSet<String>,
    /// The ones you installed yourself (check::by_hand), saved or not.
    pub by_hand: BTreeSet<String>,
    /// Which of the packages Ubuntu's own archive has.
    pub ubuntus: BTreeSet<String>,
    /// The Flatpak apps installed: ID → name.
    pub flatpaks: BTreeMap<String, String>,
    /// From the .desktop files: package → (name, icon).
    pub desktop: BTreeMap<String, (String, Option<String>)>,
}

/// Every app, by where it comes from and then by name.
pub fn list(f: &Facts) -> Vec<App> {
    let choices = f.lists.choices();
    let removed = f.lists.removed();
    let state = |word: &str, saved: bool, off: bool, installed: bool| -> Option<State> {
        if removed.contains(word) {
            Some(if installed {
                State::RemovedElsewhere
            } else {
                State::Removed
            })
        } else if saved {
            Some(if installed {
                State::Installed
            } else if choices.chosen(word) {
                State::Missing
            } else {
                State::LeftOffHere
            })
        } else if off {
            Some(State::NotForNew)
        } else {
            installed.then_some(State::NotSaved)
        }
    };
    let mut rows: BTreeMap<String, App> = BTreeMap::new();

    // From their makers: saved by being dot apps' own.
    let names: BTreeMap<&str, &str> = apps::entries()
        .iter()
        .map(|e| (e.choice, apps::short(e.name)))
        .collect();
    let maker_parts: BTreeSet<&str> = apps::APP_PARTS
        .iter()
        .flat_map(|(_, p)| p.iter().copied())
        .collect();
    for (choice, parts) in apps::APP_PARTS {
        let here: Vec<String> = parts
            .iter()
            .filter(|p| f.packages.contains(**p))
            .map(|p| (*p).to_owned())
            .collect();
        let installed = !here.is_empty();
        let Some(st) = state(choice, true, false, installed) else {
            continue;
        };
        let icon = parts
            .iter()
            .find_map(|p| f.desktop.get(*p))
            .and_then(|d| d.1.clone());
        rows.insert(
            (*choice).to_owned(),
            App {
                word: (*choice).to_owned(),
                id: parts[0].to_owned(),
                name: names.get(choice).copied().unwrap_or(choice).to_owned(),
                about: String::new(),
                source: Source::Maker,
                state: st,
                installed,
                packages: if installed {
                    here
                } else {
                    parts.iter().map(|p| (*p).to_owned()).collect()
                },
                icon,
            },
        );
    }

    // Ubuntu's: the list, the ones you installed yourself, and the removed ones.
    // (id → saved, kept off, comment)
    let mut ubuntu: BTreeMap<String, (bool, bool, String)> = BTreeMap::new();
    for l in lines(&f.lists.ubuntu) {
        let e = ubuntu.entry(l.id.to_owned()).or_default();
        if l.off {
            e.1 = true;
        } else {
            e.0 = true;
        }
        if e.2.is_empty() {
            e.2 = l.comment.to_owned();
        }
    }
    for p in &f.by_hand {
        ubuntu.entry(p.clone()).or_default();
    }
    for w in &removed {
        if let Some(p) = w.strip_prefix("pkg:") {
            ubuntu.entry(p.to_owned()).or_default();
        }
    }
    for (id, (saved, off, comment)) in ubuntu {
        if maker_parts.contains(id.as_str()) {
            continue; // its maker's app has a row
        }
        let word = format!("pkg:{id}");
        let installed = f.packages.contains(&id);
        // One you installed yourself counts as not saved only while apt says it's there.
        let Some(st) = state(&word, saved, off, installed) else {
            continue;
        };
        let source = if saved || off || f.ubuntus.contains(&id) {
            Source::Ubuntu
        } else {
            Source::Other
        };
        // Its launcher's name; without one (a font, a command), the package's own.
        let (name, icon) = match f.desktop.get(&id) {
            Some((n, i)) => (n.clone(), i.clone()),
            None => (id.clone(), None),
        };
        rows.insert(
            word.clone(),
            App {
                word,
                id: id.clone(),
                name,
                about: comment,
                source,
                state: st,
                installed,
                packages: vec![id],
                icon,
            },
        );
    }

    // Flathub's.
    let mut flathub: BTreeMap<String, (bool, bool)> = BTreeMap::new();
    for l in lines(&f.lists.flatpaks) {
        let e = flathub.entry(l.id.to_owned()).or_default();
        if l.off {
            e.1 = true;
        } else {
            e.0 = true;
        }
    }
    for id in f.flatpaks.keys() {
        flathub.entry(id.clone()).or_default();
    }
    for w in &removed {
        if let Some(id) = w.strip_prefix("flatpak:") {
            flathub.entry(id.to_owned()).or_default();
        }
    }
    for (id, (saved, off)) in flathub {
        let word = format!("flatpak:{id}");
        let installed = f.flatpaks.contains_key(&id);
        let Some(st) = state(&word, saved, off, installed) else {
            continue;
        };
        let name = f
            .flatpaks
            .get(&id)
            .filter(|n| !n.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| id.rsplit('.').next().unwrap_or(&id).to_owned());
        rows.insert(
            word.clone(),
            App {
                word,
                id: id.clone(),
                name,
                about: String::new(),
                source: Source::Flathub,
                state: st,
                installed,
                packages: vec![id.clone()],
                icon: installed.then_some(id),
            },
        );
    }

    let mut out: Vec<App> = rows.into_values().collect();
    out.sort_by_key(|a| (a.source, a.name.to_lowercase(), a.word.clone()));
    out
}

// --- This computer -------------------------------------------------------------------------

/// What this computer has: the lists, what's installed, and the apps' names and icons.
pub fn read(paths: &Paths) -> Facts {
    let lists = Lists::read(paths);
    let by_hand: BTreeSet<String> = crate::check::by_hand(paths).into_iter().collect();
    let removed = lists.removed();
    let removed_pkgs = removed
        .iter()
        .filter_map(|w| w.strip_prefix("pkg:"))
        .map(str::to_owned);
    let mut candidates: BTreeSet<String> = lines(&lists.ubuntu)
        .map(|l| l.id.to_owned())
        .chain(removed_pkgs.clone())
        .chain(by_hand.iter().cloned())
        .collect();
    candidates.extend(
        apps::APP_PARTS
            .iter()
            .flat_map(|(_, p)| p.iter().map(|s| (*s).to_owned())),
    );
    let packages: BTreeSet<String> = candidates
        .into_iter()
        .filter(|p| apps::installed(p))
        .collect();
    let unsure: Vec<String> = by_hand
        .iter()
        .filter(|p| !lists.knows_package(p))
        .cloned()
        .chain(removed_pkgs)
        .collect();
    let ubuntus = crate::check::ubuntus_own(&unsure);
    let flatpaks = installed_flatpaks();
    let desktop = desktop_files();
    Facts {
        lists,
        packages,
        by_hand,
        ubuntus,
        flatpaks,
        desktop,
    }
}

/// The Flatpak apps installed: ID → name.
fn installed_flatpaks() -> BTreeMap<String, String> {
    crate::step::output("flatpak", &["list", "--app", "--columns=application,name"])
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let (id, name) = l.split_once('\t').unwrap_or((l, ""));
            let id = id.trim();
            (!id.is_empty()).then(|| (id.to_owned(), name.trim().to_owned()))
        })
        .collect()
}

/// The apps' names and icons, from the .desktop files the packages put in
/// /usr/share/applications: package → (name, icon). For a package with more than one, the
/// one named after it, else the first.
fn desktop_files() -> BTreeMap<String, (String, Option<String>)> {
    let owners = crate::step::output("dpkg-query", &["-S", "/usr/share/applications/*.desktop"])
        .unwrap_or_default();
    let mut out: BTreeMap<String, (String, Option<String>, bool)> = BTreeMap::new();
    for (packages, path) in owners.lines().filter_map(|l| l.split_once(": ")) {
        let Some(entry) = std::fs::read_to_string(path)
            .ok()
            .and_then(|t| desktop_entry(&t))
        else {
            continue;
        };
        let stem = Path::new(path)
            .file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        for p in packages
            .split(", ")
            .map(|p| p.split(':').next().unwrap_or(p))
        {
            let named = stem.contains(p);
            let better = out.get(p).is_none_or(|old| named && !old.2);
            if better {
                out.insert(p.to_owned(), (entry.0.clone(), entry.1.clone(), named));
            }
        }
    }
    out.into_iter().map(|(p, (n, i, _))| (p, (n, i))).collect()
}

/// A .desktop file's name and icon, from its [Desktop Entry]; None for one that isn't
/// shown (NoDisplay, Hidden) or isn't an app.
pub fn desktop_entry(text: &str) -> Option<(String, Option<String>)> {
    let mut in_entry = false;
    let (mut name, mut icon) = (None, None);
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let v = v.trim();
        match k.trim() {
            "Name" if name.is_none() && !v.is_empty() => name = Some(v.to_owned()),
            "Icon" if icon.is_none() && !v.is_empty() => icon = Some(v.to_owned()),
            "NoDisplay" | "Hidden" if v == "true" => return None,
            "Type" if v != "Application" => return None,
            _ => {}
        }
    }
    name.map(|n| (n, icon))
}

/// The apps removed on purpose that this computer still has: their words, and what to
/// remove (apt packages, Flatpak apps).
pub fn removed_here(paths: &Paths) -> (Vec<String>, Vec<String>, Vec<String>) {
    let removed = Lists::read(paths).removed();
    if removed.is_empty() {
        return Default::default();
    }
    let flatpaks = crate::step::flatpak_apps();
    let (mut words, mut debs, mut paks) = (vec![], vec![], vec![]);
    for w in removed {
        if let Some(p) = w.strip_prefix("pkg:") {
            if apps::installed(p) {
                debs.push(p.to_owned());
                words.push(w);
            }
        } else if let Some(id) = w.strip_prefix("flatpak:") {
            if flatpaks.iter().any(|f| f == id) {
                paks.push(id.to_owned());
                words.push(w);
            }
        } else if let Some((_, parts)) = apps::APP_PARTS.iter().find(|(c, _)| *c == w) {
            let here: Vec<&str> = parts
                .iter()
                .copied()
                .filter(|p| apps::installed(p))
                .collect();
            if !here.is_empty() {
                debs.extend(here.iter().map(|p| (*p).to_owned()));
                words.push(w);
            }
        }
    }
    (words, debs, paks)
}

/// What removing these packages would remove, as apt works it out (they and whatever needs
/// them), by name.
pub fn removal_preview(packages: &[String]) -> Result<Vec<String>, String> {
    let out = Command::new("apt-get")
        .args(["-s", "remove"])
        .args(packages)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("couldn't ask apt: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(err
            .lines()
            .last()
            .unwrap_or("apt-get -s remove failed")
            .to_owned());
    }
    Ok(removals(&String::from_utf8_lossy(&out.stdout)))
}

/// The packages in `apt-get -s remove`'s "Remv <name> [<version>]" lines.
pub fn removals(simulated: &str) -> Vec<String> {
    simulated
        .lines()
        .filter_map(|l| l.strip_prefix("Remv "))
        .filter_map(|l| l.split_whitespace().next())
        .map(str::to_owned)
        .collect()
}

/// Removes the app from this computer: its packages through the root helper, or the
/// Flatpak app (its data in ~/.var/app stays).
pub fn uninstall(app: &App, ui: &dyn Ui, root: &Root) -> Result<(), String> {
    if app.source == Source::Flathub {
        return flatpak(&["uninstall", "-y", "--noninteractive", &app.id]);
    }
    let op = Op::AptGet {
        action: AptAction::Remove,
        packages: app.packages.clone(),
    };
    op.check()?;
    if root.run(ui, op) {
        Ok(())
    } else {
        Err(format!("couldn't remove {}", app.packages.join(" ")))
    }
}

/// Installs a Flatpak app from Flathub. (The other apps install through dot apps.)
pub fn install_flatpak(id: &str) -> Result<(), String> {
    flatpak(&["install", "-y", "--noninteractive", "flathub", id])
}

fn flatpak(args: &[&str]) -> Result<(), String> {
    let out = Command::new("flatpak")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("couldn't run flatpak: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    Err(err
        .lines()
        .rfind(|l| !l.trim().is_empty())
        .unwrap_or("flatpak failed")
        .trim()
        .to_owned())
}

/// The setup jobs besides the apps (the NVIDIA driver, the firewall…), as dot apps checks
/// them: (choice, name, verb, status: None when not chosen here, notes).
pub fn jobs(paths: &Paths) -> Vec<(&'static str, String, &'static str, Option<apps::Status>)> {
    let choices = Choices::load(&paths.choices_file());
    let ui = crate::ui::Recorder::default();
    let ctx = crate::step::Ctx {
        paths,
        choices: &choices,
        ui: &ui,
        dry_run: true,
    };
    let root = Root::new(true);
    let Ok(tmp) = tempfile::tempdir() else {
        return vec![];
    };
    let a = apps::Apps::new(&ctx, &root, tmp.path().into());
    apps::entries()
        .iter()
        .filter(|e| !e.choice.starts_with("app:") && !e.choice.starts_with("pkg:"))
        .map(|e| {
            let chosen = apps::entry_chosen(&choices, e.choice);
            let status = chosen.then(|| a.check(e).0);
            (e.choice, e.name.to_owned(), e.verb, status)
        })
        .collect()
}

#[cfg(test)]
mod tests;
