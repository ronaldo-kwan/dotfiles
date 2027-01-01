//! An app's details, for the dialog the Apps page opens when you click an app: where it
//! stands here and on new computers, where it comes from, its package, version and size,
//! how it's updated, and its website. The words are worked out here, so the tests can check
//! them. Each system looks the facts up itself.

use super::mode::Mode;
use crate::app::{App, Source, State};
use std::path::PathBuf;

/// What the package managers say about it: its version, size on disk and website.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Facts {
    pub version: Option<String>,
    pub size: Option<String>,
    pub site: Option<String>,
}

/// One line of the details: what it is ("Package"), its value, and whether that's a name
/// to show in a monospace font.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub what: &'static str,
    pub value: String,
    pub mono: bool,
}

/// The version as its makers number it, without Debian's epoch and packaging revision:
/// "1:2.3-1ubuntu4" → "2.3", "159.0.8154.58-1" → "159.0.8154.58".
pub fn upstream(version: &str) -> String {
    let v = version.split_once(':').map_or(version, |(_, v)| v);
    v.rsplit_once('-').map_or(v, |(v, _)| v).to_owned()
}

/// dpkg's Installed-Size (KiB) as people read sizes: "468 MB", "13.5 MB", "193 kB".
pub fn size_from_kib(kib: u64) -> String {
    let bytes = kib as f64 * 1024.0;
    let (n, unit) = if bytes >= 1e9 {
        (bytes / 1e9, "GB")
    } else if bytes >= 1e6 {
        (bytes / 1e6, "MB")
    } else {
        (bytes / 1e3, "kB")
    };
    if n >= 100.0 {
        format!("{n:.0} {unit}")
    } else {
        let s = format!("{n:.1}");
        format!("{} {unit}", s.strip_suffix(".0").unwrap_or(&s))
    }
}

/// The details, in order. Plain leaves out the package's name (a monospace row) and says
/// "Get it too" where Developer names the list that saves it.
pub fn rows(app: &App, f: &Facts, mode: Mode) -> Vec<Row> {
    let plain = mode == Mode::Plain;
    let row = |what, value: String| Row {
        what,
        value,
        mono: false,
    };
    let mut rows = Vec::new();
    rows.push(row(
        "On this computer",
        match (app.installed, &f.version) {
            (true, Some(v)) => format!("Installed, version {v}"),
            (true, None) => "Installed".into(),
            (false, _) if app.state == State::UninstalledHere => "Removed here".into(),
            (false, _) => "Not installed".into(),
        },
    ));
    rows.push(row("New computers", new_computers(app, mode)));
    rows.push(row("Comes from", comes_from(app.source, mode).into()));
    rows.push(Row {
        what: "Package",
        value: app.id.clone(),
        mono: true,
    });
    if let Some(size) = &f.size {
        rows.push(row("Size on disk", size.clone()));
    }
    if let Some(u) = updates(app.source, mode) {
        rows.push(row("Updates", u.into()));
    }
    rows.push(row("Category", app.category.title().into()));
    if plain {
        rows.retain(|r| !r.mono);
    }
    rows
}

pub fn new_computers(app: &App, mode: Mode) -> String {
    if app.state == State::OnlyHere {
        return "Don't get it: it's only on this computer".into();
    }
    if mode == Mode::Plain {
        match app.source {
            Source::Maker | Source::Docker => return "Installed for you".into(),
            Source::Ubuntu | Source::Flathub => return "Get it too".into(),
            Source::Snap | Source::Other => {}
        }
    }
    match app.source {
        Source::Maker | Source::Docker => "Get it: dot apps installs it".into(),
        Source::Ubuntu => "Get it: saved in setup/apt-packages.txt".into(),
        Source::Flathub => "Get it: saved in setup/flatpaks.txt".into(),
        Source::Snap | Source::Other => "Don't get it: it's only on this computer".into(),
    }
}

pub fn comes_from(source: Source, mode: Mode) -> &'static str {
    if mode == Mode::Plain {
        match source {
            Source::Maker => return "Its maker's own update source",
            Source::Docker => return "Its maker's own image, run in Docker",
            Source::Ubuntu => return "Ubuntu's Repositories",
            Source::Other => return "A source you added yourself",
            Source::Flathub | Source::Snap => {}
        }
    }
    match source {
        Source::Maker => "Its maker's own update source, as a .deb",
        Source::Docker => "Its maker's own image, as a Docker container",
        Source::Ubuntu => "Ubuntu's Repositories, as a .deb",
        Source::Flathub => "Flathub, as a Flatpak",
        Source::Snap => "The Snap Store, as a snap",
        Source::Other => "A PPA or a downloaded file, as a .deb",
    }
}

pub fn updates(source: Source, mode: Mode) -> Option<&'static str> {
    let plain = mode == Mode::Plain;
    match source {
        Source::Maker | Source::Ubuntu | Source::Flathub if plain => {
            Some("Every week, with the system update")
        }
        Source::Maker | Source::Ubuntu => Some("Every week, with the system update (apt)"),
        Source::Flathub => Some("Every week, with the system update (flatpak update)"),
        Source::Snap => Some("The Snap Store updates it by itself"),
        // The weekly update doesn't download a newer image.
        Source::Docker | Source::Other => None,
    }
}

/// Where "From …" says it comes from, as the sidebar names it.
pub fn chip(source: Source) -> &'static str {
    match source {
        Source::Maker => "From Their Makers",
        Source::Docker => "In Docker",
        Source::Ubuntu => "From Ubuntu's Repositories",
        Source::Flathub => "From Flathub",
        Source::Snap => "From the Snap Store",
        Source::Other => "From Elsewhere",
    }
}

/// What `gnome-extensions info <uuid>` says: its name, the first line of its description,
/// its folder, website and version.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ExtensionInfo {
    pub name: Option<String>,
    pub about: Option<String>,
    pub path: Option<PathBuf>,
    pub url: Option<String>,
    pub version: Option<String>,
}

/// A GNOME extension's details, in order. Plain leaves out its ID.
pub fn extension_rows(
    installed: bool,
    enabled: bool,
    version: Option<&str>,
    uuid: &str,
    mode: Mode,
) -> Vec<Row> {
    let plain = mode == Mode::Plain;
    let row = |what, value: String| Row {
        what,
        value,
        mono: false,
    };
    let here = match (installed, enabled) {
        (false, _) => "Not installed".to_owned(),
        (true, false) => "Installed, but turned off".to_owned(),
        (true, true) => match version {
            Some(v) => format!("Installed and on, version {v}"),
            None => "Installed and on".to_owned(),
        },
    };
    let mut rows = vec![
        row("On this computer", here),
        row(
            "New computers",
            if plain {
                "Get it too".into()
            } else {
                "Get it: saved in setup/gnome-extensions.txt".into()
            },
        ),
        row("Comes from", "extensions.gnome.org".into()),
        Row {
            what: "ID",
            value: uuid.to_owned(),
            mono: true,
        },
        row(
            "Updates",
            "GNOME updates it from extensions.gnome.org, from the next login".into(),
        ),
    ];
    if plain {
        rows.retain(|r| !r.mono);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Category;
    use crate::plain::is_plain;
    use crate::window::mode::Mode;

    fn app(source: Source, state: State, installed: bool) -> App {
        App {
            word: "pkg:vlc".into(),
            id: "vlc".into(),
            name: "VLC".into(),
            about: "VLC media player".into(),
            kind: "Media player".into(),
            source,
            state,
            installed,
            packages: vec!["vlc".into()],
            icon: None,
            desktop_needs: false,
            category: Category::Media,
            elsewhere: false,
        }
    }

    #[test]
    fn versions_and_sizes_as_people_read_them() {
        assert_eq!(upstream("3.0.23-1ubuntu0.1~esm1"), "3.0.23");
        assert_eq!(upstream("1:2.3-1ubuntu4"), "2.3");
        assert_eq!(upstream("18.57950.2"), "18.57950.2");
        assert_eq!(upstream("29.1.3-0ubuntu4.1"), "29.1.3");
        assert_eq!(size_from_kib(467_797), "479 MB");
        assert_eq!(size_from_kib(13_498), "13.8 MB");
        assert_eq!(size_from_kib(193), "198 kB");
        assert_eq!(size_from_kib(1_000_000), "1 GB");
    }

    #[test]
    fn the_rows_for_each_kind_of_app() {
        let f = Facts {
            version: Some("3.0.23".into()),
            size: Some("198 kB".into()),
            site: None,
        };
        let vlc = rows(
            &app(Source::Ubuntu, State::Installed, true),
            &f,
            Mode::Developer,
        );
        let text: Vec<String> = vlc
            .iter()
            .map(|r| format!("{}: {}", r.what, r.value))
            .collect();
        assert_eq!(
            text,
            [
                "On this computer: Installed, version 3.0.23",
                "New computers: Get it: saved in setup/apt-packages.txt",
                "Comes from: Ubuntu's Repositories, as a .deb",
                "Package: vlc",
                "Size on disk: 198 kB",
                "Updates: Every week, with the system update (apt)",
                "Category: Media",
            ]
        );
        assert!(vlc.iter().any(|r| r.what == "Package" && r.mono));

        let gone = rows(
            &app(Source::Flathub, State::UninstalledHere, false),
            &Facts::default(),
            Mode::Developer,
        );
        assert_eq!(gone[0].value, "Removed here");
        assert_eq!(
            gone[1].value, "Get it: saved in setup/flatpaks.txt",
            "it stays saved"
        );
        assert!(!gone.iter().any(|r| r.what == "Size on disk"));

        let mine = rows(
            &app(Source::Ubuntu, State::OnlyHere, true),
            &Facts::default(),
            Mode::Developer,
        );
        assert_eq!(mine[1].value, "Don't get it: it's only on this computer");
        let ppa = rows(
            &app(Source::Other, State::OnlyHere, true),
            &Facts::default(),
            Mode::Developer,
        );
        assert!(
            !ppa.iter().any(|r| r.what == "Updates"),
            "a PPA's updates aren't ours to promise"
        );
        assert_eq!(chip(Source::Ubuntu), "From Ubuntu's Repositories");
    }

    fn facts_for_vlc() -> Facts {
        Facts {
            version: Some("3.0.23".into()),
            size: Some("198 kB".into()),
            site: None,
        }
    }

    fn value<'a>(rows: &'a [Row], what: &str) -> &'a str {
        &rows.iter().find(|r| r.what == what).unwrap().value
    }

    #[test]
    fn plain_details_for_an_ubuntu_app() {
        let r = rows(
            &app(Source::Ubuntu, State::Installed, true),
            &facts_for_vlc(),
            Mode::Plain,
        );
        assert!(!r.iter().any(|r| r.mono), "no monospace names in Plain");
        assert_eq!(value(&r, "New computers"), "Get it too");
        assert_eq!(value(&r, "Comes from"), "Ubuntu's Repositories");
        assert_eq!(value(&r, "Updates"), "Every week, with the system update");
        for row in &r {
            assert!(is_plain(&row.value), "{}: {}", row.what, row.value);
        }
        let flathub = rows(
            &app(Source::Flathub, State::Installed, true),
            &facts_for_vlc(),
            Mode::Plain,
        );
        assert_eq!(value(&flathub, "New computers"), "Get it too");
        assert_eq!(value(&flathub, "Comes from"), "Flathub, as a Flatpak");
        assert_eq!(
            value(&flathub, "Updates"),
            "Every week, with the system update"
        );
        let only = rows(
            &app(Source::Ubuntu, State::OnlyHere, true),
            &facts_for_vlc(),
            Mode::Plain,
        );
        assert_eq!(
            value(&only, "New computers"),
            "Don't get it: it's only on this computer"
        );
    }

    #[test]
    fn plain_details_for_a_maker_app() {
        let r = rows(
            &app(Source::Maker, State::Installed, true),
            &facts_for_vlc(),
            Mode::Plain,
        );
        assert_eq!(value(&r, "New computers"), "Installed for you");
        assert_eq!(value(&r, "Comes from"), "Its maker's own update source");
        let ppa = rows(
            &app(Source::Other, State::Installed, true),
            &facts_for_vlc(),
            Mode::Plain,
        );
        assert_eq!(value(&ppa, "Comes from"), "A source you added yourself");
    }

    #[test]
    fn plain_details_for_an_extension() {
        let r = extension_rows(true, true, Some("61"), "caffeine@patapon.info", Mode::Plain);
        assert!(!r.iter().any(|r| r.what == "ID" || r.mono));
        assert_eq!(value(&r, "New computers"), "Get it too");
        for row in &r {
            assert!(is_plain(&row.value), "{}: {}", row.what, row.value);
        }
    }

    #[test]
    fn developer_details_are_today() {
        let r = rows(
            &app(Source::Maker, State::Installed, true),
            &facts_for_vlc(),
            Mode::Developer,
        );
        assert_eq!(value(&r, "New computers"), "Get it: dot apps installs it");
        assert_eq!(
            value(&r, "Comes from"),
            "Its maker's own update source, as a .deb"
        );
        assert_eq!(
            value(&r, "Updates"),
            "Every week, with the system update (apt)"
        );
        assert!(r.iter().any(|r| r.what == "Package" && r.mono));
        let e = extension_rows(true, true, None, "x@y", Mode::Developer);
        assert_eq!(
            value(&e, "New computers"),
            "Get it: saved in setup/gnome-extensions.txt"
        );
        assert!(e.iter().any(|r| r.what == "ID" && r.mono));
    }
}
