//! The snapshots in setup/: what's installed and how the desktop and apps are set up, read
//! from this computer, so dot push can save them and a new computer gets the same. Written
//! into a setup folder: the repo's own (dot push), or a temporary copy (dot check, to see
//! whether the saved ones are out of date). setup/apt-packages.txt is written by hand, so it
//! isn't touched here. With website choices (~/.config/dotfiles/choices), only the chosen
//! parts are refreshed: a computer with just the terminal mustn't overwrite the saved desktop
//! settings or apps.
//!
//! (scripts/snapshot.sh, dump-desktop-settings.sh and save-app-settings.sh did this before
//! the dot app.)

use crate::applied;
use crate::applist;
use crate::brave;
use crate::choices::Choices;
use crate::claude;
use crate::paths::Paths;
use crate::step::{have, output, unfill_home};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// All of dconf's settings, from one `dconf dump /`, read as `dconf dump <folder>` and
/// `dconf read <key>` would (the same text, for every folder and key: checked against them on
/// a real desktop). One dconf in place of two dozen. None if dconf couldn't be read.
pub struct Dconf {
    /// Each section: its full name without the brackets ("org/gnome/shell"), and its lines.
    sections: Vec<(String, Vec<String>)>,
}

impl Dconf {
    pub fn load() -> Option<Dconf> {
        output("dconf", &["dump", "/"]).map(|t| Dconf::parse(&t))
    }

    pub fn parse(dump: &str) -> Dconf {
        let mut sections: Vec<(String, Vec<String>)> = Vec::new();
        for l in dump.lines() {
            if l.len() >= 2 && l.starts_with('[') && l.ends_with(']') {
                sections.push((l[1..l.len() - 1].to_owned(), Vec::new()));
            } else if let Some((_, lines)) = sections.last_mut()
                && !l.is_empty()
            {
                lines.push(l.to_owned());
            }
        }
        Dconf { sections }
    }

    /// As `dconf dump <folder>` prints it: the folder's own keys under [/], each folder in
    /// it under its name from there.
    pub fn dump(&self, folder: &str) -> String {
        let rel = folder.trim_matches('/');
        let mut out = Vec::new();
        for (name, lines) in &self.sections {
            let shown = if name == rel {
                "/"
            } else if let Some(sub) = name.strip_prefix(rel).and_then(|n| n.strip_prefix('/'))
                && !rel.is_empty()
            {
                sub
            } else if rel.is_empty() {
                name
            } else {
                continue;
            };
            let mut block = format!("[{shown}]\n");
            for l in lines {
                block += l;
                block += "\n";
            }
            out.push(block);
        }
        out.join("\n")
    }

    /// As `dconf read <key>` prints it: the value and a new line, or nothing if it isn't set.
    pub fn read(&self, key: &str) -> String {
        let Some((folder, name)) = key.trim_start_matches('/').rsplit_once('/') else {
            return String::new();
        };
        self.sections
            .iter()
            .filter(|(s, _)| s == folder)
            .flat_map(|(_, lines)| lines)
            .find_map(|l| l.strip_prefix(name)?.strip_prefix('='))
            .map(|v| format!("{v}\n"))
            .unwrap_or_default()
    }
}

/// Writes `text` to `file` by a new file first, so one left half-written can't replace it.
fn replace(file: &Path, text: &[u8]) -> std::io::Result<()> {
    let new = PathBuf::from(format!("{}.new", file.display()));
    std::fs::write(&new, text)?;
    std::fs::rename(&new, file)
}

/// How [`write`] went.
#[derive(Debug)]
pub struct Written {
    /// Err if a snapshot couldn't be written (it's left as it was), saying which. The others
    /// are written anyway.
    pub result: Result<(), String>,
    /// Left as saved, because another computer's version isn't applied here yet
    /// ([`applied`]): by their path in setup/.
    pub waiting: Vec<&'static str>,
}

/// Writes every snapshot into `dir` (a setup folder), but those another computer changed that
/// aren't applied here yet.
pub fn write(paths: &Paths, dir: &Path) -> Written {
    if !dir.is_dir() {
        return Written {
            result: Err(format!("{} not found", dir.display())),
            waiting: Vec::new(),
        };
    }
    let (result, waiting) = applied::keep_waiting(paths, dir, || write_all(paths, dir));
    Written { result, waiting }
}

fn write_all(paths: &Paths, dir: &Path) -> Result<(), String> {
    let choices = Choices::load(&paths.choices_file());
    std::thread::scope(|scope| {
        // VS Code takes longest to answer (it starts Electron): asked first, alongside the
        // rest.
        let code = (have("code") && choices.chosen("app:code"))
            .then(|| scope.spawn(crate::step::vscode_extensions));
        let failed = write_the_rest(paths, &choices, dir);
        if let Some(Ok(Some(list))) = code.map(|c| c.join()) {
            let file = dir.join("vscode-extensions.txt");
            let saved = std::fs::read_to_string(&file).unwrap_or_default();
            let _ = replace(&file, vscode_lines(&list, &saved).as_bytes());
        }
        failed
    })
}

/// [`write`], all but VS Code's extensions. A setting that couldn't be read never replaces
/// a saved file: that file is left as it was, and Err says which.
fn write_the_rest(paths: &Paths, choices: &Choices, dir: &Path) -> Result<(), String> {
    let mut left: Vec<&str> = Vec::new();
    if have("flatpak") {
        flatpaks(dir);
    }
    if have("dconf") && choices.chosen("desktop") {
        match Dconf::load() {
            Some(d) => {
                let dump = |folder: &str| d.dump(folder);
                let shell = |key: &str| output("gsettings", &["get", "org.gnome.shell", key]);
                match gnome_desktop(dump, |key| d.read(key), shell) {
                    Some(text) => {
                        let _ = replace(&dir.join("gnome-desktop.dconf"), text.as_bytes());
                    }
                    None => left.push("gnome-desktop.dconf"),
                }
                let _ = replace(
                    &dir.join("gnome-shortcuts.dconf"),
                    dump("/org/gnome/settings-daemon/plugins/media-keys/").as_bytes(),
                );
                let _ = replace(
                    &dir.join("gnome-extension-settings.dconf"),
                    extension_settings(&dump("/org/gnome/shell/extensions/")).as_bytes(),
                );
                // Shortcuts, power, sound, Files, file dialogs, search order, backups, app
                // settings.
                let _ = replace(
                    &dir.join("desktop-settings.dconf"),
                    desktop_settings(&d, &paths.home).as_bytes(),
                );
            }
            None => left.extend(DESKTOP_FILES),
        }
    }
    // Apps that start at login, default apps, qBittorrent, Obsidian settings
    app_settings(paths, choices, dir);
    if have("gsettings") && choices.chosen("desktop") {
        match output("gsettings", &["get", "org.gnome.shell", "favorite-apps"]) {
            Some(dock) if !dock.trim().is_empty() => {
                let _ = replace(&dir.join("dock-favorites.txt"), dock.as_bytes());
            }
            _ => left.push("dock-favorites.txt"),
        }
    }
    if left.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "couldn't read the desktop settings, so left as they were: {}",
            left.iter()
                .map(|f| format!("setup/{f}"))
                .collect::<Vec<_>>()
                .join(", ")
        ))
    }
}

/// The snapshots made from dconf's settings.
const DESKTOP_FILES: [&str; 4] = [
    "gnome-desktop.dconf",
    "gnome-shortcuts.dconf",
    "gnome-extension-settings.dconf",
    "desktop-settings.dconf",
];

/// Flatpaks: what's installed, plus every saved one that isn't. Sorted as
/// `sort -u` sorts (by this computer's language), so the file doesn't change for nothing.
fn flatpaks(dir: &Path) {
    let Some(installed) = output("flatpak", &["list", "--app", "--columns=application"]) else {
        return; // left as it was
    };
    let file = dir.join("flatpaks.txt");
    let saved = std::fs::read_to_string(&file).unwrap_or_default();
    let all = flatpak_lines(&installed, &saved);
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

/// vscode-extensions.txt: the saved lines as they are, then the ones installed here that
/// aren't in it. Like the Flatpaks, a save never takes one off: it may just not be on this
/// computer yet. (VS Code doesn't mind capitals in an ID.)
fn vscode_lines(installed: &str, saved: &str) -> String {
    let known: Vec<String> = applist::lines(saved).map(|l| l.id.to_lowercase()).collect();
    let new = installed
        .lines()
        .map(str::trim)
        .filter(|id| !id.is_empty() && !known.contains(&id.to_lowercase()));
    saved.lines().chain(new).map(|l| format!("{l}\n")).collect()
}

/// flatpaks.txt's lines, before sorting: the apps installed here, every saved one that isn't
/// (not chosen or left off here, or saved on another computer and not installed here yet: a
/// save adds apps to the list, only you take one off), and the "-id" lines (kept off new
/// computers). Never an app kept off new computers, even if it's installed here. Each keeps its comment ("# Readest, e-book reader"), which
/// the Apps page and the website read for its name and what it does.
pub(crate) fn flatpak_lines(installed: &str, saved: &str) -> String {
    let off: std::collections::BTreeSet<&str> = applist::lines(saved)
        .filter(|l| l.off)
        .map(|l| l.id)
        .collect();
    let comments: std::collections::BTreeMap<&str, &str> = applist::lines(saved)
        .filter(|l| !l.comment.is_empty())
        .map(|l| (l.id, l.comment))
        .collect();
    // The same line for the same app every time, so sort -u keeps one.
    let line = |word: &str, id: &str| match comments.get(id) {
        Some(c) => format!("{word:<30} # {c}\n"),
        None => format!("{word}\n"),
    };
    let mut all = String::new();
    for id in installed.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if !off.contains(id) {
            all += &line(id, id);
        }
    }
    for l in applist::lines(saved) {
        if l.off {
            all += &line(&format!("-{}", l.id), l.id);
        } else if !off.contains(l.id) {
            all += &line(l.id, l.id);
        }
    }
    all
}

/// gnome-desktop.dconf: theme, icons, fonts, accent, dark mode, window buttons, workspaces,
/// and which GNOME extensions are on or off (Ubuntu's built-in ones too).
/// `shell`: `gsettings get org.gnome.shell <key>`, None if it couldn't be read. None then:
/// `key=` with no value is a file dconf load refuses, all of it.
fn gnome_desktop(
    dump: impl Fn(&str) -> String,
    read: impl Fn(&str) -> String,
    shell: impl Fn(&str) -> Option<String>,
) -> Option<String> {
    // The folder's name from /org/gnome/, where it's loaded: [/] is the folder itself, and
    // a folder inside it is named from there too (once, [sub] was loaded as /org/gnome/sub).
    let section = |path: &str, name: &str| {
        dump(path)
            .lines()
            .map(
                |l| match l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                    Some("/") => format!("[{name}]\n"),
                    Some(sub) => format!("[{name}/{sub}]\n"),
                    None => format!("{l}\n"),
                },
            )
            .collect::<String>()
    };
    let shell = |key: &str| {
        shell(key)
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    };
    let (enabled, disabled) = (shell("enabled-extensions")?, shell("disabled-extensions")?);
    let read = |key: &str| read(key).trim_end_matches('\n').to_owned();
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
    // Only when it's set: `key=` with no value is a file dconf load refuses, all of it.
    let workspaces = read("/org/gnome/mutter/dynamic-workspaces");
    if !workspaces.is_empty() {
        s += &format!("[mutter]\ndynamic-workspaces={workspaces}\n\n");
    }
    s += &format!("[shell]\nenabled-extensions={enabled}\ndisabled-extensions={disabled}\n");
    Some(s)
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
    let record = |l: &str| RECORDS.iter().any(|r| l.starts_with(&format!("{r}=")));
    sections(dump, str::to_owned, |l| !record(l)).join("\n")
}

/// A dconf dump's sections, each "[name]\n" (renamed by `name`) and its lines that `keep`
/// keeps, leaving out a section with none left: its name alone would be gone after dot
/// install loads it (once, an emptied last section kept its name, as sed did).
fn sections(dump: &str, name: impl Fn(&str) -> String, keep: impl Fn(&str) -> bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut keys = 0;
    for l in dump.lines() {
        if l.len() >= 2 && l.starts_with('[') && l.ends_with(']') {
            if keys == 0 {
                out.pop(); // the one before, if it was left empty
            }
            keys = 0;
            out.push(format!("[{}]\n", name(&l[1..l.len() - 1])));
        } else if !l.is_empty()
            && keep(l)
            && let Some(section) = out.last_mut()
        {
            keys += 1;
            *section += l;
            *section += "\n";
        }
    }
    if keys == 0 {
        out.pop();
    }
    out
}

/// One dconf folder with full section names, leaving out keys matching `skip` (and a
/// section left with none), then a blank line.
fn dump(d: &Dconf, path: &str, skip: Option<&str>) -> String {
    let skip = skip.map(|s| regex::Regex::new(&format!("^({s})=")).expect("a regex"));
    let rel = path.trim_start_matches('/').trim_end_matches('/');
    let name = |s: &str| {
        if s == "/" {
            rel.to_owned()
        } else {
            format!("{rel}/{s}")
        }
    };
    let keep = |l: &str| !skip.as_ref().is_some_and(|r| r.is_match(l));
    sections(&d.dump(path), name, keep).join("\n") + "\n"
}

/// Only these keys of one dconf folder (skipping ones that aren't set).
fn keys(d: &Dconf, path: &str, names: &[&str]) -> String {
    let rel = path.trim_start_matches('/').trim_end_matches('/');
    let mut out = String::new();
    for k in names {
        let v = d.read(&format!("{path}{k}"));
        let v = v.trim_end_matches('\n');
        if !v.is_empty() {
            out += &format!("{k}={v}\n");
        }
    }
    if out.is_empty() {
        String::new()
    } else {
        format!("[{rel}]\n{out}\n")
    }
}

/// desktop-settings.dconf: what isn't in gnome-desktop.dconf: window and screenshot
/// shortcuts, power, sound, Files, file dialogs, search order, backups, and a few app
/// settings. What GNOME remembers by itself (window sizes, last folders, timestamps) is left
/// out, since it shouldn't be copied to another computer.
fn desktop_settings(d: &Dconf, home: &Path) -> String {
    const DIALOG: &str = "window-size|window-position|sidebar-width|last-folder-uri";
    let mut s = String::new();
    s += "# More desktop settings: window and screenshot shortcuts, power, sound, Files,\n";
    s += "# file dialogs, search order, backups and app settings.\n";
    s += "# Load with: dconf load / < desktop-settings.dconf\n\n";
    // Window shortcuts (Super+W closes, Super+1-4 switches workspace, ...). maximize and
    // unmaximize are the Tiling Assistant extension's, so they're left out.
    s += &dump(
        d,
        "/org/gnome/desktop/wm/keybindings/",
        Some("maximize|unmaximize"),
    );
    // Shell shortcuts (screenshot, notification list, freeing Super+1-4)
    s += &dump(d, "/org/gnome/shell/keybindings/", None);
    s += &keys(
        d,
        "/org/gnome/shell/",
        &["last-selected-power-profile", "remember-mount-password"],
    );
    // Power (for example: never sleep when plugged in) and sound theme
    s += &dump(d, "/org/gnome/settings-daemon/plugins/power/", None);
    s += &dump(d, "/org/gnome/desktop/sound/", None);
    // Lock screen: notifications hidden on it (they're all there after unlocking)
    s += &keys(
        d,
        "/org/gnome/desktop/notifications/",
        &["show-in-lock-screen"],
    );
    // Files app view (list view and its columns), not its window size
    s += &dump(d, "/org/gnome/nautilus/preferences/", None);
    s += &dump(d, "/org/gnome/nautilus/list-view/", None);
    // Open/save dialogs (hidden files, columns, sorting), not their window size or position
    s += &dump(d, "/org/gtk/settings/file-chooser/", Some(DIALOG));
    s += &dump(d, "/org/gtk/gtk4/settings/file-chooser/", Some(DIALOG));
    // Search order in Activities
    s += &dump(d, "/org/gnome/desktop/search-providers/", None);
    // Backups (Déjà Dup): where and how often. Your Google sign-in is never stored here.
    // Connect it once in the Backups app. Folders left out of backups are saved as
    // @HOME@/..., so they fit any username.
    s += &unfill_home(
        &dump(
            d,
            "/org/gnome/deja-dup/",
            Some(
                "periodic-timestamp|prompt-check|nag-check|window-height|window-width|full-backup-[a-z-]*|last-[a-z-]*",
            ),
        ),
        home,
    );
    // Apps
    s += &keys(d, "/org/gnome/TextEditor/", &["style-scheme"]);
    s += &keys(d, "/org/gnome/Ptyxis/", &["use-system-font", "font-name"]);
    s += &keys(
        d,
        "/com/ubuntu/update-notifier/",
        &["show-livepatch-status-icon"],
    );
    // Ptyxis keeps its colours in a per-install profile, so dot install applies this to
    // whatever profile the new computer has.
    let uuid = d
        .read("/org/gnome/Ptyxis/default-profile-uuid")
        .replace('\'', "");
    let uuid = uuid.trim_end_matches('\n');
    if !uuid.is_empty() {
        let palette = d.read(&format!("/org/gnome/Ptyxis/Profiles/{uuid}/palette"));
        let palette = palette.trim_end_matches('\n');
        if !palette.is_empty() {
            s += &format!("# ptyxis-palette={palette}\n");
        }
    }
    s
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
/// @HOME@, so they work for any username, and dot install puts them back.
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
        let flatpaks =
            applist::words(&std::fs::read_to_string(dir.join("flatpaks.txt")).unwrap_or_default());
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
            if flatpaks.contains(id.as_ref()) {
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
        let had = home.join(".local/state/dotfiles/brave-extensions");
        if let Ok(text) = brave::save_here(&prefs, &saved, &had, home) {
            let _ = replace(&saved, text.as_bytes());
        }
    }

    // 2. Default apps
    if choices.chosen("desktop")
        && let Ok(text) = std::fs::read_to_string(cfg.join("mimeapps.list"))
    {
        let _ = std::fs::write(out.join("mimeapps.list"), unfill_home(&text, home));
    }

    // 2b. Display settings (scale, resolution, refresh rate): GNOME's monitors.xml. It
    //     names each screen by maker, model and serial number. The serial is left out (this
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

    // 3. qBittorrent: settings without cookies, window sizes or layout, plus custom themes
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

    // 3b. Claude Code's settings: the whole of ~/.claude/settings.json (crate::claude)
    if choices.chosen("claude-md")
        && let Some(text) = claude::snapshot(&claude::settings_file(home), home)
    {
        let _ = replace(&dir.join(claude::SAVED), text.as_bytes());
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
        && let Some(vault) = open_vault(&obsidian, &paths.vault)
    {
        let settings = vault.join(".obsidian");
        if settings.is_dir() {
            let _ = std::fs::remove_dir_all(out.join("obsidian"));
            let _ = std::fs::create_dir_all(out.join("obsidian"));
            copy_obsidian(&settings, &settings, &out.join("obsidian"));
        }
    }
}

/// Your notes' vault, if Obsidian knows it (whichever is open: another one's settings mustn't
/// replace its saved ones), else the one it has open, or the first it knows.
fn open_vault(obsidian_json: &Path, notes: &Path) -> Option<PathBuf> {
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(obsidian_json).ok()?).ok()?;
    let vaults: Vec<&serde_json::Value> = v.get("vaults")?.as_object()?.values().collect();
    let path = |v: &&serde_json::Value| v.get("path").and_then(|p| p.as_str()).map(PathBuf::from);
    if vaults.iter().filter_map(path).any(|p| p == notes) {
        return Some(notes.to_path_buf());
    }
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
/// layout, or anything that looks like a password, cookie or token, and the home folder as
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
        out.push(unfill_home(line, Path::new(home)));
    }
    out.join("\n").trim().to_owned() + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Another vault open in Obsidian doesn't take the place of your notes' saved settings.
    #[test]
    fn obsidians_settings_are_your_notes_vaults() {
        let t = tempfile::tempdir().unwrap();
        let list = t.path().join("obsidian.json");
        let text = r#"{"vaults": {"a": {"path": "/n"}, "b": {"path": "/work", "open": true}}}"#;
        std::fs::write(&list, text).unwrap();
        let open = |notes: &str| open_vault(&list, Path::new(notes)).unwrap();
        assert_eq!(open("/n"), Path::new("/n"));
        assert_eq!(open("/not-known"), Path::new("/work"));
    }

    /// A model of dconf: folder ("org/gnome/shell", no slashes at the ends) → key → value.
    type Tree = std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>;

    /// `dconf dump /` of a model.
    fn dump_all(t: &Tree) -> String {
        t.iter()
            .filter(|(_, keys)| !keys.is_empty())
            .map(|(f, keys)| {
                let mut s = format!("[{f}]\n");
                for (k, v) in keys {
                    s += &format!("{k}={v}\n");
                }
                s
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// `dconf load <at> < text` into a model: Err, loading nothing, if a value is empty
    /// (dconf can't parse it) or a key is outside any section.
    fn load(t: &mut Tree, at: &str, text: &str) -> Result<(), String> {
        let base = at.trim_matches('/');
        let mut section: Option<String> = None;
        let mut new = Vec::new();
        for l in text.lines() {
            if l.is_empty() || l.starts_with('#') {
                continue;
            }
            if l.starts_with('[') && l.ends_with(']') {
                let name = l[1..l.len() - 1].trim_matches('/');
                section = Some(match (base.is_empty(), name.is_empty()) {
                    (_, true) => base.to_owned(),
                    (true, false) => name.to_owned(),
                    (false, false) => format!("{base}/{name}"),
                });
            } else {
                let (k, v) = l.split_once('=').ok_or(format!("not a key: {l}"))?;
                if v.is_empty() {
                    return Err(format!("{k}: no value"));
                }
                let f = section.clone().ok_or(format!("{k}: outside a section"))?;
                new.push((f, k.to_owned(), v.to_owned()));
            }
        }
        for (f, k, v) in new {
            t.entry(f).or_default().insert(k, v);
        }
        Ok(())
    }

    const HOME: &str = "/home/me";

    /// The snapshot files of a model desktop, as `write` makes them.
    fn snapshot_of(t: &Tree) -> Vec<(&'static str, String)> {
        let d = Dconf::parse(&dump_all(t));
        let shell = |key: &str| {
            Some(
                t.get("org/gnome/shell")
                    .and_then(|k| k.get(key).cloned())
                    .unwrap_or_else(|| "@as []".into()),
            )
        };
        vec![
            (
                "gnome-desktop.dconf",
                gnome_desktop(|f| d.dump(f), |k| d.read(k), shell).expect("read"),
            ),
            (
                "gnome-shortcuts.dconf",
                d.dump("/org/gnome/settings-daemon/plugins/media-keys/"),
            ),
            (
                "gnome-extension-settings.dconf",
                extension_settings(&d.dump("/org/gnome/shell/extensions/")),
            ),
            (
                "desktop-settings.dconf",
                desktop_settings(&d, Path::new(HOME)),
            ),
        ]
    }

    /// What dot install does with them on a new computer (nothing set yet): each loaded
    /// where crate::install::DCONF_FILES says, @HOME@ filled in, and the terminal's colours
    /// put in a new Ptyxis profile.
    fn installed(files: &[(&str, String)]) -> Result<Tree, String> {
        let mut t = Tree::new();
        for (file, at) in crate::install::DCONF_FILES {
            let text = &files.iter().find(|(f, _)| f == file).expect("a snapshot").1;
            load(&mut t, at, &crate::step::fill_home(text, Path::new(HOME)))?;
        }
        let desktop = &files
            .iter()
            .find(|(f, _)| *f == "desktop-settings.dconf")
            .unwrap()
            .1;
        if let Some(p) = desktop
            .lines()
            .find_map(|l| l.strip_prefix("# ptyxis-palette="))
        {
            let uuid = "0123456789abcdef0123456789abcdef";
            t.entry("org/gnome/Ptyxis".into())
                .or_default()
                .insert("default-profile-uuid".into(), format!("'{uuid}'"));
            t.entry(format!("org/gnome/Ptyxis/Profiles/{uuid}"))
                .or_default()
                .insert("palette".into(), p.to_owned());
        }
        Ok(t)
    }

    mod round_trip {
        use super::*;
        use proptest::prelude::*;

        /// A desktop's settings: folders the snapshots read (and folders inside them, and
        /// ones they don't read), keys they keep and keys they leave out, and values with
        /// the home folder in them.
        fn desktop() -> impl Strategy<Value = Tree> {
            let folder = prop_oneof![
                Just("org/gnome/desktop/interface"),
                Just("org/gnome/desktop/interface/sub"),
                Just("org/gnome/desktop/wm/preferences"),
                Just("org/gnome/desktop/wm/keybindings"),
                Just("org/gnome/mutter"),
                Just("org/gnome/shell"),
                Just("org/gnome/shell/keybindings"),
                Just("org/gnome/shell/extensions/caffeine"),
                Just("org/gnome/shell/extensions/blur/panel"),
                Just("org/gnome/settings-daemon/plugins/media-keys"),
                Just("org/gnome/settings-daemon/plugins/media-keys/custom0"),
                Just("org/gnome/settings-daemon/plugins/power"),
                Just("org/gnome/desktop/sound"),
                Just("org/gnome/desktop/notifications"),
                Just("org/gnome/nautilus/preferences"),
                Just("org/gtk/gtk4/settings/file-chooser"),
                Just("org/gnome/deja-dup"),
                Just("org/gnome/deja-dup/drive"),
                Just("org/gnome/Ptyxis"),
                Just("org/gnome/Ptyxis/Profiles/abc"),
                Just("org/gnome/TextEditor"),
                Just("com/ubuntu/update-notifier"),
                Just("org/gnome/other-app"),
            ];
            let key = prop_oneof![
                Just("k"),
                Just("color-scheme"),
                Just("dynamic-workspaces"),
                Just("enabled-extensions"),
                Just("maximize"),
                Just("last-selected-power-profile"),
                Just("show-in-lock-screen"),
                Just("window-size"),
                Just("last-run"),
                Just("exclude-list"),
                Just("indicator-position-max"),
                Just("last-version-installed"),
                Just("default-profile-uuid"),
                Just("palette"),
                Just("font-name"),
                Just("style-scheme"),
                Just("show-livepatch-status-icon"),
            ];
            let value = prop_oneof![
                Just("1".to_owned()),
                Just("true".to_owned()),
                Just("'abc'".to_owned()),
                Just("uint32 5".to_owned()),
                Just("['a', 'b']".to_owned()),
                Just(format!("['{HOME}/Videos', '$TRASH']")),
                Just(format!("'{HOME}/x'")),
            ];
            proptest::collection::btree_map(
                folder.prop_map(str::to_owned),
                proptest::collection::btree_map(key.prop_map(str::to_owned), value, 1..4),
                0..10,
            )
        }

        proptest! {
            #![proptest_config(crate::cases(128))]
            /// The snapshots are the same each time for the same desktop, and a new
            /// computer that dot install sets up from them gives the same snapshots back:
            /// nothing saved is lost or moved on the way, and dot check there finds them
            /// up to date.
            #[test]
            fn snapshots_round_trip_through_dot_install(t in desktop()) {
                let first = snapshot_of(&t);
                prop_assert_eq!(&first, &snapshot_of(&t));
                let there = installed(&first).map_err(TestCaseError::fail)?;
                prop_assert_eq!(snapshot_of(&there), first);
            }

            /// One `dconf dump /` answers every `dconf read` the snapshots made.
            #[test]
            fn one_dump_reads_every_key(t in desktop(), folder in "[a-z/]{0,12}", key in "[a-z]{1,3}") {
                let d = Dconf::parse(&dump_all(&t));
                for (f, keys) in &t {
                    for (k, v) in keys {
                        prop_assert_eq!(d.read(&format!("/{f}/{k}")), format!("{v}\n"));
                    }
                }
                let unset = t.get(folder.trim_matches('/')).is_none_or(|k| !k.contains_key(&key));
                if unset {
                    prop_assert_eq!(d.read(&format!("/{}/{key}", folder.trim_matches('/'))), "");
                }
            }

            /// Invariant: every gnome-desktop.dconf written is one dconf load takes, whatever
            /// gsettings answers. Counterexample (before): when gsettings couldn't read GNOME
            /// Shell's extension lists (no such schema, say), the file said
            /// `enabled-extensions=` with no value, and dconf load refuses all of such a
            /// file. Now there's no file then (the saved one stays), and otherwise the lists
            /// as gsettings gave them.
            #[test]
            fn the_desktop_look_is_always_loadable(
                t in desktop(),
                enabled in proptest::option::of(prop_oneof![Just(String::new()), Just("\n".to_owned()), Just("@as []\n".to_owned()), Just("['a@b', 'c@d']\n".to_owned())]),
                disabled in proptest::option::of(prop_oneof![Just(String::new()), Just("@as []\n".to_owned()), Just("['e@f']".to_owned())]),
            ) {
                let d = Dconf::parse(&dump_all(&t));
                let shell = |key: &str| match key {
                    "enabled-extensions" => enabled.clone(),
                    _ => disabled.clone(),
                };
                let read = [&enabled, &disabled].iter().all(|v| v.as_deref().is_some_and(|v| !v.trim().is_empty()));
                match gnome_desktop(|f| d.dump(f), |k| d.read(k), shell) {
                    None => prop_assert!(!read),
                    Some(text) => {
                        prop_assert!(read);
                        let mut there = Tree::new();
                        load(&mut there, "/org/gnome/", &text).map_err(TestCaseError::fail)?;
                        let shell = &there["org/gnome/shell"];
                        prop_assert_eq!(&shell["enabled-extensions"], enabled.as_deref().unwrap().trim());
                        prop_assert_eq!(&shell["disabled-extensions"], disabled.as_deref().unwrap().trim());
                    }
                }
            }

            /// Bug (6b2ea3c): a dconf folder with nothing in it stopped the desktop
            /// settings there, and what came after it was never saved. Whichever folders
            /// are empty, every key the snapshot keeps is in it.
            #[test]
            fn an_empty_folder_doesnt_stop_the_desktop_settings(t in desktop()) {
                let d = Dconf::parse(&dump_all(&t));
                let out = desktop_settings(&d, Path::new(HOME));
                for (folder, keys) in &t {
                    if folder == "org/gnome/shell/keybindings" || folder == "org/gnome/desktop/sound" {
                        for (k, v) in keys {
                            prop_assert!(out.contains(&format!("[{folder}]\n")), "{}", out);
                            prop_assert!(out.contains(&format!("{k}={v}\n")), "{}", out);
                        }
                    }
                }
            }
        }
    }

    /// On a computer with dconf: one `dconf dump /`, sliced, gives what `dconf dump <folder>`
    /// and `dconf read <key>` give, for the first few folders and keys it has. (Read only.
    /// With no settings, as in GitHub's checks, there's nothing to compare.)
    #[test]
    fn one_dump_answers_as_dconf_itself_does() {
        let Some(d) = Dconf::load() else { return };
        for (folder, lines) in d.sections.iter().take(25) {
            let path = format!("/{folder}/");
            assert_eq!(
                output("dconf", &["dump", &path]).unwrap(),
                d.dump(&path),
                "{path}"
            );
            if let Some((k, _)) = lines.first().and_then(|l| l.split_once('=')) {
                let key = format!("{path}{k}");
                assert_eq!(
                    output("dconf", &["read", &key]).unwrap(),
                    d.read(&key),
                    "{key}"
                );
            }
        }
    }

    #[test]
    fn a_save_adds_vscode_extensions_and_never_drops_one() {
        let saved = "a.Theme\n# mine\nb.not-here-yet  # soon\n-c.off\n";
        assert_eq!(
            vscode_lines("a.theme\nc.off\nd.new\n", saved),
            "a.Theme\n# mine\nb.not-here-yet  # soon\n-c.off\nd.new\n"
        );
        // None here (a new computer): the list as it was. None saved: what's here.
        assert_eq!(vscode_lines("", saved), saved);
        assert_eq!(vscode_lines("a.b\nc.d\n", ""), "a.b\nc.d\n");
    }

    #[test]
    fn login_apps_are_kept_for_flatpaks_with_a_comment() {
        let t = tempfile::tempdir().unwrap();
        let paths = Paths {
            home: t.path().join("home"),
            dotfiles: t.path().join("d"),
            vault: t.path().join("v"),
        };
        let (login, setup) = (paths.home.join(".config/autostart"), paths.setup());
        std::fs::create_dir_all(&login).unwrap();
        std::fs::create_dir_all(&setup).unwrap();
        for id in ["org.a.Named", "org.b.Plain", "org.c.Off", "org.d.Gone"] {
            std::fs::write(login.join(format!("{id}.desktop")), "x").unwrap();
        }
        let list = "org.a.Named   # Named, does a thing\norg.b.Plain\n-org.c.Off\n";
        std::fs::write(setup.join("flatpaks.txt"), list).unwrap();
        app_settings(&paths, &Choices::from("desktop", "", None), &setup);
        let mut kept: Vec<_> = std::fs::read_dir(setup.join("apps/autostart"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        kept.sort();
        assert_eq!(kept, ["org.a.Named.desktop", "org.b.Plain.desktop"]);
    }

    #[test]
    fn emptied_extension_sections_go() {
        let dump = "[caffeine]\nindicator-position-max=3\n\n[blur]\nsigma=30\n\n[x]\nlast-version-installed=1\n";
        // (A last section left empty goes too: once, its name stayed, as sed left it.)
        assert_eq!(extension_settings(dump), "[blur]\nsigma=30\n");
    }

    mod qbittorrent_secrets {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #![proptest_config(crate::cases(96))]
            /// This repo is public: whatever qBittorrent keeps, no key that looks like a
            /// password, cookie, token, secret or sign-in reaches setup/, in any section or
            /// letter case, and the home folder is saved as @HOME@.
            #[test]
            fn no_secret_is_saved(
                lines in proptest::collection::vec(prop_oneof![
                    "\\[[A-Za-z]{1,8}\\]",
                    ("[A-Za-z\\\\]{0,6}", prop_oneof![Just("Password"), Just("pass"), Just("COOKIE"), Just("ApiToken"), Just("secret"), Just("Auth"), Just("Port"), Just("Locale")], "[A-Za-z]{0,4}", "[ -~]{0,10}")
                        .prop_map(|(a, k, b, v)| format!("{a}{k}{b}={v}")),
                    Just("Session\\DefaultSavePath=/home/me/Downloads".to_owned()),
                    Just(String::new()),
                ], 0..12),
            ) {
                let out = qbittorrent(&lines.join("\n"), "/home/me");
                static PRIVATE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
                    regex::Regex::new(r"(?i)pass|cookie|token|secret|auth").unwrap()
                });
                for l in out.lines() {
                    let key = l.split('=').next().unwrap_or_default();
                    prop_assert!(l.starts_with('[') || !PRIVATE.is_match(key), "{}", out);
                    prop_assert!(!l.contains("/home/me/"), "{}", out);
                }
            }
        }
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
