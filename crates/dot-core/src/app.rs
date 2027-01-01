//! One app, whichever system it's from: where it comes from, where it stands on this
//! computer, what it's for, and what its buttons would do. Finding the apps and removing
//! them is each system's own.

use crate::choices::Choices;
use std::collections::{BTreeMap, BTreeSet};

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

/// A list's entries (not its comment lines and blank lines).
pub fn lines(text: &str) -> impl Iterator<Item = Line<'_>> {
    text.lines().filter_map(entry_of)
}

pub(crate) fn entry_of(line: &str) -> Option<Line<'_>> {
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
    /// (`IN_DOCKER` in ubuntu/apps.rs): saved by being dot apps' own.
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
    /// (`STORYTELLER_GROUP` in ubuntu/applist.rs).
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

/// The NVIDIA Container Toolkit's row: its word is the choice that sets it up, which also
/// sets up the NVIDIA driver, so the row has Install but never Uninstall.
pub const TOOLKIT: &str = "nvidia";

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_needs_no_ubuntu_to_be_described() {
        let app = App {
            word: "pkg:mytool".into(),
            id: "mytool".into(),
            name: "My Tool".into(),
            about: String::new(),
            kind: String::new(),
            source: Source::Other,
            state: State::Installed,
            installed: true,
            packages: Vec::new(),
            icon: None,
            desktop_needs: false,
            category: Category::Other,
            elsewhere: false,
        };
        assert_eq!(actions(&app), [Action::Uninstall]);
        assert_eq!(
            plan(&app, Action::Uninstall).changes,
            [Change::LeaveOffHere]
        );
    }
}
