//! The snapshots in setup/: what's installed and how the desktop and apps are set up, read
//! from this computer, so dot push can save them and a new computer gets the same. Written
//! into a setup folder: the repo's own (dot push), or a temporary copy (dot check, to see
//! whether the saved ones are out of date). setup/apt-packages.txt is written by hand, so it
//! isn't touched here. With website choices (~/.config/dotfiles/choices), only the chosen
//! parts are refreshed: a computer with just the terminal mustn't overwrite the saved desktop
//! settings or apps.
//!
//! (scripts/snapshot.sh, dump-desktop-settings.sh and save-app-settings.sh did this before;
//! tests/parity_snapshot.rs checks both write the same, until they go.)

use crate::brave;
use crate::choices::Choices;
use crate::paths::Paths;
use crate::step::have;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// A program's output, if it ran and worked.
fn output(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// A program's output whether or not it worked (as `$(…)` and `>` in a script take it).
fn output_anyway(program: &str, args: &[&str]) -> String {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

/// Writes `text` to `file` by a new file first, so one left half-written can't replace it.
fn replace(file: &Path, text: &[u8]) -> std::io::Result<()> {
    let new = PathBuf::from(format!("{}.new", file.display()));
    std::fs::write(&new, text)?;
    std::fs::rename(&new, file)
}

/// Writes every snapshot into `dir` (a setup folder). Err if one couldn't be (it's left as it
/// was), saying which; the others are written anyway.
pub fn write(paths: &Paths, dir: &Path) -> Result<(), String> {
    if !dir.is_dir() {
        return Err(format!("{} not found", dir.display()));
    }
    let choices = Choices::load(&paths.choices_file());
    let mut failed = Ok(());

    if have("code")
        && choices.chosen("app:code")
        && let Some(list) = output("code", &["--list-extensions"])
    {
        let _ = std::fs::write(dir.join("vscode-extensions.txt"), list);
    }
    if have("flatpak") {
        flatpaks(&choices, dir);
    }
    if have("dconf") && choices.chosen("desktop") {
        let _ = std::fs::write(dir.join("gnome-desktop.dconf"), gnome_desktop());
        let _ = std::fs::write(
            dir.join("gnome-shortcuts.dconf"),
            output_anyway(
                "dconf",
                &["dump", "/org/gnome/settings-daemon/plugins/media-keys/"],
            ),
        );
        let _ = std::fs::write(
            dir.join("gnome-extension-settings.dconf"),
            extension_settings(&output_anyway(
                "dconf",
                &["dump", "/org/gnome/shell/extensions/"],
            )),
        );
        // Shortcuts, power, sound, Files, file dialogs, search order, backups, app settings.
        match desktop_settings(&paths.home) {
            Ok(text) => {
                let _ = replace(&dir.join("desktop-settings.dconf"), text.as_bytes());
            }
            Err(_) => {
                failed = Err(
                    "couldn't read the desktop settings; setup/desktop-settings.dconf left as it was"
                        .into(),
                );
            }
        }
    }
    // Apps that start at login, default apps, qBittorrent, Obsidian settings
    app_settings(paths, &choices, dir);
    if have("gsettings") && choices.chosen("desktop") {
        let _ = std::fs::write(
            dir.join("dock-favorites.txt"),
            output_anyway("gsettings", &["get", "org.gnome.shell", "favorite-apps"]),
        );
    }
    failed
}

/// Flatpaks: what's installed, plus the saved ones this computer didn't choose. Sorted as
/// `sort -u` sorts (by this computer's language), so the file doesn't change for nothing.
fn flatpaks(choices: &Choices, dir: &Path) {
    let Some(installed) = output("flatpak", &["list", "--app", "--columns=application"]) else {
        return; // left as it was
    };
    let file = dir.join("flatpaks.txt");
    let mut all = installed;
    for a in std::fs::read_to_string(&file).unwrap_or_default().lines() {
        let a = a.trim();
        if !a.is_empty() && !choices.chosen(&format!("flatpak:{a}")) {
            all.push_str(a);
            all.push('\n');
        }
    }
    let sorted = Command::new("sort")
        .arg("-u")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .and_then(|mut c| {
            use std::io::Write;
            c.stdin.take().expect("piped").write_all(all.as_bytes())?;
            c.wait_with_output()
        });
    if let Ok(out) = sorted
        && out.status.success()
    {
        let _ = replace(&file, &out.stdout);
    }
}

/// gnome-desktop.dconf: theme, icons, fonts, accent, dark mode, window buttons, workspaces,
/// and which GNOME extensions are on or off (Ubuntu's built-in ones too).
fn gnome_desktop() -> String {
    let section = |path: &str, name: &str| {
        output_anyway("dconf", &["dump", path])
            .lines()
            .map(|l| {
                if l == "[/]" {
                    format!("[{name}]\n")
                } else {
                    format!("{l}\n")
                }
            })
            .collect::<String>()
    };
    let value = |program: &str, args: &[&str]| {
        output_anyway(program, args)
            .trim_end_matches('\n')
            .to_owned()
    };
    let mut s = String::new();
    s += "# Desktop look: theme, icons, fonts, accent, dark mode, window buttons, workspaces,\n";
    s += "# and which GNOME extensions are switched on or off (including Ubuntu's built-in ones)\n";
    s += "# Load with: dconf load /org/gnome/ < gnome-desktop.dconf\n";
    s += &section("/org/gnome/desktop/interface/", "desktop/interface");
    s += "\n";
    s += &section(
        "/org/gnome/desktop/wm/preferences/",
        "desktop/wm/preferences",
    );
    s += "\n";
    s += &format!(
        "[mutter]\ndynamic-workspaces={}\n",
        value("dconf", &["read", "/org/gnome/mutter/dynamic-workspaces"])
    );
    s += "\n";
    s += &format!(
        "[shell]\nenabled-extensions={}\ndisabled-extensions={}\n",
        value(
            "gsettings",
            &["get", "org.gnome.shell", "enabled-extensions"]
        ),
        value(
            "gsettings",
            &["get", "org.gnome.shell", "disabled-extensions"]
        )
    );
    s
}

/// The extensions' settings, without their internal records, which shouldn't be restored
/// elsewhere (indicator-position-max: Caffeine's count of top-bar icons, which changes by
/// itself), and then without any section left empty.
fn extension_settings(dump: &str) -> String {
    const RECORDS: &[&str] = &[
        "last-version-installed",
        "overridden-settings",
        "check-x11wayland",
        "cli-toggle",
        "indicator-position-max",
    ];
    let lines: Vec<&str> = dump
        .lines()
        .filter(|l| !RECORDS.iter().any(|r| l.starts_with(&format!("{r}="))))
        .collect();
    let header =
        |l: &str| l.starts_with('[') && l.ends_with(']') && !l[1..l.len() - 1].contains(']');
    let mut out = String::new();
    let mut i = 0;
    while i < lines.len() {
        // A section header and the line after it go together: both dropped when that line
        // is blank (an emptied section), else both kept, as they are.
        if header(lines[i]) && i + 1 < lines.len() {
            if !lines[i + 1].is_empty() {
                out += lines[i];
                out += "\n";
                out += lines[i + 1];
                out += "\n";
            }
            i += 2;
        } else {
            out += lines[i];
            out += "\n";
            i += 1;
        }
    }
    out
}

/// One dconf folder with full section names, leaving out keys matching `skip`, then a
/// blank line.
fn dump(path: &str, skip: Option<&str>) -> Result<String, ()> {
    let text = output("dconf", &["dump", path]).ok_or(())?;
    let skip = skip.map(|s| regex::Regex::new(&format!("^({s})=")).expect("a regex"));
    let rel = path.trim_start_matches('/').trim_end_matches('/');
    let mut out = String::new();
    for l in text.lines() {
        if skip.as_ref().is_some_and(|r| r.is_match(l)) {
            continue;
        }
        if l.len() >= 2 && l.starts_with('[') && l.ends_with(']') {
            let s = &l[1..l.len() - 1];
            if s == "/" {
                out += &format!("[{rel}]\n");
            } else {
                out += &format!("[{rel}/{s}]\n");
            }
        } else {
            out += l;
            out += "\n";
        }
    }
    out += "\n";
    Ok(out)
}

/// Only these keys of one dconf folder (skipping ones that aren't set).
fn keys(path: &str, names: &[&str]) -> Result<String, ()> {
    let rel = path.trim_start_matches('/').trim_end_matches('/');
    let mut out = String::new();
    for k in names {
        let v = output("dconf", &["read", &format!("{path}{k}")]).ok_or(())?;
        let v = v.trim_end_matches('\n');
        if !v.is_empty() {
            out += &format!("{k}={v}\n");
        }
    }
    Ok(if out.is_empty() {
        String::new()
    } else {
        format!("[{rel}]\n{out}\n")
    })
}

/// desktop-settings.dconf: what isn't in gnome-desktop.dconf: window and screenshot
/// shortcuts, power, sound, Files, file dialogs, search order, backups, and a few app
/// settings. What GNOME remembers by itself (window sizes, last folders, timestamps) is left
/// out, since it shouldn't be copied to another computer. Err if dconf couldn't be read.
fn desktop_settings(home: &Path) -> Result<String, ()> {
    const DIALOG: &str = "window-size|window-position|sidebar-width|last-folder-uri";
    let mut s = String::new();
    s += "# More desktop settings: window and screenshot shortcuts, power, sound, Files,\n";
    s += "# file dialogs, search order, backups and app settings.\n";
    s += "# Load with: dconf load / < desktop-settings.dconf\n\n";
    // Window shortcuts (Super+W closes, Super+1-4 switches workspace, ...). maximize and
    // unmaximize are the Tiling Assistant extension's, so they're left out.
    s += &dump(
        "/org/gnome/desktop/wm/keybindings/",
        Some("maximize|unmaximize"),
    )?;
    // Shell shortcuts (screenshot, notification list, freeing Super+1-4)
    s += &dump("/org/gnome/shell/keybindings/", None)?;
    s += &keys(
        "/org/gnome/shell/",
        &["last-selected-power-profile", "remember-mount-password"],
    )?;
    // Power (for example: never sleep when plugged in) and sound theme
    s += &dump("/org/gnome/settings-daemon/plugins/power/", None)?;
    s += &dump("/org/gnome/desktop/sound/", None)?;
    // Lock screen: notifications hidden on it (they're all there after unlocking)
    s += &keys(
        "/org/gnome/desktop/notifications/",
        &["show-in-lock-screen"],
    )?;
    // Files app view (list view and its columns), not its window size
    s += &dump("/org/gnome/nautilus/preferences/", None)?;
    s += &dump("/org/gnome/nautilus/list-view/", None)?;
    // Open/save dialogs (hidden files, columns, sorting), not their window size or position
    s += &dump("/org/gtk/settings/file-chooser/", Some(DIALOG))?;
    s += &dump("/org/gtk/gtk4/settings/file-chooser/", Some(DIALOG))?;
    // Search order in Activities
    s += &dump("/org/gnome/desktop/search-providers/", None)?;
    // Backups (Déjà Dup): where and how often. Your Google sign-in is never stored here;
    // connect it once in the Backups app. Folders left out of backups are saved as
    // @HOME@/..., so they fit any username.
    s += &dump(
        "/org/gnome/deja-dup/",
        Some("periodic-timestamp|prompt-check|nag-check|window-height|window-width|full-backup-[a-z-]*|last-[a-z-]*"),
    )?
    .replace(&format!("{}/", home.display()), "@HOME@/");
    // Apps
    s += &keys("/org/gnome/TextEditor/", &["style-scheme"])?;
    s += &keys("/org/gnome/Ptyxis/", &["use-system-font", "font-name"])?;
    s += &keys(
        "/com/ubuntu/update-notifier/",
        &["show-livepatch-status-icon"],
    )?;
    // Ptyxis keeps its colours in a per-install profile, so dot install applies this to
    // whatever profile the new computer has.
    let uuid = output("dconf", &["read", "/org/gnome/Ptyxis/default-profile-uuid"])
        .ok_or(())?
        .replace('\'', "");
    let uuid = uuid.trim_end_matches('\n');
    if !uuid.is_empty() {
        let palette = output(
            "dconf",
            &[
                "read",
                &format!("/org/gnome/Ptyxis/Profiles/{uuid}/palette"),
            ],
        )
        .ok_or(())?;
        let palette = palette.trim_end_matches('\n');
        if !palette.is_empty() {
            s += &format!("# ptyxis-palette={palette}\n");
        }
    }
    Ok(s)
}

/// Copies a folder's files into another (as `cp -r`).
fn copy_dir(from: &Path, to: &Path) {
    let _ = std::fs::create_dir_all(to);
    for e in std::fs::read_dir(from).into_iter().flatten().flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if src.is_dir() {
            copy_dir(&src, &dst);
        } else {
            let _ = std::fs::copy(&src, &dst);
        }
    }
}

/// setup/apps/: app settings worth keeping. Paths inside your home folder are stored as
/// @HOME@, so they work for any username; dot install puts them back.
fn app_settings(paths: &Paths, choices: &Choices, dir: &Path) {
    let home = &paths.home;
    let cfg = home.join(".config");
    let out = dir.join("apps");
    let _ = std::fs::create_dir_all(&out);
    let home_s = home.to_string_lossy().into_owned();

    // 1. Apps that start at login: one small .desktop file per app, only for the Flatpak
    //    apps in flatpaks.txt. dot install puts back only those (each file is named after
    //    its app's Flatpak ID), so others (an app you since removed, one from elsewhere)
    //    aren't saved.
    if choices.chosen("desktop") {
        let _ = std::fs::remove_dir_all(out.join("autostart"));
        let flatpaks = std::fs::read_to_string(dir.join("flatpaks.txt")).unwrap_or_default();
        let mut files: Vec<PathBuf> = std::fs::read_dir(cfg.join("autostart"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "desktop") && p.is_file())
            .collect();
        files.sort();
        for f in files {
            let id = f.file_stem().unwrap_or_default().to_string_lossy();
            if flatpaks.lines().any(|l| l == id) {
                let _ = std::fs::create_dir_all(out.join("autostart"));
                let _ = std::fs::copy(
                    &f,
                    out.join("autostart").join(f.file_name().expect("a file")),
                );
            }
        }
    }

    // 1b. Brave Origin: only the settings crate::brave names (appearance, tabs, new tab
    //     page, languages, downloads, HTTPS mode, fonts, the defaults for every site,
    //     content filtering), not the rest of its Preferences or Local State: account, sync,
    //     open tabs, the per-site lists and the passwords' encryption key stay here.
    let prefs = cfg.join("BraveSoftware/Brave-Origin/Default/Preferences");
    if choices.chosen("app:brave-origin") && prefs.is_file() {
        // (The saved file goes in too: its search engine stays if this profile hasn't
        // picked one.)
        let saved = out.join("brave-settings.json");
        if let Ok(text) = brave::save(&prefs, Some(&saved), home) {
            let _ = replace(&saved, text.as_bytes());
        }
    }

    // 2. Default apps
    if choices.chosen("desktop")
        && let Ok(text) = std::fs::read_to_string(cfg.join("mimeapps.list"))
    {
        let _ = std::fs::write(out.join("mimeapps.list"), text.replace(&home_s, "@HOME@"));
    }

    // 2b. Display settings (scale, resolution, refresh rate): GNOME's monitors.xml. It
    //     names each screen by maker, model and serial number; the serial is left out (this
    //     repo is public), and dot install fills it in again from a connected screen of the
    //     same maker and model, so they're only ever used with this screen.
    if choices.chosen("desktop")
        && let Ok(text) = std::fs::read_to_string(cfg.join("monitors.xml"))
    {
        let serial = regex::Regex::new(r"<serial>[^<]*</serial>").expect("a regex");
        let _ = std::fs::write(
            out.join("monitors.xml"),
            serial
                .replace_all(&text, "<serial>@SERIAL@</serial>")
                .as_bytes(),
        );
    }

    // 3. qBittorrent: settings without cookies, window sizes or layout; plus custom themes
    if choices.chosen("pkg:qbittorrent") {
        let _ = std::fs::remove_dir_all(out.join("qBittorrent"));
        let conf = cfg.join("qBittorrent/qBittorrent.conf");
        if let Ok(text) = std::fs::read_to_string(&conf) {
            let _ = std::fs::create_dir_all(out.join("qBittorrent"));
            let _ = std::fs::write(
                out.join("qBittorrent/qBittorrent.conf"),
                qbittorrent(&text, &home_s),
            );
            let themes = cfg.join("qBittorrent/themes");
            if themes.is_dir() {
                copy_dir(&themes, &out.join("qBittorrent/themes"));
            }
        }
    }

    // 4. Obsidian: settings of the open vault (theme, appearance, which plugins are on),
    //    not the notes. Left out:
    //    - workspace*.json: only remembers open tabs and window layout.
    //    - plugins/: community plugins' program files (often megabytes) and their
    //      data.json, where plugins keep their own settings and sometimes API keys or
    //      sign-ins. This repo is public. community-plugins.json still lists them, so a new
    //      computer knows which to install from Settings → Community plugins.
    //    No vault on this computer (Obsidian never opened, or no notes repo yet): the saved
    //    settings stay as they are, so a new computer doesn't wipe them.
    let obsidian = home.join(".var/app/md.obsidian.Obsidian/config/obsidian/obsidian.json");
    if choices.chosen("notes")
        && let Some(vault) = open_vault(&obsidian)
    {
        let settings = vault.join(".obsidian");
        if settings.is_dir() {
            let _ = std::fs::remove_dir_all(out.join("obsidian"));
            let _ = std::fs::create_dir_all(out.join("obsidian"));
            copy_obsidian(&settings, &settings, &out.join("obsidian"));
        }
    }
}

/// The vault Obsidian has open (or, with none open, the first it knows).
fn open_vault(obsidian_json: &Path) -> Option<PathBuf> {
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(obsidian_json).ok()?).ok()?;
    let vaults: Vec<&serde_json::Value> = v.get("vaults")?.as_object()?.values().collect();
    let path = |v: &&serde_json::Value| v.get("path").and_then(|p| p.as_str()).map(PathBuf::from);
    let open = vaults
        .iter()
        .find(|v| v.get("open").is_some_and(|o| o.as_bool() == Some(true)))
        .and_then(path);
    open.or_else(|| vaults.first().and_then(path))
        .filter(|p| !p.as_os_str().is_empty())
}

fn copy_obsidian(root: &Path, dir: &Path, to: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        let Ok(kind) = e.file_type() else { continue };
        let rel = p.strip_prefix(root).expect("inside");
        if kind.is_dir() {
            if rel != Path::new("plugins") {
                copy_obsidian(root, &p, to);
            }
        } else if kind.is_file() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with("workspace") && name.ends_with(".json") {
                continue;
            }
            let dst = to.join(rel);
            let _ = std::fs::create_dir_all(dst.parent().expect("a folder"));
            let _ = std::fs::copy(&p, &dst);
        }
    }
}

/// qBittorrent's settings without its network and window sections, its window sizes and
/// layout, or anything that looks like a password, cookie or token; the home folder as
/// @HOME@.
fn qbittorrent(conf: &str, home: &str) -> String {
    const DROP_SECTIONS: &[&str] = &[
        "Network",
        "MainWindow",
        "OptionsDialog",
        "TorrentProperties",
    ];
    let drop_key = regex::Regex::new(
        r"(^Qt6\\|Size$|geometry|HeaderState|(?i:pass|cookie|token|secret|auth))",
    )
    .expect("a regex");
    let mut section: Option<String> = None;
    let mut out: Vec<String> = Vec::new();
    for line in conf.lines() {
        if line.len() > 2 && line.starts_with('[') && line.ends_with(']') {
            let name = &line[1..line.len() - 1];
            section = Some(name.to_owned());
            if !DROP_SECTIONS.contains(&name) {
                out.push(line.to_owned());
            }
            continue;
        }
        let dropped = section
            .as_deref()
            .is_some_and(|s| DROP_SECTIONS.contains(&s));
        let blank = line.trim().is_empty();
        if dropped || blank {
            if blank && out.last().is_some_and(|l| !l.is_empty()) {
                out.push(String::new());
            }
            continue;
        }
        let key = line.split('=').next().unwrap_or_default();
        if drop_key.is_match(key) {
            continue;
        }
        out.push(line.replace(home, "@HOME@"));
    }
    out.join("\n").trim().to_owned() + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emptied_extension_sections_go() {
        let dump = "[caffeine]\nindicator-position-max=3\n\n[blur]\nsigma=30\n\n[x]\nlast-version-installed=1\n";
        // (A header on the last line stays, as sed leaves it.)
        assert_eq!(extension_settings(dump), "[blur]\nsigma=30\n\n[x]\n");
    }

    #[test]
    fn qbittorrent_without_secrets_or_windows() {
        let conf = "[BitTorrent]\nSession\\Port=6881\nSession\\DefaultSavePath=/home/me/Downloads\n\n[Network]\nCookies=x\n\n[Preferences]\nWebUI\\Password_PBKDF2=x\nGeneral\\Locale=en\nMainWindow\\geometry=x\n";
        assert_eq!(
            qbittorrent(conf, "/home/me"),
            "[BitTorrent]\nSession\\Port=6881\nSession\\DefaultSavePath=@HOME@/Downloads\n\n[Preferences]\nGeneral\\Locale=en\n"
        );
    }
}
