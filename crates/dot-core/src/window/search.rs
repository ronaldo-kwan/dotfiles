//! What the sidebar's search finds: the pages, the things you can do, the apps and the health
//! checks.

use super::apps::{Look, SearchName};
use super::health;
use super::mode::Mode;
use super::words;
use crate::ui::{Mark, Rank};

/// The sidebar's pages: (name, title, icon).
pub const PAGES: [(&str, &str, &str); 4] = [
    ("overview", "Overview", "dot-overview-symbolic"),
    ("apps", "Apps", "dot-apps-symbolic"),
    ("addons", "Add-ons", "dot-addons-symbolic"),
    ("health", "Health", "dot-health-symbolic"),
];

/// What picking a search result does.
#[derive(Debug, Clone, PartialEq)]
pub enum Go {
    Page(&'static str),
    Command(&'static str),
    Github,
    /// An app or extension: its page, and what to search for there.
    App(&'static str, String),
    /// A health check: its title.
    Health(String),
}

/// What the search can find, as (title, what it is, what it does, its picture): the pages,
/// the things you can do, the apps (`apps`: name, kind, page, whether it's a command-line
/// tool, its picture) and the health check titles. Plain leaves out VS Code, GitHub and the
/// command-line tools.
pub fn search_entries(
    mode: Mode,
    apps: &[SearchName],
    health: &[health::Found],
) -> Vec<(String, &'static str, Go, Look)> {
    let developer = mode == Mode::Developer;
    let mut found: Vec<(String, &'static str, Go, Look)> = Vec::new();
    for (name, title, icon) in PAGES {
        found.push((
            title.into(),
            "Page",
            Go::Page(name),
            Look::Tile(icon, "blue"),
        ));
    }
    for (title, name, icon, colour) in [
        ("Get Changes", "pull", "dot-cloud-down-symbolic", "teal"),
        ("Save to GitHub", "push", "dot-cloud-up-symbolic", "green"),
        ("Open in VS Code", "edit", "text-editor-symbolic", "blue"),
        (
            "Configs and Desktop",
            "install",
            "preferences-system-symbolic",
            "purple",
        ),
        (
            "SSH and Signing",
            "ssh",
            "dialog-password-symbolic",
            "brown",
        ),
        (
            "Apps' Update Sources",
            "sources",
            "software-update-available-symbolic",
            "orange",
        ),
    ] {
        if developer || name != "edit" {
            let title = words::command_title(title, mode);
            found.push((title, "Action", Go::Command(name), Look::Tile(icon, colour)));
        }
    }
    if developer {
        found.push((
            "Open on GitHub".into(),
            "Action",
            Go::Github,
            Look::Tile("web-browser-symbolic", "slate"),
        ));
    }
    for app in apps {
        if developer || !app.hidden_in_plain {
            found.push((
                app.name.clone(),
                app.kind,
                Go::App(app.page, app.name.clone()),
                app.look.clone(),
            ));
        }
    }
    // A fine check is green, and a problem is coloured by how much it matters.
    for c in health {
        let (kind, look) = match (c.mark, c.rank) {
            (Mark::Ok, _) => ("Health · Fine", ("object-select-symbolic", "green")),
            (Mark::Info, _) => ("Health", ("dialog-information-symbolic", "slate")),
            (Mark::Bad, Rank::Important) => (
                "Health · Important",
                ("emblem-important-symbolic", "crimson"),
            ),
            (Mark::Bad, Rank::CanWait) => {
                ("Health · Can wait", ("dialog-warning-symbolic", "orange"))
            }
            (Mark::Bad, Rank::Nice) => (
                "Health · Nice to have",
                ("dialog-information-symbolic", "slate"),
            ),
        };
        found.push((
            c.title.clone(),
            kind,
            Go::Health(c.title.clone()),
            Look::Tile(look.0, look.1),
        ));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::{Go, Look, Mark, Rank, SearchName, search_entries};
    use crate::window::messages::{Say, identity_words, shown_message};
    use crate::window::mode::Mode;

    #[test]
    fn search_follows_the_mode() {
        let name = |name: &str, kind, page, hidden_in_plain| SearchName {
            name: name.to_owned(),
            kind,
            page,
            hidden_in_plain,
            look: Look::Tile("dot-apps-symbolic", "slate"),
        };
        let apps = vec![
            name("Firefox", "App", "apps", false),
            name("htop", "Add-on", "addons", true),
        ];
        let found = |title: &str, mark, rank| crate::window::health::Found {
            title: title.to_owned(),
            mark,
            rank,
        };
        let health = vec![
            found("Bluetooth", Mark::Bad, Rank::Important),
            found(
                "The terminal tools are installed",
                Mark::Ok,
                Rank::default(),
            ),
            found(
                "Files shown in the terminal miss your colours",
                Mark::Bad,
                Rank::Nice,
            ),
        ];
        let titles = |mode| -> Vec<String> {
            search_entries(mode, &apps, &health)
                .into_iter()
                .map(|e| e.0)
                .collect()
        };
        let plain = titles(Mode::Plain);
        for gone in ["htop", "Open in VS Code", "Open on GitHub"] {
            assert!(!plain.iter().any(|t| t == gone), "{gone} in Plain");
        }
        for kept in ["Firefox", "Bluetooth", "Save to GitHub", "Overview"] {
            assert!(plain.iter().any(|t| t == kept), "{kept} missing in Plain");
        }
        let developer = titles(Mode::Developer);
        for kept in ["htop", "Open in VS Code", "Open on GitHub", "Firefox"] {
            assert!(developer.iter().any(|t| t == kept), "{kept} missing");
        }
        let found = search_entries(Mode::Developer, &apps, &health);
        assert!(found.iter().any(|e| e.2 == Go::Health("Bluetooth".into())));
        // Every result has its picture: a page its own icon, an action its tile.
        assert!(
            found
                .iter()
                .any(|e| e.0 == "Apps" && e.3 == Look::Tile("dot-apps-symbolic", "blue"))
        );
        // A Health row: green when fine, else coloured by how much it matters.
        let look = |title: &str| {
            found
                .iter()
                .find(|e| e.0 == title)
                .map(|e| (e.1, e.3.clone()))
                .unwrap()
        };
        assert_eq!(
            look("Bluetooth"),
            (
                "Health · Important",
                Look::Tile("emblem-important-symbolic", "crimson")
            )
        );
        assert_eq!(
            look("The terminal tools are installed"),
            (
                "Health · Fine",
                Look::Tile("object-select-symbolic", "green")
            )
        );
        assert_eq!(
            look("Files shown in the terminal miss your colours").0,
            "Health · Nice to have"
        );
    }

    /// Every wording Plain can show that is a fixed string or built from numbers, held to the
    /// plain-words checker: no path, file ending, command, `apt`, `sudo`, `dconf`, "dotfiles"
    /// or "commit". (Texts the checks and commands print are held to it where they're
    /// shown: `shown_message` and `row_text` fall back to a short line.)
    #[test]
    fn every_plain_string_is_plain() {
        use crate::app::{App, Category, Source, State};
        use crate::plain::is_plain;
        use crate::repo::{State as Repo, Status};
        use crate::ui::Fixing;
        use crate::window::apps::{flatpak_stays, heading_note, state_about};
        use crate::window::details::{Facts, extension_rows, rows};
        use crate::window::fixing::fix_list;
        use crate::window::health::{loading_about, quiet_title};
        use crate::window::overview::{offline_sentence, overview_sentences, saved_sentence};
        use crate::window::saving::words;
        use crate::window::words::{command_title, section_title};

        let mut all: Vec<String> = Vec::new();
        for title in [
            "The dot app",
            "Config links",
            "Terminal tools",
            "Apps and system jobs",
            "Flatpaks and extensions",
            "Typography",
            "Obsidian, safety, backups and reminder",
            "Saved settings",
        ] {
            all.push(section_title(title, Mode::Plain));
        }
        for n in 1..=3 {
            all.push(quiet_title(n));
        }
        let fixing = |dev| Fixing {
            ask: String::new(),
            does: String::new(),
            busy: String::new(),
            plain_ask: String::new(),
            plain_does: String::new(),
            plain_busy: String::new(),
            fixes: vec!["a".into()],
            plain_fixes: vec!["Apple".into()],
            dev_fixes: dev,
            yours: None,
            hint: String::new(),
        };
        for dev in 0..=3 {
            all.extend(fix_list(&fixing(dev), Mode::Plain));
        }
        let w = words(Mode::Plain);
        all.extend(
            [
                w.message_label,
                w.message_tip,
                w.not_sent_title,
                w.not_sent_row,
                w.sending,
                w.sent_before,
                w.repo_settings,
                w.send_title,
                w.to_send,
                w.sends_saved,
                w.offline,
                w.unsent_about,
                w.in_settings,
                w.no_changes_notes,
                w.no_changes_settings,
            ]
            .map(String::from),
        );
        all.extend(
            [w.saved_to_github, w.save_failed]
                .into_iter()
                .flatten()
                .map(String::from),
        );
        for source in [
            Source::Maker,
            Source::Ubuntu,
            Source::Flathub,
            Source::Snap,
            Source::Other,
        ] {
            for state in [
                State::Installed,
                State::Missing,
                State::OnlyHere,
                State::UninstalledHere,
            ] {
                let app = App {
                    word: "pkg:vlc".into(),
                    id: "vlc".into(),
                    name: "VLC".into(),
                    about: "VLC media player".into(),
                    kind: "Media player".into(),
                    source,
                    state,
                    installed: state == State::Installed,
                    packages: vec!["vlc".into()],
                    icon: None,
                    desktop_needs: false,
                    category: Category::Media,
                    elsewhere: false,
                };
                all.extend(
                    rows(&app, &Facts::default(), Mode::Plain)
                        .into_iter()
                        .filter(|r| !r.mono)
                        .map(|r| r.value),
                );
            }
            all.extend(heading_note(source, Mode::Plain).map(String::from));
        }
        for (installed, enabled) in [(false, false), (true, false), (true, true)] {
            all.extend(
                extension_rows(installed, enabled, None, "x@y", Mode::Plain)
                    .into_iter()
                    .filter(|r| !r.mono)
                    .map(|r| r.value),
            );
        }
        let st = |dir: &str, state, unsaved| Status {
            dir: dir.into(),
            name: "x".into(),
            state,
            unsaved,
        };
        let vault = std::path::Path::new("/n");
        for statuses in [
            vec![
                st("/d", Repo::Behind(1), false),
                st("/n", Repo::Behind(2), true),
            ],
            vec![
                st("/d", Repo::Ahead(1), false),
                st("/n", Repo::Unsaved(2), false),
            ],
            vec![st("/d", Repo::Unsaved(3), true)],
        ] {
            let (behind, unsaved) = overview_sentences(&statuses, vault, Mode::Plain);
            all.extend([behind, unsaved]);
        }
        all.push(saved_sentence(Mode::Plain).into());
        all.push(offline_sentence(Mode::Plain).into());
        for s in [
            State::Installed,
            State::Missing,
            State::OnlyHere,
            State::UninstalledHere,
        ] {
            all.push(state_about(s, Mode::Plain).into());
        }
        all.push(flatpak_stays("org.videolan.VLC", Mode::Plain));
        let (identity_title, identity_about) = identity_words(Mode::Plain);
        all.extend([identity_title.to_owned(), identity_about.to_owned()]);
        all.push(loading_about(Mode::Plain).into());
        // The command titles, on their page and in the search.
        for label in ["Configs and desktop", "SSH and signing", "Save to GitHub"] {
            all.push(command_title(label, Mode::Plain));
        }
        // The lines a message becomes when its own text isn't plain.
        for kind in [Say::Error, Say::Warn, Say::Done, Say::Hint] {
            all.extend(shown_message(kind, "sudo apt update", true).0);
        }
        for text in all.into_iter().filter(|t| !t.is_empty()) {
            assert!(is_plain(&text), "not plain: {text:?}");
        }
        // Developer keeps its own titles.
        assert_eq!(
            command_title("Configs and desktop", Mode::Developer),
            "Configs and Desktop"
        );
        assert_eq!(
            command_title("SSH and signing", Mode::Developer),
            "SSH and Signing"
        );
    }
}
