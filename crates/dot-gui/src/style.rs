//! Light and dark: the window follows Ubuntu's own setting, or is always light or always
//! dark. The main menu's three circles pick it, as in GNOME's own apps, and the choice is kept
//! in ~/.config/dotfiles/appearance ("light" or "dark", and no file follows the system), so
//! it only changes this app, on this computer.

use adw::prelude::*;
use std::path::{Path, PathBuf};

/// The three choices: (word in the file, name, colour scheme).
pub const CHOICES: [(&str, &str, adw::ColorScheme); 3] = [
    ("system", "Follow System", adw::ColorScheme::Default),
    ("light", "Light", adw::ColorScheme::ForceLight),
    ("dark", "Dark", adw::ColorScheme::ForceDark),
];

pub fn file(home: &Path) -> PathBuf {
    home.join(".config/dotfiles/appearance")
}

/// The choice kept in the file: "system" when there's none, or it says something else.
pub fn read(home: &Path) -> &'static str {
    let text = std::fs::read_to_string(file(home)).unwrap_or_default();
    CHOICES
        .iter()
        .map(|c| c.0)
        .find(|w| *w == text.trim())
        .unwrap_or("system")
}

/// Keeps the choice: Follow System removes the file, so a new setting of Ubuntu's counts.
pub fn write(home: &Path, word: &str) -> std::io::Result<()> {
    let path = file(home);
    if word == "system" {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, format!("{word}\n"))
}

pub fn apply(word: &str) {
    let scheme = CHOICES
        .iter()
        .find(|c| c.0 == word)
        .map_or(adw::ColorScheme::Default, |c| c.2);
    adw::StyleManager::default().set_color_scheme(scheme);
}

/// The three circles, for the top of the main menu: picking one changes the window at
/// once and keeps the choice.
pub fn switcher(home: &Path) -> gtk::Box {
    let row = gtk::Box::builder()
        .spacing(18)
        .halign(gtk::Align::Center)
        .margin_top(6)
        .margin_bottom(6)
        .css_classes(["style-switcher"])
        .build();
    let now = read(home);
    let mut first: Option<gtk::CheckButton> = None;
    for (word, name, _) in CHOICES {
        let pick = gtk::CheckButton::builder()
            .tooltip_text(name)
            .active(word == now)
            .css_classes(["style-pick", word])
            .build();
        pick.update_property(&[gtk::accessible::Property::Label(name)]);
        if let Some(f) = &first {
            pick.set_group(Some(f));
        } else {
            first = Some(pick.clone());
        }
        let home = home.to_owned();
        pick.connect_toggled(move |b| {
            if b.is_active() {
                apply(word);
                if let Err(e) = write(&home, word) {
                    eprintln!(
                        "couldn't keep the window's look in {}: {e}",
                        file(&home).display()
                    );
                }
            }
        });
        let one = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .build();
        one.append(&pick);
        one.append(
            &gtk::Label::builder()
                .label(name)
                .css_classes(["caption"])
                .build(),
        );
        row.append(&one);
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choice_is_kept_and_follow_system_is_no_file() {
        let home = std::env::temp_dir().join(format!("dot-style-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        assert_eq!(read(&home), "system", "no file follows the system");
        write(&home, "dark").unwrap();
        assert_eq!(read(&home), "dark");
        write(&home, "light").unwrap();
        assert_eq!(std::fs::read_to_string(file(&home)).unwrap(), "light\n");
        write(&home, "system").unwrap();
        assert!(!file(&home).exists());
        write(&home, "system").unwrap(); // no file to remove: still fine
        std::fs::write(file(&home).parent().unwrap().join("appearance"), "purple\n").unwrap();
        assert_eq!(read(&home), "system", "anything else follows the system");
        std::fs::remove_dir_all(&home).unwrap();
    }
}
