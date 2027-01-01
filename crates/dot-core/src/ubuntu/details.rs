//! Looks up an app's details, for the dialog the Apps page opens when you click an app, and
//! the GNOME extensions. Read when the dialog opens: dpkg, flatpak or snap answer at once.
//! The words are crate::window::details.

use crate::applist::{self, App, Source};
use crate::step::{have, output};
use crate::window::apps::Extension;
use crate::window::details::{ExtensionInfo, Facts, size_from_kib, upstream};
use std::path::{Path, PathBuf};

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

/// Its launcher, to open it with (`gio launch`): a Flatpak's is named after it, a snap's
/// after the snap, and a package's is one it installs under /usr/share/applications (the
/// one named after the package first). None for what has no window of its own, or isn't
/// installed.
pub fn launcher(app: &App, home: &Path) -> Option<PathBuf> {
    if !app.installed {
        return None;
    }
    let shown = |p: &PathBuf| {
        std::fs::read_to_string(p).is_ok_and(|t| crate::applist::desktop_entry(&t).is_some())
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

/// The saved GNOME extensions, and whether each is installed and on here (none without
/// gnome-extensions).
pub fn extensions(paths: &crate::paths::Paths) -> Vec<Extension> {
    if !have("gnome-extensions") {
        return Vec::new();
    }
    let text =
        std::fs::read_to_string(paths.setup().join("gnome-extensions.txt")).unwrap_or_default();
    // Every saved one, those switched off for every computer ("-uuid") too.
    let saved: Vec<(String, bool)> = applist::lines(&text)
        .map(|l| (l.id.to_owned(), l.off))
        .collect();
    let installed = output("gnome-extensions", &["list"]).unwrap_or_default();
    let enabled = output("gnome-extensions", &["list", "--enabled"]).unwrap_or_default();
    saved
        .into_iter()
        .map(|(uuid, saved_off)| {
            let info =
                extension_info(&output("gnome-extensions", &["info", &uuid]).unwrap_or_default());
            Extension {
                installed: installed.lines().any(|l| l == uuid),
                enabled: enabled.lines().any(|l| l == uuid),
                name: info
                    .name
                    .unwrap_or_else(|| uuid.split('@').next().unwrap_or(&uuid).to_owned()),
                about: info.about.unwrap_or_default(),
                version: info.version,
                url: info.url,
                prefs: info.path.is_some_and(|p| p.join("prefs.js").exists()),
                saved_off,
                uuid,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::details::extension_rows;
    use crate::window::mode::Mode;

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
}
