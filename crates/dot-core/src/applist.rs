//! The window's Apps page: every app the dotfiles know of, and the ones you installed that
//! they don't, each with where it comes from and where it stands on this computer, and what
//! its two buttons, Install and Uninstall, change. Each computer's apps change only when you
//! press one there.
//!
//! Where an app's place is written down:
//! - setup/apt-packages.txt (Ubuntu apps) and setup/flatpaks.txt (Flathub): saved, for every
//!   computer. A line "-name" keeps one off new computers on purpose (it stays where it is).
//! - The apps from their makers are dot apps' own ([`apps::APP_PARTS`]): saved by being there.
//! - ~/.config/dotfiles/choices, this computer's own: a line "-pkg:vlc" means it was
//!   uninstalled here (dot install, dot apps and dot check leave it off this computer. It
//!   stays saved, so new computers still get it).
//!
//! [`list`] and [`plan`] only read and write text, so they're tested on made-up computers.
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

const UBUNTU: &str = "apt-packages.txt";
const FLATPAKS: &str = "flatpaks.txt";

/// The files that say where each app stands, as text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lists {
    pub ubuntu: String,
    pub flatpaks: String,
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
        if self.choices != before.choices
            && let Some(text) = &self.choices
        {
            put(&paths.choices_file(), text)?;
        }
        Ok(())
    }

    /// What this computer takes, from its choices file alone.
    pub fn choices(&self) -> Choices {
        Choices::from("", "", self.choices.clone())
    }
}

/// An entry of a list: its ID, whether it's a "-id" line, and its comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line<'a> {
    pub id: &'a str,
    pub off: bool,
    pub comment: &'a str,
}

/// What kind of app a list's comment says it is: the words after its name and a comma,
/// without anything in brackets, starting with a capital ("Backups, backs up your files" →
/// "Backs up your files"). Empty when the comment is just a name.
pub fn comment_kind(comment: &str) -> String {
    let Some((_, rest)) = comment.split_once(',') else {
        return String::new();
    };
    let mut out = String::new();
    let mut depth = 0;
    for c in rest.chars() {
        match c {
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = out.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Whether Save can add an app that's only on this computer to the saved lists: one from
/// Ubuntu's repositories (setup/apt-packages.txt) or Flathub (setup/flatpaks.txt). A
/// maker's app is saved by being dot apps' own. A snap or a package from a source you
/// added can't be got on a new computer.
pub fn can_save(app: &App) -> bool {
    app.state == State::OnlyHere
        && matches!(app.source, Source::Ubuntu | Source::Flathub)
        && !app.elsewhere
}

/// The lists with the app saved: its "-id" line (kept off new computers) becomes "id", or
/// a line "id  # Name" goes at the end of its list. None when it can't be saved
/// ([`can_save`]).
pub fn saved(lists: &Lists, app: &App) -> Option<Lists> {
    if !can_save(app) {
        return None;
    }
    let mut l = lists.clone();
    let text = match app.source {
        Source::Ubuntu => &mut l.ubuntu,
        _ => &mut l.flatpaks,
    };
    *text = with_saved_line(text, &app.id, &app.name);
    Some(l)
}

fn with_saved_line(text: &str, id: &str, name: &str) -> String {
    let mut found = false;
    let mut out: Vec<String> = text
        .lines()
        .map(|line| match entry_of(line) {
            Some(e) if e.id == id && e.off => {
                found = true;
                // Without its "-", and a space after the ID, so its comment stays in line
                // with the others.
                let at = line.find('-').unwrap_or(0);
                let rest = &line[at + 1 + id.len()..];
                let pad = if rest.starts_with([' ', '\t']) {
                    " "
                } else {
                    ""
                };
                format!("{}{id}{pad}{rest}", &line[..at])
            }
            Some(e) if e.id == id => {
                found = true;
                line.to_owned()
            }
            _ => line.to_owned(),
        })
        .collect();
    if !found {
        out.push(if name == id {
            id.to_owned()
        } else {
            format!("{id:<30} # {name}")
        });
    }
    let mut text = out.join("\n");
    text.push('\n');
    text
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

/// Uninstalled here, so this computer leaves it off: a "-word" line in its choices file.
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

/// setup/gnome-extensions.txt after a GNOME extension is switched on or off on the Add-ons
/// page, for every computer: off makes its line "-uuid" (dot install downloads it but leaves
/// it off, and Health doesn't ask for it), on takes the "-" away. Its comment stays in line.
pub fn extensions_after_switch(text: &str, uuid: &str, on: bool) -> String {
    if on {
        return with_saved_line(text, uuid, uuid);
    }
    let mut found = false;
    let mut out: Vec<String> = text
        .lines()
        .map(|line| match entry_of(line) {
            Some(e) if e.id == uuid && !e.off => {
                found = true;
                // A "-" in front, and a space less after the ID when there's room, so its
                // comment stays in line with the others.
                let at = line.find(uuid).unwrap_or(0);
                let rest = &line[at + uuid.len()..];
                let rest = rest
                    .strip_prefix("  ")
                    .map_or(rest.to_owned(), |r| format!(" {r}"));
                format!("{}-{uuid}{rest}", &line[..at])
            }
            Some(e) if e.id == uuid => {
                found = true;
                line.to_owned()
            }
            _ => line.to_owned(),
        })
        .collect();
    if !found {
        out.push(format!("-{uuid}"));
    }
    let mut text = out.join("\n");
    text.push('\n');
    text
}

/// Switches a saved GNOME extension on or off here (gnome-extensions), and in
/// setup/gnome-extensions.txt, so every computer follows once it's saved to GitHub
/// ([`extensions_after_switch`]).
pub fn switch_extension(paths: &Paths, uuid: &str, on: bool) -> Result<(), String> {
    let verb = if on { "enable" } else { "disable" };
    let out = Command::new("gnome-extensions")
        .args([verb, uuid])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("gnome-extensions {verb}: {e}"))?;
    if !out.status.success() {
        let said = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(if said.is_empty() {
            format!("gnome-extensions {verb} {uuid} didn't work")
        } else {
            said
        });
    }
    save_switch(&paths.setup().join("gnome-extensions.txt"), uuid, on)
}

/// Writes a switch into the list. One at a time: two flipped quickly run side by side, and
/// each would write the list without the other's change.
fn save_switch(file: &Path, uuid: &str, on: bool) -> Result<(), String> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let before = std::fs::read_to_string(file)
        .map_err(|e| format!("couldn't read {}: {e}", file.display()))?;
    let after = extensions_after_switch(&before, uuid, on);
    if after != before {
        std::fs::write(file, after)
            .map_err(|e| format!("couldn't write {}: {e}", file.display()))?;
    }
    Ok(())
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
    /// Ubuntu's repositories, which package and ship them (their own developers write them):
    /// setup/apt-packages.txt.
    Ubuntu,
    /// Flathub: setup/flatpaks.txt.
    Flathub,
    /// The Snap Store: snaps you installed yourself (Ubuntu's own aren't listed). No list
    /// holds them.
    Snap,
    /// Installed from a PPA or a downloaded .deb: no list can hold it.
    Other,
    /// A container from its maker's image, which dot apps starts in Docker
    /// ([`apps::IN_DOCKER`]): saved by being dot apps' own.
    Docker,
}

impl Source {
    pub const ALL: [Source; 6] = [
        Source::Maker,
        Source::Docker,
        Source::Ubuntu,
        Source::Flathub,
        Source::Snap,
        Source::Other,
    ];

    /// How the choices name its apps: "app:", "pkg:", "flatpak:".
    pub fn prefix(self) -> &'static str {
        match self {
            Source::Maker | Source::Docker => "app:",
            Source::Ubuntu | Source::Other => "pkg:",
            Source::Flathub => "flatpak:",
            Source::Snap => "snap:",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Source::Maker => "From their makers",
            Source::Ubuntu => "From Ubuntu's repositories",
            Source::Flathub => "From Flathub",
            Source::Snap => "From the Snap Store",
            Source::Other => "From elsewhere",
            Source::Docker => "In Docker",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Source::Maker => "Each from its maker's own update source, checked before it's added",
            Source::Ubuntu => {
                "Packaged and shipped by Ubuntu (each app's own developers write it): setup/apt-packages.txt"
            }
            Source::Flathub => "Flatpak apps: setup/flatpaks.txt",
            Source::Snap => {
                "Snaps you installed yourself (Ubuntu's own aren't listed): a new computer doesn't get these"
            }
            Source::Other => {
                "From a PPA or a downloaded .deb: a new computer can't get these from a list"
            }
            Source::Docker => {
                "Containers from their makers' images, which dot apps starts. Docker keeps them running"
            }
        }
    }
}

/// Which page lists it: Apps, or Add-ons (what has no window of its own).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shelf {
    Apps,
    AddOns,
}

/// What it's for: its heading when the page lists by category. The last two are add-ons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Category {
    Ai,
    Development,
    Games,
    Internet,
    Media,
    Office,
    System,
    /// Storyteller and what it runs on: Docker, Docker Compose and Docker's NVIDIA support
    /// ([`STORYTELLER_GROUP`]).
    Storyteller,
    Other,
    /// No window and no command: codecs, fonts, sounds, wallpapers, plugins.
    Codecs,
    /// No window, but a command.
    Tools,
}

impl Category {
    /// The apps' categories, in the page's order.
    pub const APPS: [Category; 9] = [
        Category::Ai,
        Category::Development,
        Category::Games,
        Category::Internet,
        Category::Media,
        Category::Office,
        Category::System,
        Category::Storyteller,
        Category::Other,
    ];
    /// The add-ons' (the GNOME extensions come after them).
    pub const ADD_ONS: [Category; 2] = [Category::Codecs, Category::Tools];

    pub fn title(self) -> &'static str {
        match self {
            Category::Ai => "AI",
            Category::Development => "Development",
            Category::Games => "Games",
            Category::Internet => "Internet",
            Category::Media => "Media",
            Category::Office => "Office and Notes",
            Category::System => "System",
            Category::Storyteller => "Storyteller",
            Category::Other => "Other",
            Category::Codecs => "Codecs, Fonts and Sounds",
            Category::Tools => "Command-Line Tools",
        }
    }

    pub fn shelf(self) -> Shelf {
        match self {
            Category::Codecs | Category::Tools => Shelf::AddOns,
            _ => Shelf::Apps,
        }
    }

    /// Its word in the remembered list (~/.cache/dotfiles/app-categories).
    pub fn word(self) -> &'static str {
        match self {
            Category::Ai => "ai",
            Category::Development => "development",
            Category::Games => "games",
            Category::Internet => "internet",
            Category::Media => "media",
            Category::Office => "office",
            Category::System => "system",
            Category::Storyteller => "storyteller",
            Category::Other => "other",
            Category::Codecs => "codecs",
            Category::Tools => "tools",
        }
    }

    pub fn from_word(word: &str) -> Option<Category> {
        Category::APPS
            .into_iter()
            .chain(Category::ADD_ONS)
            .find(|c| c.word() == word)
    }
}

/// The makers' apps' categories: dot apps knows them (some have no launcher to say).
pub const MAKER_CATEGORIES: &[(&str, Category)] = &[
    ("app:chrome", Category::Internet),
    ("app:brave-origin", Category::Internet),
    ("app:code", Category::Development),
    ("app:claude", Category::Ai),
    ("app:claude-code", Category::Development),
    ("app:chatgpt", Category::Ai),
    ("app:protonvpn", Category::Internet),
    ("app:obs", Category::Media),
    ("app:onlyoffice", Category::Office),
    ("app:steam", Category::Games),
];

/// The words of Storyteller and what it runs on, shown together on the Apps page:
/// Storyteller, Docker, Docker Compose, and the NVIDIA Container Toolkit (its row's word is
/// its choice, "nvidia").
pub const STORYTELLER_GROUP: &[&str] = &[
    "app:storyteller",
    "pkg:docker.io",
    "pkg:docker-compose-v2",
    TOOLKIT,
];

/// The NVIDIA Container Toolkit's row: its word is the choice that sets it up, which also
/// sets up the NVIDIA driver, so the row has Install but never Uninstall.
pub const TOOLKIT: &str = "nvidia";
/// Its package.
pub const TOOLKIT_PACKAGE: &str = "nvidia-container-toolkit";

/// A launcher's Categories (freedesktop's names) as one of the page's: the first that
/// matches, in this order, so Boxes (System;Development) is Development.
pub fn from_desktop(categories: &[String]) -> Category {
    let has = |names: &[&str]| categories.iter().any(|c| names.contains(&c.as_str()));
    if has(&["Game"]) {
        Category::Games
    } else if has(&["Development", "IDE"]) {
        Category::Development
    } else if has(&["AudioVideo", "Audio", "Video", "Graphics", "Photography"]) {
        Category::Media
    } else if has(&["Network", "WebBrowser", "Email", "Chat", "InstantMessaging"]) {
        Category::Internet
    } else if has(&["Office", "Calendar", "Education", "TextEditor", "Viewer"]) {
        Category::Office
    } else if has(&["System", "Settings", "Utility", "FileTools", "Archiving"]) {
        Category::System
    } else {
        Category::Other
    }
}

/// A Debian section's guess, for a package that isn't installed and was never seen here:
/// apt says nothing of its launcher or commands then.
pub fn from_section(section: &str) -> Category {
    match section.rsplit('/').next().unwrap_or(section) {
        "fonts" | "sound" | "metapackages" => Category::Codecs,
        "libs" | "admin" => Category::Tools,
        "games" => Category::Games,
        "devel" | "vcs" => Category::Development,
        "video" | "graphics" => Category::Media,
        "net" | "web" | "mail" => Category::Internet,
        "editors" | "text" | "doc" => Category::Office,
        "gnome" | "utils" | "x11" => Category::System,
        _ => Category::Other,
    }
}

/// An app's category. A maker's app: dot apps' own list. Installed: from its launcher, or
/// with none it's an add-on (a command-line tool when it has a command). Not installed: as
/// it was when it was here (remembered), else a guess from its Debian section.
pub fn category_of(a: &App, f: &Facts) -> Category {
    if STORYTELLER_GROUP.contains(&a.word.as_str()) {
        return Category::Storyteller;
    }
    if let Some((_, c)) = MAKER_CATEGORIES.iter().find(|(w, _)| *w == a.word) {
        return *c;
    }
    let launcher = f.categories.get(&a.word).map(|c| from_desktop(c));
    let remembered = f.remembered.get(&a.word).copied();
    match a.source {
        Source::Ubuntu | Source::Other if a.installed => {
            if f.desktop.contains_key(&a.id) {
                launcher.unwrap_or(Category::Other)
            } else if f.commands.contains(&a.id) {
                Category::Tools
            } else {
                Category::Codecs
            }
        }
        _ if a.installed => launcher.or(remembered).unwrap_or(Category::Other),
        _ => remembered
            .or_else(|| f.sections.get(&a.id).map(|s| from_section(s)))
            .unwrap_or(Category::Other),
    }
}

/// Where an app stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum State {
    /// Saved, and on this computer.
    Installed,
    /// Saved, and not on this computer yet.
    Missing,
    /// Saved, but uninstalled on this computer (new computers still get it).
    UninstalledHere,
    /// On this computer, but not saved (or kept off new computers with "-name"): it stays
    /// that way.
    OnlyHere,
}

impl State {
    pub fn text(self) -> &'static str {
        match self {
            State::Installed => "Installed",
            State::Missing => "Not installed",
            State::UninstalledHere => "Uninstalled here",
            State::OnlyHere => "Only on this computer",
        }
    }

    /// Something to do about it here: a saved app that isn't installed yet.
    pub fn wants_attention(self) -> bool {
        self == State::Missing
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
    /// What kind of app it is, from its launcher: "Web browser", "Media player". Empty
    /// when it doesn't say, or isn't here.
    pub kind: String,
    pub source: Source,
    pub state: State,
    pub installed: bool,
    /// What removing it removes: its packages (the installed ones), or the Flatpak app.
    pub packages: Vec<String>,
    /// Its icon's name, from its .desktop file (a Flatpak's is its ID).
    pub icon: Option<String>,
    /// Ubuntu's desktop needs it: uninstalling it would take the desktop with it, so it has
    /// no Uninstall.
    pub desktop_needs: bool,
    /// What it's for, which also says its page ([`Category::shelf`]).
    pub category: Category,
    /// A Flatpak installed from somewhere other than Flathub (another remote, or a bundle):
    /// flatpaks.txt can't get it again, so it can't be saved.
    pub elsewhere: bool,
}

/// What a button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    /// Install it on this computer.
    Install,
    /// Uninstall it from this computer (it stays saved, if it is).
    Uninstall,
}

impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Action::Install => "Install",
            Action::Uninstall => "Uninstall…",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Action::Install => "Install it on this computer",
            Action::Uninstall => "Uninstall it from this computer (it asks first)",
        }
    }
}

/// What the button offers for an app: Install when it isn't here, Uninstall when it is,
/// and nothing for one Ubuntu's desktop needs.
pub fn actions(app: &App) -> Vec<Action> {
    if !app.installed {
        vec![Action::Install]
    } else if app.desktop_needs || app.word == TOOLKIT {
        vec![]
    } else {
        vec![Action::Uninstall]
    }
}

/// A change to this computer's choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Uninstalled here: left off this computer, so nothing puts it back.
    LeaveOffHere,
    /// Installed here: taken again.
    ChooseHere,
}

/// What a button does: the changes to the choices, and whether it installs or uninstalls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub changes: Vec<Change>,
    pub install: bool,
    pub uninstall: bool,
}

/// The plan for an action. Only this computer changes: a saved app stays saved.
pub fn plan(app: &App, action: Action) -> Plan {
    match action {
        Action::Install => Plan {
            changes: vec![Change::ChooseHere],
            install: true,
            uninstall: false,
        },
        Action::Uninstall => Plan {
            // Saved: left off this computer, so dot apps doesn't put it back. Only here: it
            // just goes.
            changes: if app.state == State::Installed {
                vec![Change::LeaveOffHere]
            } else {
                vec![]
            },
            install: false,
            uninstall: true,
        },
    }
}

/// The other saved apps that go when `app` is uninstalled (`goes` as [`removal_preview`] gives
/// it): left off this computer with it, or dot apps would put them back, and `app` with them
/// (Software's Flathub plugin needs Software). Not the NVIDIA toolkit: its choice is the
/// graphics driver's too.
pub fn goes_along<'a>(apps: &'a [App], app: &App, goes: &[String]) -> Vec<&'a App> {
    let going = |p: &String| {
        goes.iter()
            .any(|g| g == p || g.split(':').next() == Some(p.as_str()))
    };
    apps.iter()
        .filter(|a| {
            a.word != app.word
                && a.word != TOOLKIT
                && a.state == State::Installed
                && !matches!(a.source, Source::Flathub | Source::Snap | Source::Docker)
                && a.packages.iter().any(going)
        })
        .collect()
}

/// The lists after a change for this app.
pub fn edited(lists: &Lists, app: &App, change: Change) -> Lists {
    let mut l = lists.clone();
    l.choices = match change {
        Change::LeaveOffHere => left_off_here(l.choices.as_deref(), &app.word),
        Change::ChooseHere => chosen_here(l.choices.as_deref(), &app.word),
    };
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
    /// Docker's containers' names (running or not).
    pub containers: BTreeSet<String>,
    /// This computer has an NVIDIA card: Storyteller and Docker's NVIDIA support can run.
    pub nvidia: bool,
    /// Which of the packages Ubuntu's own archive has.
    pub ubuntus: BTreeSet<String>,
    /// The Flatpak apps installed: ID → name.
    pub flatpaks: BTreeMap<String, String>,
    /// The installed ones from somewhere other than Flathub (another remote, or a bundle):
    /// a new computer can't get them from flatpaks.txt.
    pub flatpaks_elsewhere: BTreeSet<String>,
    /// From the .desktop files: package → (name, icon).
    pub desktop: BTreeMap<String, (String, Option<String>)>,
    /// The installed packages Ubuntu's desktop can't do without ([`DESKTOP`] and what they
    /// need).
    pub desktop_needs: BTreeSet<String>,
    /// The snaps you installed yourself: name → (its app's name, icon).
    pub snaps: BTreeMap<String, (String, Option<String>)>,
    /// Their launchers' Categories, by the app's word ("pkg:vlc", "flatpak:…", "snap:…").
    pub categories: BTreeMap<String, Vec<String>>,
    /// What kind of app each launcher says it is ([`desktop_kind`]), by the app's word.
    pub kinds: BTreeMap<String, String>,
    /// The installed packages without a launcher that have a command (/usr/bin…).
    pub commands: BTreeSet<String>,
    /// Each app's category when it was last here: word → category.
    pub remembered: BTreeMap<String, Category>,
    /// The Debian sections of saved packages that aren't installed and were never seen here.
    pub sections: BTreeMap<String, String>,
}

/// Every app, by where it comes from and then by name.
pub fn list(f: &Facts) -> Vec<App> {
    let choices = f.lists.choices();
    let state = |word: &str, saved: bool, installed: bool| -> Option<State> {
        if saved {
            Some(if installed {
                State::Installed
            } else if choices.chosen(word) {
                State::Missing
            } else {
                State::UninstalledHere
            })
        } else {
            installed.then_some(State::OnlyHere)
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
        let Some(st) = state(choice, true, installed) else {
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
                kind: String::new(),
                source: Source::Maker,
                state: st,
                installed,
                desktop_needs: here.iter().any(|p| f.desktop_needs.contains(p)),
                category: Category::Other,
                elsewhere: false,
                packages: if installed {
                    here
                } else {
                    parts.iter().map(|p| (*p).to_owned()).collect()
                },
                icon,
            },
        );
    }

    // In Docker: dot apps' own, on computers with an NVIDIA card (or where it's here).
    for word in apps::IN_DOCKER {
        let id = word.trim_start_matches("app:");
        let installed = f.containers.contains(id);
        if !f.nvidia && !installed {
            continue;
        }
        let Some(st) = state(word, true, installed) else {
            continue;
        };
        rows.insert(
            (*word).to_owned(),
            App {
                word: (*word).to_owned(),
                id: id.to_owned(),
                name: names.get(word).copied().unwrap_or(word).to_owned(),
                about: String::new(),
                kind: String::new(),
                source: Source::Docker,
                state: st,
                installed,
                desktop_needs: false,
                category: Category::Other,
                elsewhere: false,
                packages: Vec::new(),
                icon: None,
            },
        );
    }
    // Docker's NVIDIA support, which Storyteller runs on: with Docker, on an NVIDIA computer.
    let toolkit = f.packages.contains(TOOLKIT_PACKAGE);
    let docker = f.packages.contains("docker.io") || words(&f.lists.ubuntu).contains("docker.io");
    let shown = toolkit || (f.nvidia && docker);
    if let Some(st) = state(TOOLKIT, true, toolkit).filter(|_| shown) {
        rows.insert(
            TOOLKIT.to_owned(),
            App {
                word: TOOLKIT.to_owned(),
                id: TOOLKIT_PACKAGE.to_owned(),
                name: "NVIDIA Container Toolkit".into(),
                about: String::new(),
                kind: String::new(),
                source: Source::Maker,
                state: st,
                installed: toolkit,
                desktop_needs: false,
                category: Category::Other,
                elsewhere: false,
                packages: vec![TOOLKIT_PACKAGE.to_owned()],
                icon: None,
            },
        );
    }

    // Ubuntu's: the list, and the ones you installed yourself.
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
    for (id, (saved, _, comment)) in ubuntu {
        if maker_parts.contains(id.as_str()) {
            continue; // its maker's app has a row
        }
        let word = format!("pkg:{id}");
        let installed = f.packages.contains(&id);
        // One you installed yourself shows only while apt says it's there.
        let Some(st) = state(&word, saved, installed) else {
            continue;
        };
        // A "-name" line doesn't say it's Ubuntu's: a downloaded .deb can have one.
        let source = if saved || f.ubuntus.contains(&id) {
            Source::Ubuntu
        } else {
            Source::Other
        };
        // Its launcher's name. Without one (a font, a command), the package's own.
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
                kind: String::new(),
                source,
                state: st,
                installed,
                desktop_needs: installed && f.desktop_needs.contains(&id),
                packages: vec![id],
                icon,
                category: Category::Other,
                elsewhere: false,
            },
        );
    }

    // Flathub's.
    // (id → saved, kept off, comment)
    let mut flathub: BTreeMap<String, (bool, bool, String)> = BTreeMap::new();
    for l in lines(&f.lists.flatpaks) {
        let e = flathub.entry(l.id.to_owned()).or_default();
        if l.off {
            e.1 = true;
        } else {
            e.0 = true;
        }
        if e.2.is_empty() {
            e.2 = l.comment.to_owned();
        }
    }
    for id in f.flatpaks.keys() {
        flathub.entry(id.clone()).or_default();
    }
    for (id, (saved, _, comment)) in flathub {
        let word = format!("flatpak:{id}");
        let installed = f.flatpaks.contains_key(&id);
        let elsewhere = f.flatpaks_elsewhere.contains(&id);
        let Some(st) = state(&word, saved, installed) else {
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
                about: comment,
                kind: String::new(),
                source: Source::Flathub,
                state: st,
                installed,
                packages: vec![id.clone()],
                icon: installed.then_some(id),
                desktop_needs: false,
                category: Category::Other,
                elsewhere,
            },
        );
    }

    // The Snap Store's: on this computer only.
    for (id, (name, icon)) in &f.snaps {
        let word = format!("snap:{id}");
        rows.insert(
            word.clone(),
            App {
                word,
                id: id.clone(),
                name: name.clone(),
                about: String::new(),
                kind: String::new(),
                source: Source::Snap,
                state: State::OnlyHere,
                installed: true,
                packages: vec![id.clone()],
                icon: icon.clone(),
                desktop_needs: false,
                category: Category::Other,
                elsewhere: false,
            },
        );
    }

    let mut out: Vec<App> = rows.into_values().collect();
    for a in &mut out {
        a.category = category_of(a, f);
        // A maker's app: its packages' launchers.
        a.kind = std::iter::once(a.word.clone())
            .chain(a.packages.iter().map(|p| format!("pkg:{p}")))
            .find_map(|w| f.kinds.get(&w))
            .cloned()
            .unwrap_or_default();
        // An app whose launcher doesn't say: dot apps' own word for a maker's app, else the
        // list's comment after the name ("Backups, backs up your files").
        if a.kind.is_empty() && a.category.shelf() == Shelf::Apps {
            a.kind = apps::APP_KINDS
                .iter()
                .find(|(w, _)| *w == a.word)
                .map(|(_, k)| (*k).to_owned())
                .unwrap_or_else(|| comment_kind(&a.about));
        }
    }
    out.sort_by_key(|a| (a.source, a.name.to_lowercase(), a.word.clone()));
    out
}

// --- This computer -------------------------------------------------------------------------

/// What this computer has: the lists, what's installed, and the apps' names and icons.
pub fn read(paths: &Paths) -> Facts {
    // The slow questions (each one a program that reads apt's or dpkg's whole database)
    // don't need each other's answers: asked at once, the page fills in sooner.
    let (by_hand, launchers, desktop_needs, (flatpaks, flatpaks_elsewhere), containers) =
        std::thread::scope(|scope| {
            let launchers = scope.spawn(|| {
                let mut kinds = BTreeMap::new();
                let (desktop, categories) = desktop_files(&mut kinds);
                (desktop, categories, kinds)
            });
            let desktop_needs = scope.spawn(desktop_needs);
            let flatpaks = scope.spawn(installed_flatpaks);
            let containers = scope.spawn(crate::storyteller::container_names);
            let by_hand: BTreeSet<String> = crate::check::by_hand(paths).into_iter().collect();
            (
                by_hand,
                launchers.join().unwrap_or_default(),
                desktop_needs.join().unwrap_or_default(),
                flatpaks.join().unwrap_or_default(),
                containers.join().unwrap_or_default(),
            )
        });
    let (desktop, mut categories, mut kinds) = launchers;
    let lists = Lists::read(paths);
    let mut candidates: BTreeSet<String> = lines(&lists.ubuntu)
        .map(|l| l.id.to_owned())
        .chain(by_hand.iter().cloned())
        .collect();
    candidates.extend(
        apps::APP_PARTS
            .iter()
            .flat_map(|(_, p)| p.iter().map(|s| (*s).to_owned())),
    );
    candidates.insert(TOOLKIT_PACKAGE.to_owned());
    let packages: BTreeSet<String> = candidates
        .into_iter()
        .filter(|p| apps::installed(p))
        .collect();
    // Ubuntu's archive is asked about every installed package that isn't saved: the ones
    // you installed yourself, and those with a "-name" line (a downloaded .deb can have one).
    let saved = words(&lists.ubuntu);
    let unsure: Vec<String> = lines(&lists.ubuntu)
        .filter(|l| l.off)
        .map(|l| l.id.to_owned())
        .filter(|p| packages.contains(p))
        .chain(by_hand.iter().cloned())
        .filter(|p| !saved.contains(p))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let ubuntus = crate::check::ubuntus_own(&unsure);
    let snaps = installed_snaps(&mut categories, &mut kinds);
    for id in flatpaks.keys() {
        if let Some(text) = flatpak_launcher(&paths.home, id) {
            let word = format!("flatpak:{id}");
            categories.insert(word.clone(), desktop_categories(&text));
            if let Some(k) = desktop_kind(&text) {
                kinds.insert(word, k);
            }
        }
    }
    // A command-line tool or not: only the installed packages with no launcher matter.
    let commands = packages
        .iter()
        .filter(|p| !desktop.contains_key(*p))
        .filter(|p| has_command(&dpkg_list(p)))
        .cloned()
        .collect();
    let remembered =
        remembered(&std::fs::read_to_string(remembered_file(paths)).unwrap_or_default());
    // Apt's section, only for a saved package that isn't here and was never seen here.
    let unknown: Vec<String> = lines(&lists.ubuntu)
        .map(|l| l.id.to_owned())
        .filter(|id| !packages.contains(id) && !remembered.contains_key(&format!("pkg:{id}")))
        .collect();
    let sections = if unknown.is_empty() {
        BTreeMap::new()
    } else {
        let mut args = vec!["show", "--no-all-versions"];
        args.extend(unknown.iter().map(String::as_str));
        sections_from(&crate::step::output("apt-cache", &args).unwrap_or_default())
    };
    let mut f = Facts {
        lists,
        packages,
        by_hand,
        containers,
        nvidia: apps::has_nvidia(),
        ubuntus,
        flatpaks,
        flatpaks_elsewhere,
        desktop,
        desktop_needs,
        snaps,
        categories,
        kinds,
        commands,
        remembered,
        sections,
    };
    remember(paths, &mut f);
    f
}

/// Where each app's category is remembered, for when it isn't installed: ~/.cache/dotfiles.
fn remembered_file(paths: &Paths) -> std::path::PathBuf {
    paths.home.join(".cache/dotfiles/app-categories")
}

/// Remembers the installed apps' categories, so an app keeps its place (on Apps or Add-ons)
/// after it's uninstalled. A cache: if it can't be written, apt's section guesses instead.
fn remember(paths: &Paths, f: &mut Facts) {
    let mut now = f.remembered.clone();
    for a in list(f).iter().filter(|a| a.installed) {
        now.insert(a.word.clone(), a.category);
    }
    if now == f.remembered {
        return;
    }
    let file = remembered_file(paths);
    let text = remembered_text(&now);
    let written = file
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&file, text));
    if written.is_ok() {
        f.remembered = now;
    }
}

/// The remembered list's lines: "<word> <category>".
pub fn remembered(text: &str) -> BTreeMap<String, Category> {
    text.lines()
        .filter_map(|l| {
            let (word, cat) = l.trim().split_once(' ')?;
            Some((word.to_owned(), Category::from_word(cat.trim())?))
        })
        .collect()
}

pub fn remembered_text(list: &BTreeMap<String, Category>) -> String {
    list.iter()
        .map(|(w, c)| format!("{w} {}\n", c.word()))
        .collect()
}

/// `apt-cache show`'s packages and their sections.
pub fn sections_from(shown: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut name = None;
    for line in shown.lines() {
        if let Some(n) = line.strip_prefix("Package: ") {
            name = Some(n.trim().to_owned());
        } else if let Some(sec) = line.strip_prefix("Section: ")
            && let Some(n) = name.take()
        {
            out.entry(n).or_insert_with(|| sec.trim().to_owned());
        }
    }
    out
}

/// The files a package installed, as dpkg lists them (empty if it can't say).
fn dpkg_list(package: &str) -> String {
    let info = Path::new("/var/lib/dpkg/info");
    [
        format!("{package}.list"),
        format!("{package}:{}.list", apps::deb_arch()),
    ]
    .iter()
    .find_map(|f| std::fs::read_to_string(info.join(f)).ok())
    .unwrap_or_default()
}

/// A package's files hold a command: something in /usr/bin, /usr/sbin, /usr/games, or a
/// docker CLI plugin (docker compose).
pub fn has_command(files: &str) -> bool {
    files.lines().any(|l| {
        [
            "/usr/bin/",
            "/usr/sbin/",
            "/usr/games/",
            "/usr/libexec/docker/cli-plugins/",
        ]
        .iter()
        .any(|dir| {
            l.strip_prefix(dir)
                .is_some_and(|rest| !rest.is_empty() && !rest.contains('/'))
        })
    })
}

/// A Flatpak app's launcher, from the system's or your exports.
fn flatpak_launcher(home: &Path, id: &str) -> Option<String> {
    [
        Path::new("/var/lib/flatpak/exports/share/applications").to_path_buf(),
        home.join(".local/share/flatpak/exports/share/applications"),
    ]
    .iter()
    .find_map(|d| std::fs::read_to_string(d.join(format!("{id}.desktop"))).ok())
}

/// A .desktop file's Categories, from its [Desktop Entry].
pub fn desktop_categories(text: &str) -> Vec<String> {
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
        } else if in_entry && let Some(v) = line.strip_prefix("Categories=") {
            return v
                .split(';')
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .map(str::to_owned)
                .collect();
        }
    }
    Vec::new()
}

/// Snaps that are Ubuntu's own without being in its seed: Livepatch (Ubuntu Pro installs it).
const UBUNTU_SNAPS: &[&str] = &["canonical-livepatch"];
const SNAP_DESKTOP: &str = "/var/lib/snapd/desktop/applications";

/// The snaps installed here that you installed yourself, from `snap list`: name → (its app's
/// name, icon). Not Ubuntu's own: those it installed with the system (its seed), the base
/// and system snaps, Livepatch, and the ones with no app or command (themes, libraries).
fn installed_snaps(
    categories: &mut BTreeMap<String, Vec<String>>,
    kinds: &mut BTreeMap<String, String>,
) -> BTreeMap<String, (String, Option<String>)> {
    let Some(list) = crate::step::output("snap", &["list", "--unicode=never"]) else {
        return BTreeMap::new();
    };
    let seed = std::fs::read_to_string("/var/lib/snapd/seed/seed.yaml").unwrap_or_default();
    let launchers: Vec<String> = std::fs::read_dir(SNAP_DESKTOP)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    let commands: Vec<String> = std::fs::read_dir("/snap/bin")
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    let mut out = BTreeMap::new();
    for name in your_snaps(&list, &seeded(&seed)) {
        // Its launcher (named <snap>_<app>.desktop): the one named after it, else the first.
        let mut mine: Vec<&String> = launchers
            .iter()
            .filter(|f| f.starts_with(&format!("{name}_")) && f.ends_with(".desktop"))
            .collect();
        mine.sort_by_key(|f| **f != format!("{name}_{name}.desktop"));
        let entry = mine.iter().find_map(|f| {
            let text = std::fs::read_to_string(Path::new(SNAP_DESKTOP).join(f)).ok()?;
            let entry = desktop_entry(&text)?;
            categories.insert(format!("snap:{name}"), desktop_categories(&text));
            if let Some(k) = desktop_kind(&text) {
                kinds.insert(format!("snap:{name}"), k);
            }
            Some(entry)
        });
        let has_command = commands
            .iter()
            .any(|c| *c == name || c.starts_with(&format!("{name}.")));
        match entry {
            Some((title, icon)) => {
                out.insert(name, (title, icon));
            }
            None if has_command => {
                out.insert(name.clone(), (name, None));
            }
            None => {} // a theme or library other snaps use
        }
    }
    out
}

/// The snaps Ubuntu installed with the system, from its seed.yaml's "name:" lines.
pub fn seeded(seed_yaml: &str) -> Vec<String> {
    seed_yaml
        .lines()
        .filter_map(|l| l.trim().strip_prefix("name:"))
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
        .collect()
}

/// The snaps in `snap list --unicode=never` that aren't Ubuntu's own: not seeded, not a base,
/// core, snapd, kernel or gadget snap (its Notes), and not [`UBUNTU_SNAPS`].
pub fn your_snaps(list: &str, seeded: &[String]) -> Vec<String> {
    list.lines()
        .skip(1)
        .filter_map(|l| {
            let cols: Vec<&str> = l.split_whitespace().collect();
            let (name, notes) = (cols.first()?, cols.last()?);
            let system = notes
                .split(',')
                .any(|n| ["base", "core", "snapd", "kernel", "gadget"].contains(&n));
            (cols.len() >= 6
                && !system
                && !seeded.iter().any(|s| s == name)
                && !UBUNTU_SNAPS.contains(name))
            .then(|| (*name).to_owned())
        })
        .collect()
}

/// The packages that are Ubuntu's desktop: removing one leaves no login screen or desktop,
/// and the release upgrade goes by the first ones to tell which Ubuntu this is.
pub const DESKTOP: &[&str] = &[
    "ubuntu-desktop",
    "ubuntu-desktop-minimal",
    "ubuntu-minimal",
    "ubuntu-standard",
    "ubuntu-session",
    "gdm3",
    "gnome-shell",
];

/// The installed packages Ubuntu's desktop can't do without, from apt's dependency tree.
fn desktop_needs() -> BTreeSet<String> {
    let roots: Vec<&str> = DESKTOP
        .iter()
        .copied()
        .filter(|p| apps::installed(p))
        .collect();
    if roots.is_empty() {
        return BTreeSet::new();
    }
    let mut args = vec![
        "depends",
        "--recurse",
        "--installed",
        "--no-recommends",
        "--no-suggests",
        "--no-conflicts",
        "--no-breaks",
        "--no-replaces",
        "--no-enhances",
    ];
    args.extend(&roots);
    let tree = crate::step::output("apt-cache", &args).unwrap_or_default();
    needed_by(&tree, &roots)
}

/// What `roots` can't do without, from `apt-cache depends --recurse --installed`: the roots,
/// and through them every dependency with no other installed choice ("a | b" with both
/// installed needs neither. A virtual package with one provider installed needs that one).
pub fn needed_by(tree: &str, roots: &[&str]) -> BTreeSet<String> {
    type Deps<'a> = BTreeMap<&'a str, Vec<Vec<&'a str>>>;
    fn bare(name: &str) -> &str {
        name.trim().split(':').next().unwrap_or("")
    }
    /// Ends the group of choices being read, adding it to the package's dependencies.
    fn flush<'a>(deps: &mut Deps<'a>, pkg: Option<&'a str>, group: &mut Vec<&'a str>) {
        if let (Some(p), false) = (pkg, group.is_empty()) {
            group.sort_unstable();
            group.dedup();
            deps.entry(p).or_default().push(std::mem::take(group));
        }
        group.clear();
    }
    // package → its dependencies, each a group of installed choices
    let mut deps: Deps = BTreeMap::new();
    let mut pkg: Option<&str> = None;
    let mut group: Vec<&str> = Vec::new();
    let mut or_next = false;
    for line in tree.lines() {
        if line.trim().is_empty() {
            continue;
        }
        if !line.starts_with(' ') {
            flush(&mut deps, pkg, &mut group);
            pkg = Some(bare(line));
            or_next = false;
            continue;
        }
        let (alt, rest) = match line.strip_prefix(" |") {
            Some(r) => (true, r.trim()),
            None => (false, line.trim()),
        };
        match rest.split_once(": ") {
            Some((kind, name)) => {
                if !or_next {
                    flush(&mut deps, pkg, &mut group);
                }
                or_next = alt;
                let name = name.trim();
                // A virtual package: its providers follow on their own lines.
                if !(kind == "Depends" || kind == "PreDepends") || name.starts_with('<') {
                    continue;
                }
                group.push(bare(name));
            }
            // A provider of the virtual package above.
            None => group.push(bare(rest)),
        }
    }
    flush(&mut deps, pkg, &mut group);
    let mut needed: BTreeSet<String> = BTreeSet::new();
    let mut todo: Vec<&str> = roots
        .iter()
        .copied()
        .filter(|r| deps.contains_key(r) || tree.lines().any(|l| bare(l) == *r))
        .collect();
    while let Some(p) = todo.pop() {
        if !needed.insert(p.to_owned()) {
            continue;
        }
        for g in deps.get(p).into_iter().flatten() {
            if let [only] = g.as_slice() {
                todo.push(only);
            }
        }
    }
    needed
}

/// A Docker container, as a removal's warnings need it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Container {
    pub name: String,
    pub running: bool,
    /// It uses the NVIDIA GPU (the nvidia runtime, or a GPU request).
    pub gpu: bool,
}

/// Docker's containers, from `docker inspect`'s
/// "{{.Name}}|{{.State.Running}}|{{.HostConfig.Runtime}}|{{json .HostConfig.DeviceRequests}}" lines.
pub fn containers_from(inspected: &str) -> Vec<Container> {
    inspected
        .lines()
        .filter_map(|l| {
            let mut f = l.splitn(4, '|');
            let name = f.next()?.trim().trim_start_matches('/');
            let running = f.next()? == "true";
            let runtime = f.next().unwrap_or("");
            let requests = f.next().unwrap_or("");
            (!name.is_empty()).then(|| Container {
                name: name.to_owned(),
                running,
                gpu: runtime == "nvidia"
                    || requests.contains("\"nvidia\"")
                    || requests.contains("\"gpu\""),
            })
        })
        .collect()
}

/// This computer's Docker containers (none when Docker isn't there or won't say).
pub fn containers() -> Vec<Container> {
    let ids = crate::step::output("docker", &["ps", "-a", "-q"]).unwrap_or_default();
    let ids: Vec<&str> = ids.split_whitespace().collect();
    if ids.is_empty() {
        return Vec::new();
    }
    let mut args = vec![
        "inspect",
        "--format",
        "{{.Name}}|{{.State.Running}}|{{.HostConfig.Runtime}}|{{json .HostConfig.DeviceRequests}}",
    ];
    args.extend(ids);
    containers_from(&crate::step::output("docker", &args).unwrap_or_default())
}

/// What a removal would stop that you use (`goes` as [`removal_preview`] gives it, or
/// "snap:<name>" for a snap): the containers running in Docker, when Docker goes, or the ones on the NVIDIA GPU, when the NVIDIA Container Toolkit goes.
pub fn removal_warnings(goes: &[String], containers: &[Container]) -> Vec<String> {
    let going = |names: &[&str]| {
        // By name, with or without an architecture (docker.io:amd64), and a snap as "snap:<name>".
        goes.iter().any(|g| {
            names.contains(&g.as_str()) || names.contains(&g.split(':').next().unwrap_or(g))
        })
    };
    let names = |pick: &dyn Fn(&Container) -> bool| {
        containers
            .iter()
            .filter(|c| pick(c))
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>()
    };
    let mut out = Vec::new();
    if going(&["docker.io", "docker-ce", "snap:docker"]) {
        let running = names(&|c| c.running);
        if !running.is_empty() {
            out.push(format!(
                "Running in Docker now: {}. {} stops, and its images and volumes stay in /var/lib/docker for when you install Docker again.",
                running.join(", "),
                if running.len() == 1 { "It" } else { "They" }
            ));
        }
    }
    if going(&["nvidia-container-toolkit", "nvidia-container-toolkit-base"]) {
        let gpu = names(&|c| c.gpu);
        if !gpu.is_empty() {
            out.push(format!(
                "Using the NVIDIA GPU in Docker: {}. {} keeps running for now, but won't start again (after a restart, or when you reboot) without the NVIDIA Container Toolkit.",
                gpu.join(", "),
                if gpu.len() == 1 { "It" } else { "Each" }
            ));
        }
    }
    out
}

/// The packages of Ubuntu's desktop in what a removal would take (by name, as
/// [`removal_preview`] gives them).
pub fn takes_desktop(goes: &[String]) -> Vec<&str> {
    goes.iter()
        .map(|g| g.split(':').next().unwrap_or(g))
        .filter(|g| DESKTOP.contains(g))
        .collect()
}

/// The Flatpak apps installed (ID → name), and those from somewhere other than Flathub.
fn installed_flatpaks() -> (BTreeMap<String, String>, BTreeSet<String>) {
    flatpak_list(
        &crate::step::output(
            "flatpak",
            &["list", "--app", "--columns=application,name,origin"],
        )
        .unwrap_or_default(),
    )
}

/// `flatpak list --app --columns=application,name,origin`, read: ID → name, and the IDs whose
/// origin isn't flathub.
pub(crate) fn flatpak_list(text: &str) -> (BTreeMap<String, String>, BTreeSet<String>) {
    let mut apps = BTreeMap::new();
    let mut elsewhere = BTreeSet::new();
    for l in text.lines() {
        let mut cols = l.split('\t').map(str::trim);
        let id = cols.next().unwrap_or_default();
        if id.is_empty() {
            continue;
        }
        let name = cols.next().unwrap_or_default();
        if cols.next().is_some_and(|origin| origin != "flathub") {
            elsewhere.insert(id.to_owned());
        }
        apps.insert(id.to_owned(), name.to_owned());
    }
    (apps, elsewhere)
}

/// The apps' names and icons, from the .desktop files the packages put in
/// /usr/share/applications: package → (name, icon). For a package with more than one, the
/// one named after it, else the first.
type Launchers = (
    BTreeMap<String, (String, Option<String>)>,
    BTreeMap<String, Vec<String>>,
);

fn desktop_files(kinds: &mut BTreeMap<String, String>) -> Launchers {
    let owners = crate::step::output("dpkg-query", &["-S", "/usr/share/applications/*.desktop"])
        .unwrap_or_default();
    let mut out: BTreeMap<String, (String, Option<String>, bool)> = BTreeMap::new();
    let mut categories = BTreeMap::new();
    for (packages, path) in owners.lines().filter_map(|l| l.split_once(": ")) {
        let Some(text) = std::fs::read_to_string(path).ok() else {
            continue;
        };
        let Some(entry) = desktop_entry(&text) else {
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
                categories.insert(format!("pkg:{p}"), desktop_categories(&text));
                match desktop_kind(&text) {
                    Some(k) => kinds.insert(format!("pkg:{p}"), k),
                    None => kinds.remove(&format!("pkg:{p}")),
                };
            }
        }
    }
    let names = out.into_iter().map(|(p, (n, i, _))| (p, (n, i))).collect();
    (names, categories)
}

/// What kind of app a .desktop file says it is: its [Desktop Entry]'s GenericName, in
/// sentence case ("Media Player" → "Media player", "AI Assistant" → "AI assistant"). None
/// without one, or when it's a sentence rather than a kind (over four words), or just the
/// app's name again.
pub fn desktop_kind(text: &str) -> Option<String> {
    let mut in_entry = false;
    let (mut name, mut generic) = (None, None);
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        let Some((k, v)) = line.split_once('=').filter(|_| in_entry) else {
            continue;
        };
        match k.trim() {
            "Name" if name.is_none() => name = Some(v.trim()),
            "GenericName" if generic.is_none() => generic = Some(v.trim()),
            _ => {}
        }
    }
    let generic = generic.filter(|g| !g.is_empty())?;
    if generic.split_whitespace().count() > 4
        || name.is_some_and(|n| n.eq_ignore_ascii_case(generic))
    {
        return None;
    }
    Some(sentence_case(generic))
}

/// "Streaming/Recording Software" → "Streaming/recording software": only the first word
/// keeps its capital. A word with capitals inside it ("BitTorrent") or all capitals ("AI")
/// keeps them.
fn sentence_case(text: &str) -> String {
    let mut first = true;
    text.split(' ')
        .map(|word| {
            word.split('/')
                .map(|part| {
                    let keep = std::mem::take(&mut first)
                        || part.chars().skip(1).any(char::is_uppercase)
                        || (part.len() > 1 && part.chars().all(|c| !c.is_lowercase()));
                    if keep {
                        part.to_owned()
                    } else {
                        part.to_lowercase()
                    }
                })
                .collect::<Vec<_>>()
                .join("/")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A .desktop file's name and icon, from its [Desktop Entry], or None for one that isn't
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

/// Uninstalls the app from this computer: its packages through the root helper, or the
/// Flatpak app (its data in ~/.var/app stays).
pub fn uninstall(app: &App, ui: &dyn Ui, root: &Root) -> Result<(), String> {
    if app.source == Source::Docker {
        return crate::storyteller::remove();
    }
    if app.source == Source::Flathub {
        return flatpak(&["uninstall", "-y", "--noninteractive", &app.id]);
    }
    if app.source == Source::Snap {
        let op = Op::RemoveSnap {
            name: app.id.clone(),
        };
        op.check()?;
        return if root.run(ui, op) {
            Ok(())
        } else {
            Err(format!("couldn't remove the {} snap", app.id))
        };
    }
    // Never Ubuntu's desktop: apt works out what goes with it, and says if that's the desktop.
    let goes = removal_preview(&app.packages)?;
    let desktop = takes_desktop(&goes);
    if app.desktop_needs || !desktop.is_empty() {
        return Err(format!(
            "Ubuntu's desktop needs {}: uninstalling it would also remove {}",
            app.name,
            if desktop.is_empty() {
                "the desktop".to_owned()
            } else {
                desktop.join(", ")
            }
        ));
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
        .filter(|e| !apps::is_app(e))
        .map(|e| {
            let chosen = apps::entry_chosen(&choices, e.choice);
            let status = chosen.then(|| a.check(e).0);
            (e.choice, e.name.to_owned(), e.verb, status)
        })
        .collect()
}

#[cfg(test)]
mod tests;
