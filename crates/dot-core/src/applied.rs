//! Which version of each saved setting this computer last applied (dot install) or saved (dot
//! push), so a save here can't undo one saved on another computer: a snapshot is written from
//! what this computer uses now, so while GitHub's newer version isn't applied here yet, the
//! snapshot is left out ([`crate::snapshot::write`]).
//!
//! A version is git's ID for the file (or folder) in the last commit: it's the same however
//! the commit got here (dot pull, git pull --rebase), and unsaved changes in setup/ don't
//! count. Kept in ~/.local/state/dotfiles/applied, a line for each: "<ID> <file>".

use crate::git;
use crate::paths::Paths;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The snapshots written whole from this computer, by their path in setup/. (The lists aren't
/// here: a save only adds to them. Nor are Obsidian's settings: they're only put into a vault
/// without any, and come with your notes otherwise.)
pub const UNITS: [&str; 11] = [
    "gnome-desktop.dconf",
    "gnome-shortcuts.dconf",
    "gnome-extension-settings.dconf",
    "desktop-settings.dconf",
    "dock-favorites.txt",
    "apps/autostart",
    "apps/mimeapps.list",
    "apps/monitors.xml",
    "apps/brave-settings.json",
    "apps/qBittorrent",
    crate::claude::SAVED,
];

/// The ones dot install's desktop step applies.
pub const DESKTOP: [&str; 5] = [UNITS[0], UNITS[1], UNITS[2], UNITS[3], UNITS[4]];

/// What each is, as people say it: "Desktop look, Dock".
pub fn names(units: &[&str]) -> String {
    let name = |u: &&str| match *u {
        "apps/autostart" => "Apps that start at login".to_owned(),
        "apps/qBittorrent" => "qBittorrent settings".to_owned(),
        u => git::change_name(&format!("setup/{u}"), false),
    };
    units.iter().map(name).collect::<Vec<_>>().join(", ")
}

type Versions = BTreeMap<String, String>;

fn file(paths: &Paths) -> PathBuf {
    paths.home.join(".local/state/dotfiles/applied")
}

/// Each one's version in the last commit ("none" if it isn't in it). None without a commit.
fn saved(paths: &Paths) -> Option<Versions> {
    let path = |u: &str| format!("setup/{u}");
    let units = UNITS.map(path);
    let mut args = vec!["ls-tree", "HEAD", "--"];
    args.extend(units.iter().map(String::as_str));
    let out = git::output(&paths.dotfiles, &args)?;
    let mut all: Versions = UNITS.map(|u| (u.to_owned(), "none".to_owned())).into();
    for line in out.lines() {
        // "100644 blob <ID>\tsetup/dock-favorites.txt"
        if let Some((what, path)) = line.split_once('\t')
            && let Some(id) = what.split(' ').nth(2)
            && let Some(unit) = path.strip_prefix("setup/")
        {
            all.insert(unit.to_owned(), id.to_owned());
        }
    }
    Some(all)
}

fn read(paths: &Paths) -> Versions {
    std::fs::read_to_string(file(paths))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once(' '))
        .map(|(id, unit)| (unit.to_owned(), id.to_owned()))
        .collect()
}

/// Written by a new file first, so one left half-written can't replace it. If it can't be, a
/// save asks to apply something again: nothing worse.
fn write(paths: &Paths, all: &Versions) {
    let text: String = all.iter().map(|(u, id)| format!("{id} {u}\n")).collect();
    let file = file(paths);
    let dir = file.parent().expect("a folder");
    let _ = std::fs::create_dir_all(dir);
    if let Ok(mut new) = tempfile::NamedTempFile::new_in(dir)
        && std::io::Write::write_all(&mut new, text.as_bytes()).is_ok()
    {
        let _ = new.persist(&file);
    }
}

/// This computer now uses the saved version of these.
pub fn record(paths: &Paths, units: &[&str]) {
    let Some(saved) = saved(paths) else { return };
    let was = read(paths);
    let mut now = was.clone();
    for u in units {
        if let Some(id) = saved.get(*u) {
            now.insert((*u).to_owned(), id.clone());
        }
    }
    if now != was {
        write(paths, &now);
    }
}

/// The ones whose saved version isn't the one this computer last applied or saved. One never
/// written down yet (the first time dot looks) counts as applied from here on. One that isn't
/// saved any more has nothing to apply.
pub fn waiting(paths: &Paths) -> Vec<&'static str> {
    let Some(saved) = saved(paths) else {
        return Vec::new();
    };
    let was = read(paths);
    let new: Vec<&str> = UNITS
        .into_iter()
        .filter(|u| !was.contains_key(*u))
        .collect();
    if !new.is_empty() {
        record(paths, &new);
    }
    UNITS
        .into_iter()
        .filter(|u| saved[*u] != "none" && was.get(*u).is_some_and(|id| *id != saved[*u]))
        .collect()
}

/// A save's commit, made by `commit`: what this computer was up to date with before it, it
/// still is after it.
pub fn through_a_commit<T>(paths: &Paths, commit: impl FnOnce() -> T) -> T {
    let waiting = waiting(paths);
    let out = commit();
    let rest: Vec<&str> = UNITS.into_iter().filter(|u| !waiting.contains(u)).collect();
    record(paths, &rest);
    out
}

/// Every file in a file or folder, with what's in it, by its path.
fn contents(at: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut todo = vec![at.to_path_buf()];
    while let Some(p) = todo.pop() {
        if p.is_dir() {
            let inside = std::fs::read_dir(&p).into_iter().flatten().flatten();
            todo.extend(inside.map(|e| e.path()));
        } else if let Ok(bytes) = std::fs::read(&p) {
            out.insert(p, bytes);
        }
    }
    out
}

/// When it was written, to see whether it was again.
fn stamp(at: &Path) -> Option<(u64, i64, i64)> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(at).ok()?;
    Some((m.ino(), m.mtime(), m.mtime_nsec()))
}

/// Runs `write`, which writes the snapshots into `dir`, then puts back the ones waiting to be
/// applied that it changed: those, for saying so.
pub fn keep_waiting<T>(
    paths: &Paths,
    dir: &Path,
    write: impl FnOnce() -> T,
) -> (T, Vec<&'static str>) {
    let before: Vec<_> = waiting(paths)
        .into_iter()
        .map(|u| (u, stamp(&dir.join(u)), contents(&dir.join(u))))
        .collect();
    let out = write();
    let mut kept = Vec::new();
    let mut same = Vec::new();
    for (u, written, was) in before {
        let at = dir.join(u);
        if contents(&at) == was {
            // Written from this computer, and no different: it's what this computer uses. (Not
            // written: this computer has no such settings to say so.)
            if stamp(&at) != written {
                same.push(u);
            }
            continue;
        }
        let _ = std::fs::remove_dir_all(&at).or_else(|_| std::fs::remove_file(&at));
        for (file, bytes) in was {
            let _ = std::fs::create_dir_all(file.parent().expect("a folder"));
            let _ = std::fs::write(file, bytes);
        }
        kept.push(u);
    }
    if !same.is_empty() {
        record(paths, &same);
    }
    (out, kept)
}
