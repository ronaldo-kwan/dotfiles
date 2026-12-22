//! An app's details, for the dialog the Apps page opens when you click an app: where it
//! stands here and on new computers, where it comes from, its package, version and size,
//! how it's updated, and its website. Read when the dialog opens (dpkg, flatpak or snap
//! answer at once), and the words are worked out here, so the tests can check them.

use crate::mode::Mode;
use dot_core::applist::{App, Source, State};
use dot_core::step::output;
use std::path::{Path, PathBuf};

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

/// Asks dpkg, flatpak or snap about it (nothing when it isn't installed, but its website).
pub fn facts(app: &App) -> Facts {
    let mut f = match app.source {
        Source::Flathub => {
            let mut f = app
                .installed
                .then(|| output("flatpak", &["info", &app.id]))
                .flatten()
                .map(|t| flatpak_info(&t))
                .unwrap_or_default();
            f.site = Some(format!("https://flathub.org/apps/{}", app.id));
            f
        }
        Source::Snap => Facts {
            version: output("snap", &["list", &app.id]).and_then(|t| snap_version(&t, &app.id)),
            size: None,
            site: Some(format!("https://snapcraft.io/{}", app.id)),
        },
        _ => {
            let package = app.packages.first().unwrap_or(&app.id);
            output(
                "dpkg-query",
                &[
                    "-W",
                    "-f=${Version}\t${Installed-Size}\t${Homepage}",
                    package,
                ],
            )
            .map(|t| dpkg_info(&t, app.installed))
            .unwrap_or_default()
        }
    };
    if !app.installed {
        f.version = None;
        f.size = None;
    }
    f
}

/// dpkg-query's answer: "3.0.23-1ubuntu0.1~esm1\t193\thttps://www.videolan.org/vlc/".
pub fn dpkg_info(text: &str, installed: bool) -> Facts {
    let mut parts = text.trim_end_matches('\n').split('\t');
    let version = parts
        .next()
        .filter(|v| installed && !v.is_empty())
        .map(upstream);
    let size = parts
        .next()
        .and_then(|k| k.trim().parse::<u64>().ok())
        .filter(|k| installed && *k > 0)
        .map(size_from_kib);
    let site = parts
        .next()
        .map(str::trim)
        .filter(|s| s.starts_with("https://") || s.starts_with("http://"))
        .map(str::to_owned);
    Facts {
        version,
        size,
        site,
    }
}

/// `flatpak info`'s Version and Installed lines.
pub fn flatpak_info(text: &str) -> Facts {
    let field = |key: &str| {
        text.lines().find_map(|l| {
            let (k, v) = l.trim().split_once(':')?;
            (k.trim() == key)
                .then(|| v.trim().replace('\u{a0}', " "))
                .filter(|v| !v.is_empty())
        })
    };
    Facts {
        version: field("Version"),
        size: field("Installed"),
        site: None,
    }
}

/// `snap list <name>`: its line's second column.
pub fn snap_version(text: &str, name: &str) -> Option<String> {
    text.lines()
        .skip(1)
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .find(|w| w.first() == Some(&name))
        .and_then(|w| w.get(1).map(|v| (*v).to_owned()))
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

fn new_computers(app: &App, mode: Mode) -> String {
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

fn comes_from(source: Source, mode: Mode) -> &'static str {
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

fn updates(source: Source, mode: Mode) -> Option<&'static str> {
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

/// Its launcher, to open it with (`gio launch`): a Flatpak's is named after it, a snap's
/// after the snap, and a package's is one it installs under /usr/share/applications (the
/// one named after the package first). None for what has no window of its own, or isn't
/// installed.
pub fn launcher(app: &App, home: &Path) -> Option<PathBuf> {
    if !app.installed {
        return None;
    }
    let shown = |p: &PathBuf| {
        std::fs::read_to_string(p).is_ok_and(|t| dot_core::applist::desktop_entry(&t).is_some())
    };
    let mut found: Vec<PathBuf> = match app.source {
        Source::Flathub => [
            home.join(".local/share/flatpak/exports/share/applications"),
            PathBuf::from("/var/lib/flatpak/exports/share/applications"),
        ]
        .into_iter()
        .map(|d| d.join(format!("{}.desktop", app.id)))
        .collect(),
        Source::Snap => {
            let mut files: Vec<PathBuf> = std::fs::read_dir("/var/lib/snapd/desktop/applications")
                .ok()?
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with(&format!("{}_", app.id)))
                })
                .collect();
            files.sort();
            files
        }
        _ => {
            let mut named = Vec::new();
            for package in app.packages.iter().chain(std::iter::once(&app.id)) {
                let list = output("dpkg-query", &["-L", package]).unwrap_or_default();
                for path in launchers_in(&list) {
                    let is_named = Path::new(path).file_stem().is_some_and(|s| {
                        s.to_string_lossy()
                            .to_lowercase()
                            .contains(package.as_str())
                    });
                    named.push((!is_named, PathBuf::from(path)));
                }
            }
            named.sort();
            named.into_iter().map(|(_, p)| p).collect()
        }
    };
    found.retain(|p| shown(p));
    found.into_iter().next()
}

/// The launchers in a package's file list (dpkg-query -L).
pub fn launchers_in(list: &str) -> impl Iterator<Item = &str> {
    list.lines()
        .filter(|l| l.starts_with("/usr/share/applications/") && l.ends_with(".desktop"))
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

pub fn extension_info(text: &str) -> ExtensionInfo {
    let field = |key: &str| {
        text.lines().find_map(|l| {
            l.trim()
                .strip_prefix(key)
                .and_then(|v| v.strip_prefix(": "))
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
        })
    };
    ExtensionInfo {
        name: field("Name"),
        about: field("Description"),
        path: field("Path").map(PathBuf::from),
        url: field("URL").filter(|u| u.starts_with("https://") || u.starts_with("http://")),
        version: field("Version"),
    }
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
    use crate::mode::Mode;
    use dot_core::applist::Category;
    use dot_core::plain::is_plain;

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
    fn what_the_package_managers_say() {
        assert_eq!(
            dpkg_info(
                "3.0.23-1ubuntu0.1~esm1\t193\thttps://www.videolan.org/vlc/",
                true
            ),
            Facts {
                version: Some("3.0.23".into()),
                size: Some("198 kB".into()),
                site: Some("https://www.videolan.org/vlc/".into()),
            }
        );
        assert_eq!(
            dpkg_info("159.0.8154.58-1\t467797\t", true).site,
            None,
            "Chrome's package names no website"
        );
        let flatpak = "\nFirefox - Fast, Private & Safe Web Browser\n\n          ID: org.mozilla.firefox\n     Version: 162.0\n      Origin: flathub\n   Installed: 352.1\u{a0}MB\n";
        assert_eq!(
            flatpak_info(flatpak),
            Facts {
                version: Some("162.0".into()),
                size: Some("352.1 MB".into()),
                site: None,
            }
        );
        let snap = "Name    Version  Rev   Tracking       Publisher   Notes\ndocker  28.1.1   3265  latest/stable  canonical✓  -\n";
        assert_eq!(snap_version(snap, "docker").as_deref(), Some("28.1.1"));
        assert_eq!(snap_version(snap, "dock"), None);
        let list = "/.\n/usr/share/applications\n/usr/share/applications/vlc.desktop\n/usr/share/doc/vlc/copyright\n";
        assert_eq!(
            launchers_in(list).collect::<Vec<_>>(),
            ["/usr/share/applications/vlc.desktop"]
        );
    }

    #[test]
    fn what_gnome_says_about_an_extension() {
        let info = "caffeine@patapon.info\n  Name: Caffeine\n  Description: Disable the screensaver and auto suspend\n  Path: /home/me/.local/share/gnome-shell/extensions/caffeine@patapon.info\n  URL: https://github.com/eonpatapon/gnome-shell-extension-caffeine\n  Version: 61\n  Enabled: Yes\n  State: ACTIVE\n";
        let e = extension_info(info);
        assert_eq!(e.name.as_deref(), Some("Caffeine"));
        assert_eq!(
            e.about.as_deref(),
            Some("Disable the screensaver and auto suspend")
        );
        assert_eq!(e.version.as_deref(), Some("61"));
        assert_eq!(
            e.url.as_deref(),
            Some("https://github.com/eonpatapon/gnome-shell-extension-caffeine")
        );
        assert!(e.path.unwrap().ends_with("caffeine@patapon.info"));
        assert_eq!(
            extension_info(""),
            ExtensionInfo::default(),
            "not installed: nothing"
        );
        let rows = extension_rows(
            true,
            true,
            Some("61"),
            "caffeine@patapon.info",
            Mode::Developer,
        );
        assert_eq!(rows[0].value, "Installed and on, version 61");
        assert_eq!(
            extension_rows(true, false, None, "x@y", Mode::Developer)[0].value,
            "Installed, but turned off"
        );
        assert_eq!(
            extension_rows(false, false, None, "x@y", Mode::Developer)[0].value,
            "Not installed"
        );
        assert!(rows.iter().any(|r| r.what == "ID" && r.mono));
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
