//! git, the way dot uses it: always the git command (not a library), so the repo's hooks
//! (the secret check before a commit, the checks before a push) and signed commits work as
//! they do when you type git yourself.

use crate::style::Style;
use crate::ui::Change;
use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Stdio};

/// `git -C dir <args>`'s output, if it worked (quietly: its errors aren't shown).
pub fn output(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Did `git -C dir <args>` work (quietly)?
pub fn ok(dir: &Path, args: &[&str]) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// The commit it's on (HEAD).
pub fn head(dir: &Path) -> Option<String> {
    output(dir, &["rev-parse", "HEAD"]).map(|s| s.trim().to_owned())
}

/// Is it on a branch? (Not when set up from a release by an older bootstrap.sh.)
pub fn on_branch(dir: &Path) -> bool {
    ok(dir, &["symbolic-ref", "-q", "HEAD"])
}

/// Anything changed and not committed?
pub fn has_changes(dir: &Path) -> bool {
    output(dir, &["status", "--porcelain"]).is_some_and(|s| !s.trim().is_empty())
}

/// Files git couldn't put together (a merge or a stash that conflicts): they have both
/// versions in them, between <<<<<<< and >>>>>>>.
pub fn conflicts(dir: &Path) -> Vec<String> {
    output(
        dir,
        &[
            "-c",
            "core.quotePath=false",
            "diff",
            "--name-only",
            "--diff-filter=U",
        ],
    )
    .map(|s| s.lines().map(str::to_owned).collect())
    .unwrap_or_default()
}

/// The files a commit would take: changed since the last commit, and new ones git isn't
/// told to ignore. Sorted, each once.
pub fn changed_files(dir: &Path) -> Vec<String> {
    let mut files: Vec<String> = [
        &["-c", "core.quotePath=false", "diff", "--name-only", "HEAD"][..],
        &[
            "-c",
            "core.quotePath=false",
            "ls-files",
            "--others",
            "--exclude-standard",
        ],
    ]
    .iter()
    .filter_map(|args| output(dir, args))
    .flat_map(|out| out.lines().map(str::to_owned).collect::<Vec<_>>())
    .collect();
    files.sort();
    files.dedup();
    files
}

/// What a commit would take, as `git status --short` says it ("M  setup/x", "?? new").
pub fn status_short(dir: &Path) -> Vec<String> {
    output(dir, &["-c", "core.quotePath=false", "status", "--short"])
        .map(|s| s.lines().map(str::to_owned).collect())
        .unwrap_or_default()
}

/// The lines that changed in files git already has, as a diff with no context.
pub fn diff_head(dir: &Path) -> String {
    output(
        dir,
        &[
            "-c",
            "core.quotePath=false",
            "diff",
            "HEAD",
            "-U0",
            "--no-color",
            "--no-ext-diff",
        ],
    )
    .unwrap_or_default()
}

/// How many of a file's changed lines [`changes`] keeps.
pub const LINES_SHOWN: usize = 40;

/// The files a commit would take (`git status`, each new file on its own), with how many
/// lines each adds and removes, and with `lines`, the lines themselves (`git diff HEAD`).
/// Their names are their paths: see [`change_name`].
pub fn changes(dir: &Path, lines: bool) -> Vec<Change> {
    let status = output(dir, &["status", "--porcelain=v1", "-z", "-uall"]).unwrap_or_default();
    let numstat = output(dir, &["diff", "HEAD", "--numstat", "-z"]).unwrap_or_default();
    let diff = if lines { diff_head(dir) } else { String::new() };
    let counts = numstat_counts(&numstat);
    let mut by_file = diff_by_file(&diff);
    parse_status(&status)
        .into_iter()
        .map(|(path, new, gone)| {
            let (added, removed) = match counts.get(&path) {
                Some(c) => *c,
                // Not in git yet: every line is new.
                None if new => (
                    std::fs::read_to_string(dir.join(&path)).map_or(0, |t| t.lines().count()),
                    0,
                ),
                None => (0, 0),
            };
            Change {
                lines: by_file.remove(&path).unwrap_or_default(),
                name: path.clone(),
                path,
                new,
                gone,
                added,
                removed,
            }
        })
        .collect()
}

/// `git status --porcelain=v1 -z`: each file, and whether it's new or removed. A rename is
/// its new name (its old one follows it, and is skipped).
fn parse_status(z: &str) -> Vec<(String, bool, bool)> {
    let mut out = Vec::new();
    let mut entries = z.split('\0').filter(|e| !e.is_empty());
    while let Some(e) = entries.next() {
        let (Some(xy), Some(path)) = (e.get(..2), e.get(3..)) else {
            continue;
        };
        if xy.contains('R') || xy.contains('C') {
            entries.next();
        }
        out.push((
            path.to_owned(),
            xy == "??" || xy.starts_with('A'),
            xy.contains('D'),
        ));
    }
    out
}

/// `git diff --numstat -z`: path → (added, removed). A binary file's are 0. A rename is
/// under its new name.
fn numstat_counts(z: &str) -> BTreeMap<String, (usize, usize)> {
    let mut out = BTreeMap::new();
    let mut entries = z.split('\0');
    while let Some(e) = entries.next() {
        let mut parts = e.splitn(3, '\t');
        let (Some(a), Some(r), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let path = if path.is_empty() {
            entries.next(); // the old name
            entries.next().unwrap_or_default()
        } else {
            path
        };
        out.insert(
            path.to_owned(),
            (a.parse().unwrap_or(0), r.parse().unwrap_or(0)),
        );
    }
    out
}

/// A diff (`git diff -U0`) as each file's changed lines, "+…" or "-…", each cut to 200
/// characters, at most [`LINES_SHOWN`] a file.
fn diff_by_file(diff: &str) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut file: Option<String> = None;
    for line in diff.lines() {
        if let Some(rest) = line.strip_prefix("+++ ") {
            // git puts a tab after a name with a space in it.
            let name = rest.trim_end_matches('\t').trim_matches('"');
            file = name.strip_prefix("b/").map(str::to_owned);
            continue;
        }
        if line.starts_with("--- ") || line.starts_with("diff ") {
            continue;
        }
        let (Some(f), Some('+' | '-')) = (&file, line.chars().next()) else {
            continue;
        };
        out.entry(f.clone())
            .or_default()
            .push(line.chars().take(200).collect());
    }
    for lines in out.values_mut() {
        if lines.len() > LINES_SHOWN {
            let more = lines.len() - LINES_SHOWN;
            lines.truncate(LINES_SHOWN);
            lines.push(format!("… and {more} more lines"));
        }
    }
    out
}

/// What a changed file is, as people say it: "Default apps" for setup/apps/mimeapps.list,
/// "Desktop settings", "Dock". A note by its title ("Ideas" for Projects/Ideas.md), else
/// its file name ("check.rs").
pub fn change_name(path: &str, note: bool) -> String {
    let file = path.rsplit('/').next().unwrap_or(path);
    if note {
        return file.strip_suffix(".md").unwrap_or(file).to_owned();
    }
    let named = match path {
        "setup/apps/mimeapps.list" => "Default apps",
        "setup/desktop-settings.dconf" => "Desktop settings",
        "setup/gnome-desktop.dconf" => "Desktop look",
        "setup/gnome-shortcuts.dconf" => "Keyboard shortcuts",
        "setup/gnome-extensions.txt" => "GNOME extensions",
        "setup/gnome-extension-settings.dconf" => "GNOME extensions' settings",
        "setup/apt-packages.txt" => "Ubuntu apps",
        "setup/flatpaks.txt" => "Flathub apps",
        "setup/dev-packages.txt" => "Tools to build the dot app",
        "setup/dock-favorites.txt" => "Dock",
        "setup/vscode-extensions.txt" => "VS Code extensions",
        "setup/git-identity" => "Name and email for commits",
        "setup/apps/brave-settings.json" => "Brave settings",
        "setup/apps/claude-settings.json" => "Claude Code settings",
        "setup/apps/monitors.xml" => "Displays",
        p if p.starts_with("setup/apps/obsidian/") => "Obsidian settings",
        p if p.starts_with("setup/apps/qBittorrent/") => "qBittorrent settings",
        "setup/apps/storyteller/compose.yaml" => "Storyteller settings",
        p if p.starts_with("setup/wallpaper") => "Wallpaper",
        _ => file,
    };
    named.to_owned()
}

/// A commit message from the changed files: "Update desktop settings and bash config".
pub fn auto_message(files: &[String]) -> String {
    let mut areas: Vec<String> = Vec::new();
    for path in files {
        let area = area(path);
        if !areas.contains(&area) {
            areas.push(area);
        }
    }
    match areas.as_slice() {
        [] => "Update settings".into(),
        [a] => format!("Update {a}"),
        [a, b] => format!("Update {a} and {b}"),
        [a, b, c] => format!("Update {a}, {b} and {c}"),
        [a, b, rest @ ..] => format!("Update {a}, {b} and {} more", rest.len()),
    }
}

/// What part of the dotfiles a changed file is, for the commit message.
fn area(path: &str) -> String {
    let named = match path {
        "setup/vscode-extensions.txt" => "VS Code extensions",
        "setup/gnome-extensions.txt" | "setup/gnome-extension-settings.dconf" => "GNOME extensions",
        "setup/flatpaks.txt" => "Flatpak apps",
        "setup/apt-packages.txt" => "app list",
        "setup/dock-favorites.txt" => "dock",
        "setup/apps/brave-settings.json" => "Brave settings",
        "setup/apps/claude-settings.json" => "Claude Code settings",
        p if p.starts_with("setup/apps/") => "app settings",
        p if p.starts_with("setup/") => "desktop settings",
        p if p.starts_with("docs/") || p == "README.md" => "docs",
        p if p.starts_with(".github/") => "CI",
        p if p.ends_with(".sh")
            || p == "dot"
            || p.starts_with("scripts/")
            || p.starts_with(".githooks/") =>
        {
            "scripts"
        }
        p => match p.split_once('/') {
            Some((top, _)) => return format!("{top} config"),
            None => return p.to_owned(),
        },
    };
    named.to_owned()
}

/// A diff (`git diff -U0`) as the lines that changed, under each file's name, at most
/// `max` lines, then how to see the rest (`all`, a command). As lib.sh's did
/// diff_lines: each line cut to 110 characters.
pub fn diff_lines(diff: &str, max: usize, all: &str, s: &Style) -> Vec<String> {
    let (red, green) = if s.n.is_empty() {
        ("", "")
    } else {
        ("\x1b[31m", "\x1b[32m")
    };
    const SKIP: &[&str] = &[
        "index",
        "---",
        "+++",
        "@@",
        "new file",
        "deleted file",
        "similarity",
        "rename",
        "old mode",
        "new mode",
        "Only in",
    ];
    let cut = |line: &str| line.chars().skip(1).take(110).collect::<String>();
    let mut out = Vec::new();
    for line in diff.lines() {
        if line.starts_with("diff ") {
            let last = line.rsplit(' ').next().unwrap_or("");
            let file = last
                .strip_prefix("a/")
                .or_else(|| last.strip_prefix("b/"))
                .unwrap_or(last);
            out.push(format!("  {}{file}:{}", s.dim, s.n));
        } else if SKIP.iter().any(|p| line.starts_with(p)) {
            continue;
        } else if line.starts_with("Binary files") {
            out.push(format!("    {}(binary file){}", s.dim, s.n));
        } else if line.starts_with('-') {
            out.push(format!("    {red}- {}{}", cut(line), s.n));
        } else if line.starts_with('+') {
            out.push(format!("    {green}+ {}{}", cut(line), s.n));
        }
    }
    if out.len() > max {
        let more = out.len() - max;
        out.truncate(max);
        out.push(format!(
            "  {}… and {more} more lines ({all} to see all){}",
            s.dim, s.n
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_save_would_commit() {
        assert_eq!(
            parse_status(
                " M setup/x.dconf\0?? Projects/New idea.md\0R  b.txt\0a.txt\0 D gone.txt\0"
            ),
            vec![
                ("setup/x.dconf".into(), false, false),
                ("Projects/New idea.md".into(), true, false),
                ("b.txt".into(), false, false),
                ("gone.txt".into(), false, true),
            ]
        );
        let counts = numstat_counts(
            "6\t0\tsetup/apps/mimeapps.list\0-\t-\tpic.png\x001\t1\t\0old.txt\0new.txt\0",
        );
        assert_eq!(counts.get("setup/apps/mimeapps.list"), Some(&(6, 0)));
        assert_eq!(counts.get("pic.png"), Some(&(0, 0)));
        assert_eq!(counts.get("new.txt"), Some(&(1, 1)));
        let diff = "diff --git a/x b/x\nindex 1..2 100644\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-old\n+new\ndiff --git a/y b/y\n--- a/y\n+++ b/y\n@@ -0,0 +1,50 @@\n"
            .to_owned()
            + &"+line\n".repeat(50);
        let by = diff_by_file(&diff);
        assert_eq!(by["x"], vec!["-old", "+new"]);
        assert_eq!(by["y"].len(), LINES_SHOWN + 1);
        assert_eq!(
            by["y"].last().map(String::as_str),
            Some("… and 10 more lines")
        );
    }

    #[test]
    fn changes_by_their_names() {
        assert_eq!(
            change_name("setup/apps/mimeapps.list", false),
            "Default apps"
        );
        assert_eq!(
            change_name("setup/apps/obsidian/app.json", false),
            "Obsidian settings"
        );
        assert_eq!(
            change_name("crates/dot-core/src/ubuntu/check.rs", false),
            "check.rs"
        );
        assert_eq!(
            change_name("Projects/Dotfiles ideas.md", true),
            "Dotfiles ideas"
        );
        assert_eq!(change_name("diagram.png", true), "diagram.png");
    }

    fn msg(files: &[&str]) -> String {
        auto_message(&files.iter().map(|f| f.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn auto_messages() {
        assert_eq!(
            msg(&["setup/gnome-desktop.dconf", "setup/desktop-settings.dconf"]),
            "Update desktop settings"
        );
        assert_eq!(
            msg(&["bash/.bashrc", "setup/flatpaks.txt"]),
            "Update bash config and Flatpak apps"
        );
        assert_eq!(
            msg(&[
                "bash/.bashrc",
                "setup/flatpaks.txt",
                "setup/dock-favorites.txt",
                "README.md"
            ]),
            "Update bash config, Flatpak apps and 2 more"
        );
        assert_eq!(
            msg(&["setup/apps/brave-settings.json"]),
            "Update Brave settings"
        );
        assert_eq!(
            msg(&["setup/apps/claude-settings.json"]),
            "Update Claude Code settings"
        );
        assert_eq!(msg(&[]), "Update settings");
        assert_eq!(
            msg(&["bin/lib.sh", "dot", "LICENSE"]),
            "Update scripts and LICENSE"
        );
        assert_eq!(
            msg(&[".github/x.yml", "docs/a.md", "README.md"]),
            "Update CI and docs"
        );
    }

    #[test]
    fn diff_lines_shows_the_file_then_what_was_removed_and_added() {
        let diff = "diff --git a/setup/x.json b/setup/x.json\nindex 1..2 100644\n--- a/setup/x.json\n+++ b/setup/x.json\n@@ -1 +1 @@\n-\"font\": \"Arial\"\n+\"font\": \"Roboto\"\n";
        assert_eq!(
            diff_lines(diff, 10, "x", &Style::PLAIN),
            [
                "  setup/x.json:",
                "    - \"font\": \"Arial\"",
                "    + \"font\": \"Roboto\""
            ]
        );
    }

    #[test]
    fn diff_lines_cuts_a_long_change_and_says_how_to_see_all() {
        let diff = format!(
            "diff --git a/f b/f\n{}",
            (1..=60).map(|i| format!("+line {i}\n")).collect::<String>()
        );
        let out = diff_lines(&diff, 5, "git diff", &Style::PLAIN);
        assert_eq!(out.len(), 6);
        assert_eq!(out[5], "  … and 56 more lines (git diff to see all)");
    }

    #[test]
    fn diff_lines_of_nothing_is_nothing() {
        assert!(diff_lines("", 5, "x", &Style::PLAIN).is_empty());
    }

    #[test]
    fn diff_lines_binary_files_and_long_lines() {
        let long = format!("+{}", "x".repeat(200));
        let diff = format!(
            "diff --git a/i.png b/i.png\nBinary files a/i.png and b/i.png differ\n{long}\n"
        );
        let out = diff_lines(&diff, 10, "x", &Style::PLAIN);
        assert_eq!(out[1], "    (binary file)");
        assert_eq!(out[2].len(), "    + ".len() + 110);
    }
}
