//! Plain or Developer: the window shows every page in plain words, or as a developer
//! reads it. The main menu's two-way switch picks it, and the choice is kept in
//! ~/.config/dotfiles/mode ("developer", and no file is Plain), so it only changes this app,
//! on this computer.

use std::path::{Path, PathBuf};

/// The two ways to see the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Plain,
    Developer,
}

pub fn file(home: &Path) -> PathBuf {
    home.join(".config/dotfiles/mode")
}

/// The mode kept in the file: Plain when there's none, or it says something else. Case
/// and spaces around the word don't matter.
pub fn read(home: &Path) -> Mode {
    let text = std::fs::read_to_string(file(home)).unwrap_or_default();
    if text.trim().eq_ignore_ascii_case("developer") {
        Mode::Developer
    } else {
        Mode::Plain
    }
}

/// Keeps the mode: Plain removes the file, so the default stays the default.
pub fn write(home: &Path, mode: Mode) -> std::io::Result<()> {
    let path = file(home);
    if mode == Mode::Plain {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, "developer\n")
}

/// The name of a mode's toggle in the switch, and the other way.
pub fn name(mode: Mode) -> &'static str {
    match mode {
        Mode::Plain => "plain",
        Mode::Developer => "developer",
    }
}

/// The mode a toggle's name stands for: Developer for "developer", else Plain.
pub fn from_name(name: Option<&str>) -> Mode {
    if name == Some("developer") {
        Mode::Developer
    } else {
        Mode::Plain
    }
}

/// The Plain / Developer switch, for the main menu under the three circles: picking one
/// calls `on_change` with it.
pub fn switcher(now: Mode, on_change: impl Fn(Mode) + 'static) -> adw::ToggleGroup {
    let group = adw::ToggleGroup::builder()
        .halign(gtk::Align::Center)
        .margin_top(6)
        .margin_bottom(6)
        .build();
    for (name, label) in [("plain", "Plain"), ("developer", "Developer")] {
        group.add(adw::Toggle::builder().name(name).label(label).build());
    }
    group.set_active_name(Some(name(now)));
    group.connect_active_name_notify(move |g| {
        on_change(from_name(g.active_name().as_deref()));
    });
    group
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(home: &Path, text: &str) {
        std::fs::create_dir_all(file(home).parent().unwrap()).unwrap();
        std::fs::write(file(home), text).unwrap();
    }

    #[test]
    fn the_switch_names_round_trip() {
        for m in [Mode::Plain, Mode::Developer] {
            assert_eq!(from_name(Some(name(m))), m);
        }
        assert_eq!(from_name(None), Mode::Plain);
    }

    #[test]
    fn no_file_is_plain() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(read(home.path()), Mode::Plain);
    }

    #[test]
    fn developer_file_is_developer() {
        let home = tempfile::tempdir().unwrap();
        for text in ["developer\n", "  Developer \n"] {
            put(home.path(), text);
            assert_eq!(read(home.path()), Mode::Developer, "{text:?}");
        }
    }

    #[test]
    fn anything_else_is_plain() {
        let home = tempfile::tempdir().unwrap();
        for text in ["", "dark", "plain"] {
            put(home.path(), text);
            assert_eq!(read(home.path()), Mode::Plain, "{text:?}");
        }
    }

    #[test]
    fn plain_removes_the_file() {
        let home = tempfile::tempdir().unwrap();
        write(home.path(), Mode::Developer).unwrap();
        write(home.path(), Mode::Plain).unwrap();
        assert!(!file(home.path()).exists());
        assert_eq!(read(home.path()), Mode::Plain);
        write(home.path(), Mode::Plain).unwrap(); // no file to remove: still fine
    }

    #[test]
    fn developer_round_trips() {
        let home = tempfile::tempdir().unwrap();
        write(home.path(), Mode::Developer).unwrap();
        assert_eq!(
            std::fs::read_to_string(file(home.path())).unwrap(),
            "developer\n"
        );
        assert_eq!(read(home.path()), Mode::Developer);
    }
}
