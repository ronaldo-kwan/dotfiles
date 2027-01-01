//! The Apps and Add-ons pages' words: each app's, add-on's and extension's name, what it is
//! and its tile, what the page lists, and what happened after a button.

use super::mode::Mode;
use crate::app::{self, Action, App, Category, Source, State};
use crate::plain::is_plain;
use crate::ui::{Event, Recorder};

/// What the sidebar's search knows of an app, add-on or extension: its name as the window's
/// mode shows it, what it is, and its page ("apps", "addons"). `hidden_in_plain`: whether
/// Plain leaves it out (see `shown`).
pub struct SearchName {
    pub name: String,
    pub kind: &'static str,
    pub page: &'static str,
    pub hidden_in_plain: bool,
    pub look: Look,
}

/// A search result's picture: an app's own icon, or a coloured tile with a symbol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Look {
    Icon(String),
    Tile(&'static str, &'static str),
}

/// An add-on's icon and its tile's colour, from what it is: its package and the list's
/// comment ("codecs and Microsoft fonts"), or a terminal for a command-line tool.
pub fn addon_look(app: &App) -> (&'static str, &'static str) {
    if app.category == Category::Tools {
        return ("utilities-terminal-symbolic", "slate");
    }
    look(&format!("{} {}", app.id, app.about), ADDON_LOOKS)
}

/// A GNOME extension's icon and its tile's colour, from its name and description.
pub fn extension_look(e: &Extension) -> (&'static str, &'static str) {
    look(&format!("{} {}", e.name, e.about), EXTENSION_LOOKS)
}

pub type Looks = &'static [(&'static [&'static str], &'static str, &'static str)];

/// (words, icon, colour), the first that matches wins.
pub const ADDON_LOOKS: Looks = &[
    (&["codec"], "applications-multimedia-symbolic", "orange"),
    (&["sound"], "audio-volume-high-symbolic", "teal"),
    (
        &["wallpaper", "background"],
        "preferences-desktop-wallpaper-symbolic",
        "purple",
    ),
    (
        &["flathub", "software"],
        "system-software-install-symbolic",
        "green",
    ),
    (&["font"], "font-x-generic-symbolic", "blue"),
];

pub const EXTENSION_LOOKS: Looks = &[
    (&["clipboard"], "edit-paste-symbolic", "yellow"),
    (&["blur"], "applications-graphics-symbolic", "blue"),
    (&["app grid", "grid"], "view-app-grid-symbolic", "red"),
    (
        &["caffeine", "screensaver", "suspend", "awake"],
        "display-brightness-symbolic",
        "brown",
    ),
];

pub fn look(text: &str, looks: Looks) -> (&'static str, &'static str) {
    let text = text.to_lowercase();
    looks
        .iter()
        .find(|(words, _, _)| words.iter().any(|w| text.contains(w)))
        .map(|(_, icon, colour)| (*icon, *colour))
        .unwrap_or(("application-x-addon-symbolic", "slate"))
}

/// The first letter in capitals: "the desktop font" → "The desktop font".
pub fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// A list comment cut into a Plain title and what's left of it: "Roboto, the desktop font
/// (Roboto Mono comes from dot install)" → ("Roboto", "The desktop font"). The title ends
/// at the first comma or bracket. The rest loses its brackets, and is empty when it isn't
/// plain.
pub fn comment_words(comment: &str) -> (String, String) {
    let end = comment.find([',', '(']).unwrap_or(comment.len());
    let title = capitalised(comment[..end].trim());
    let mut rest = String::new();
    let mut depth = 0;
    for c in comment[end..].chars() {
        match c {
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            _ if depth == 0 => rest.push(c),
            _ => {}
        }
    }
    let rest = rest.trim().trim_matches(',').trim();
    let rest = capitalised(&rest.split_whitespace().collect::<Vec<_>>().join(" "));
    let rest = if is_plain(&rest) { rest } else { String::new() };
    (title, rest)
}

/// An app's name as the mode shows it. Developer: its name. Plain: for an add-on with no
/// launcher, whose name is its package (`app.name == app.id`), the start of the list's
/// comment ("Roboto"), else its name.
pub fn display_name(app: &App, mode: Mode) -> String {
    if mode == Mode::Developer
        || app.name != app.id
        || app.about.is_empty()
        || app.about == app.name
    {
        return app.name.clone();
    }
    let (title, _) = comment_words(&app.about);
    if title.is_empty() || !is_plain(&title) {
        app.name.clone()
    } else {
        title
    }
}

/// What an app is, under its name in a details dialog (and on an add-on's card in Plain):
/// the list's comment when it says something else than the name. Plain: the rest of the
/// comment after its title for a package with no launcher, else the comment when it's
/// plain, never the package. Empty when there's nothing to say.
pub fn display_about(app: &App, mode: Mode) -> String {
    let said = !app.about.is_empty() && app.about != app.name;
    match mode {
        Mode::Developer => {
            if said {
                app.about.clone()
            } else {
                String::new()
            }
        }
        Mode::Plain if app.name == app.id => {
            if said {
                comment_words(&app.about).1
            } else {
                String::new()
            }
        }
        Mode::Plain => {
            if said && is_plain(&app.about) {
                app.about.clone()
            } else {
                String::new()
            }
        }
    }
}

/// An extension's name as the mode shows it. Developer: its name. Plain: when it is just
/// the start of its ID ("blur-my-shell"), words: "Blur my shell".
pub fn extension_name(e: &Extension, mode: Mode) -> String {
    if mode == Mode::Developer || Some(e.name.as_str()) != e.uuid.split('@').next() {
        return e.name.clone();
    }
    capitalised(&e.name.replace(['-', '_'], " "))
}

/// What an extension is: its description. Plain shows it only when it's plain.
pub fn extension_about(e: &Extension, mode: Mode) -> String {
    if mode == Mode::Plain && !is_plain(&e.about) {
        String::new()
    } else {
        e.about.clone()
    }
}

/// A GNOME extension from setup/gnome-extensions.txt, and where it stands here.
#[derive(Clone)]
pub struct Extension {
    pub uuid: String,
    pub name: String,
    /// Its description's first line.
    pub about: String,
    pub version: Option<String>,
    pub url: Option<String>,
    /// It has a settings window of its own (prefs.js).
    pub prefs: bool,
    pub installed: bool,
    pub enabled: bool,
    /// Switched off with the page's switch, for every computer: a "-uuid" line in
    /// setup/gnome-extensions.txt. dot install downloads it but leaves it off.
    pub saved_off: bool,
}

impl Extension {
    /// Installed and turned on: nothing to do.
    pub fn ok(&self) -> bool {
        self.installed && self.enabled
    }
}

/// How Group by lays the list out: a heading per kind (category), or per source.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    Category,
    From,
}

impl Layout {
    pub fn word(self) -> &'static str {
        match self {
            Layout::Category => "category",
            Layout::From => "from",
        }
    }
}

/// What the uninstall dialog says about a Flathub app's own settings and files.
pub fn flatpak_stays(id: &str, mode: Mode) -> String {
    match mode {
        Mode::Plain => "Its settings and files stay, in case you install it again.".to_owned(),
        Mode::Developer => {
            format!("Its settings and files in ~/.var/app/{id} stay, in case you install it again.")
        }
    }
}

/// A failure's text for the dialog: (what it says, what goes under Details). Plain keeps
/// to plain words: text with a path, command or package in it becomes a short line, with
/// the text itself under Details. Developer shows the text as it is.
pub fn failure_text(why: &str, plain: bool) -> (String, Option<String>) {
    if !plain || crate::plain::is_plain(why) {
        return (why.to_owned(), None);
    }
    (
        "Something went wrong. What happened is under Details.".to_owned(),
        Some(why.to_owned()),
    )
}

/// What happened, for the toast.
pub fn done_text(app: &App, action: Action) -> String {
    let n = &app.name;
    match action {
        Action::Install => format!("Downloaded {n}"),
        Action::Uninstall if app.state == State::Installed => {
            format!("Removed {n} here: new computers still get it")
        }
        Action::Uninstall => format!("Removed {n}"),
    }
}

/// The error, with the last lines the root helper said.
pub fn with_output(e: String, ui: &Recorder) -> String {
    let said: Vec<String> = ui
        .events
        .lock()
        .map(|ev| {
            ev.iter()
                .filter_map(|e| match e {
                    Event::Output(l)
                    | Event::Line(l)
                    | Event::Changed(l)
                    | Event::Error(l)
                    | Event::Warn(l) => Some(l.clone()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    let tail = said[said.len().saturating_sub(6)..].join("\n");
    if tail.is_empty() {
        e
    } else {
        format!("{e}\n\n{tail}")
    }
}

/// Under the title: how many are installed, and how many more you can install. Every app
/// is optional, so it's an offer, not a warning.
pub fn installed_count(installed: usize, all: usize) -> String {
    if all == 0 {
        return "Nothing here yet.".into();
    }
    let more = all - installed;
    if more == 0 {
        format!("{installed} installed")
    } else {
        format!("{installed} installed · {more} more you can install")
    }
}

/// The quiet tag under a card's words: only for what isn't simply here and saved and isn't
/// shown by its button. Not here yet says nothing: it's faded, with Install.
pub fn quiet_tag(s: State) -> Option<&'static str> {
    match s {
        State::UninstalledHere => Some("Removed here"),
        State::OnlyHere => Some("Not saved"),
        State::Installed | State::Missing => None,
    }
}

/// What an add-on is, under its name: Plain, the list's comment after its name. Developer,
/// the comment, else its package when that isn't its name.
pub fn addon_about(app: &App, mode: Mode) -> String {
    match mode {
        Mode::Plain => display_about(app, mode),
        Mode::Developer if !app.about.is_empty() && app.about != app.name => app.about.clone(),
        Mode::Developer if app.name != app.id => app.id.clone(),
        Mode::Developer => String::new(),
    }
}

/// Tiles for the Storyteller group's rows, which have no icon of their own: (word, icon,
/// colour).
pub const GROUP_TILES: &[(&str, &str, &str)] = &[
    ("app:storyteller", "audio-headphones-symbolic", "orange"),
    ("pkg:docker.io", "package-x-generic-symbolic", "blue"),
    ("pkg:docker-compose-v2", "view-grid-symbolic", "teal"),
    (app::TOOLKIT, "video-display-symbolic", "green"),
];

/// The tile for an app without an icon of its own: the Storyteller group's own, a
/// terminal for one you use in the terminal (Claude Code), else an app grid.
pub fn app_stand_in(app: &App) -> (&'static str, &'static str) {
    if let Some((_, icon, colour)) = GROUP_TILES.iter().find(|(w, _, _)| *w == app.word) {
        (icon, colour)
    } else if app.kind.to_lowercase().contains("terminal") {
        ("utilities-terminal-symbolic", "slate")
    } else {
        ("view-app-grid-symbolic", "slate")
    }
}

pub fn state_about(s: State, mode: Mode) -> &'static str {
    if mode == Mode::Plain && s == State::UninstalledHere {
        return "Saved, but uninstalled on this computer: new computers still get it";
    }
    match s {
        State::Installed => "Saved, and on this computer",
        State::Missing => "Saved, but not on this computer yet",
        State::UninstalledHere => {
            "Saved, but uninstalled on this computer (~/.config/dotfiles/choices): new computers still get it"
        }
        State::OnlyHere => "On this computer, but not saved: new computers don't get it",
    }
}

/// The note under a From heading: today's text in Developer, and in Plain, a sentence that
/// keeps the meaning without file names.
pub fn heading_note(source: Source, mode: Mode) -> Option<&'static str> {
    if mode == Mode::Developer {
        return Some(source.about());
    }
    Some(match source {
        Source::Ubuntu => "Packaged and shipped by Ubuntu. New computers get them too",
        Source::Flathub => "From Flathub. New computers get them too",
        Source::Other => "From a source you added yourself: a new computer can't get these",
        Source::Maker | Source::Snap => source.about(),
        Source::Docker => "Started for you, and kept running in the background",
    })
}

/// Whether the app is listed in this mode: Plain leaves out the command-line tools. The
/// page and the sidebar's search both ask this, so they agree.
pub fn shown(app: &App, mode: Mode) -> bool {
    mode == Mode::Developer || app.category != Category::Tools
}

#[cfg(test)]
mod tests {
    use super::{
        Extension, addon_look, app_stand_in, display_about, display_name, extension_about,
        extension_look, extension_name, failure_text, heading_note, installed_count, quiet_tag,
        shown,
    };
    use crate::app::{App, Category, Source, State};
    use crate::plain::is_plain;
    use crate::window::mode::Mode;

    fn app(category: Category) -> App {
        App {
            word: "pkg:x".into(),
            id: "x".into(),
            name: "X".into(),
            about: "X".into(),
            kind: "Thing".into(),
            source: Source::Ubuntu,
            state: State::Installed,
            installed: true,
            packages: vec!["x".into()],
            icon: None,
            desktop_needs: false,
            category,
            elsewhere: false,
        }
    }

    #[test]
    fn failures_are_plain_in_plain() {
        let raw = "couldn't remove vlc: E: Unable to locate package /usr/bin/vlc";
        let (body, details) = failure_text(raw, true);
        assert!(crate::plain::is_plain(&body));
        assert_eq!(details.as_deref(), Some(raw));
        assert_eq!(failure_text(raw, false), (raw.to_owned(), None));
        let easy = "The network went away";
        assert_eq!(failure_text(easy, true), (easy.to_owned(), None));
    }

    #[test]
    fn plain_hides_command_line_tools() {
        let tool = app(Category::Tools);
        assert!(!shown(&tool, Mode::Plain));
        assert!(shown(&tool, Mode::Developer));
        assert!(shown(&app(Category::Codecs), Mode::Plain));
    }

    #[test]
    fn from_heading_notes_follow_the_mode() {
        for s in Source::ALL {
            assert_eq!(heading_note(s, Mode::Developer), Some(s.about()));
            assert!(is_plain(heading_note(s, Mode::Plain).unwrap()), "{s:?}");
        }
        assert_eq!(
            heading_note(Source::Other, Mode::Plain),
            Some("From a source you added yourself: a new computer can't get these")
        );
    }

    fn package(id: &str, about: &str) -> App {
        let mut a = app(Category::Codecs);
        a.id = id.into();
        a.name = id.into();
        a.about = about.into();
        a
    }

    #[test]
    fn plain_names_a_package_by_its_comment() {
        let a = package(
            "fonts-roboto",
            "Roboto, the desktop font (Roboto Mono comes from dot install)",
        );
        assert_eq!(display_name(&a, Mode::Plain), "Roboto");
        assert_eq!(display_about(&a, Mode::Plain), "The desktop font");
        // Developer is as it has been: the package, and the whole comment.
        assert_eq!(display_name(&a, Mode::Developer), "fonts-roboto");
        assert_eq!(display_about(&a, Mode::Developer), a.about);
        // No comma: all of it is the name, and nothing is left to say.
        let w = package("gnome-backgrounds", "GNOME's own wallpapers");
        assert_eq!(display_name(&w, Mode::Plain), "GNOME's own wallpapers");
        assert_eq!(display_about(&w, Mode::Plain), "");
        // A rest that isn't plain is left out.
        let t = package("x-tool", "Xtool, run it with sudo");
        assert_eq!(display_name(&t, Mode::Plain), "Xtool");
        assert_eq!(display_about(&t, Mode::Plain), "");
        // No comment: the name stays, and the package is never the subtitle.
        let n = package("fonts-foo", "");
        assert_eq!(display_name(&n, Mode::Plain), "fonts-foo");
        assert_eq!(display_about(&n, Mode::Plain), "");
        let same = package("fonts-foo", "fonts-foo");
        assert_eq!(display_name(&same, Mode::Plain), "fonts-foo");
        assert_eq!(display_about(&same, Mode::Plain), "");
    }

    #[test]
    fn plain_keeps_an_apps_own_name() {
        let mut a = app(Category::Media);
        a.name = "VLC".into();
        a.id = "vlc".into();
        a.about = "VLC media player".into();
        assert_eq!(display_name(&a, Mode::Plain), "VLC");
        assert_eq!(display_about(&a, Mode::Plain), "VLC media player");
        a.about = "Plays files from /usr".into();
        assert_eq!(display_about(&a, Mode::Plain), "");
    }

    fn extension(uuid: &str, name: &str, about: &str) -> Extension {
        Extension {
            uuid: uuid.into(),
            name: name.into(),
            about: about.into(),
            version: None,
            url: None,
            prefs: false,
            installed: true,
            enabled: true,
            saved_off: false,
        }
    }

    #[test]
    fn plain_words_for_an_extension() {
        let e = extension("blur-my-shell@aunetx", "blur-my-shell", "");
        assert_eq!(extension_name(&e, Mode::Plain), "Blur my shell");
        assert_eq!(extension_name(&e, Mode::Developer), "blur-my-shell");
        let named = extension(
            "caffeine@patapon.info",
            "Caffeine",
            "Disable the screen saver",
        );
        assert_eq!(extension_name(&named, Mode::Plain), "Caffeine");
        assert_eq!(
            extension_about(&named, Mode::Plain),
            "Disable the screen saver"
        );
        let tech = extension("x@y", "X", "Edit ~/.config/x");
        assert_eq!(extension_about(&tech, Mode::Plain), "");
        assert_eq!(extension_about(&tech, Mode::Developer), "Edit ~/.config/x");
    }

    #[test]
    fn the_count_under_the_title_is_an_offer() {
        assert_eq!(installed_count(9, 9), "9 installed");
        assert_eq!(
            installed_count(23, 27),
            "23 installed · 4 more you can install"
        );
        assert_eq!(installed_count(0, 0), "Nothing here yet.");
        assert!(is_plain(&installed_count(7, 9)));
    }

    #[test]
    fn nothing_warns_about_an_app_that_isnt_here() {
        // Not here yet has no tag (it's faded, with Install), and the rest are quiet words.
        assert_eq!(quiet_tag(State::Missing), None);
        assert_eq!(quiet_tag(State::Installed), None);
        assert_eq!(quiet_tag(State::UninstalledHere), Some("Removed here"));
        assert_eq!(quiet_tag(State::OnlyHere), Some("Not saved"));
    }

    #[test]
    fn an_app_without_an_icon_gets_a_tile_for_what_it_is() {
        let mut a = app(Category::Development);
        a.kind = "Coding assistant in the terminal".into();
        assert_eq!(app_stand_in(&a).0, "utilities-terminal-symbolic");
        a.kind = "Notes".into();
        assert_eq!(app_stand_in(&a).0, "view-app-grid-symbolic");
    }

    #[test]
    fn each_add_on_looks_like_what_it_is() {
        let look = |id: &str, about: &str| addon_look(&package(id, about)).0;
        // "codecs and Microsoft fonts" is the codecs, not a font.
        assert_eq!(
            look("ubuntu-restricted-extras", "codecs and Microsoft fonts"),
            "applications-multimedia-symbolic"
        );
        assert_eq!(
            look("fonts-roboto", "Roboto, the desktop font"),
            "font-x-generic-symbolic"
        );
        assert_eq!(
            look("sound-theme-freedesktop", "GNOME's sounds"),
            "audio-volume-high-symbolic"
        );
        assert_eq!(
            look("gnome-backgrounds", "GNOME's own wallpapers"),
            "preferences-desktop-wallpaper-symbolic"
        );
        assert_eq!(
            look(
                "gnome-software-plugin-flatpak",
                "shows Flathub apps in Software"
            ),
            "system-software-install-symbolic"
        );
        assert_eq!(look("libfoo", ""), "application-x-addon-symbolic");
        let ext = |name: &str, about: &str| extension_look(&extension("x@y", name, about)).0;
        assert_eq!(
            ext("Clipboard Indicator", "a clipboard manager"),
            "edit-paste-symbolic"
        );
        assert_eq!(
            ext("Caffeine", "Disable the screensaver and auto suspend"),
            "display-brightness-symbolic"
        );
        assert_eq!(
            ext("Alphabetical App Grid", "order the app grid"),
            "view-app-grid-symbolic"
        );
        assert_eq!(ext("Something", "else"), "application-x-addon-symbolic");
    }
}
