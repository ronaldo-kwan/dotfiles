//! dot snapshot with a stand-in dconf (and no gsettings, flatpak or code): the desktop
//! settings written as before (full section names, @HOME@ for the home folder, an empty
//! folder not stopping it halfway). When dconf or gsettings fails, the saved files they make
//! left as they were. Obsidian's settings saved from the vault, and kept without one.
//! (parity_snapshot.rs compared it with scripts/snapshot.sh, byte for byte, before the script
//! went.)

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The repo this test runs in. (CARGO_MANIFEST_DIR as the test runs, not env!: a test binary
/// cargo reuses for another copy of the repo would look in that copy, maybe gone by then.)
fn repo() -> PathBuf {
    std::fs::canonicalize(
        PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo test sets it"))
            .join("../.."),
    )
    .unwrap()
}

/// Runs dot snapshot into a copy of setup/, with only these programs: a stand-in dconf
/// (this shell script), sort, cp and cat. Its exit code, and the copy.
fn snapshot(t: &Path, dconf: &str) -> (bool, PathBuf) {
    snapshot_with(t, dconf, None)
}

/// [`snapshot`], with a stand-in gsettings too (this shell script).
fn snapshot_with(t: &Path, dconf: &str, gsettings: Option<&str>) -> (bool, PathBuf) {
    let bin = t.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let stand_ins = [("dconf", Some(dconf)), ("gsettings", gsettings)];
    for (name, script) in stand_ins {
        let Some(script) = script else { continue };
        let f = bin.join(name);
        std::fs::write(&f, format!("#!/bin/sh\n{script}")).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    for p in ["sh", "sort", "cp", "cat"] {
        let real = String::from_utf8(
            Command::new("sh")
                .args(["-c", &format!("command -v {p}")])
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap();
        std::os::unix::fs::symlink(real.trim(), bin.join(p)).unwrap();
    }
    let setup = t.join("setup");
    let ok = Command::new("cp")
        .arg("-a")
        .arg(repo().join("setup"))
        .arg(&setup)
        .status()
        .unwrap()
        .success();
    assert!(ok);
    let home = t.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let out = common::dot()
        .arg("snapshot")
        .arg(&setup)
        .env("DOTFILES", repo())
        .env("HOME", &home)
        .env("PATH", &bin)
        .env_remove("DOTFILES_CHOICES")
        .env_remove("DOTFILES_SKIP")
        .output()
        .unwrap();
    (out.status.success(), setup)
}

#[test]
fn desktop_settings_as_dconf_has_them() {
    let t = tempfile::tempdir().unwrap();
    let home = t.path().join("home");
    // A setting in every folder, but none in the window shortcuts (an empty folder), and Backups
    // names a folder in the home folder. dot asks dconf for all of it at once (`dconf dump
    // /`), and each run is written down, to see that it was once.
    let mut tree = String::new();
    for folder in [
        "com/ubuntu/update-notifier",
        "desktop/interface",
        "desktop/wm/preferences",
        "desktop/sound",
        "desktop/notifications",
        "desktop/search-providers",
        "settings-daemon/plugins/media-keys",
        "settings-daemon/plugins/power",
        "shell/keybindings",
        "shell/extensions",
        "nautilus/preferences",
        "nautilus/list-view",
        "TextEditor",
    ] {
        let full = if folder.starts_with("com/") {
            folder.to_owned()
        } else {
            format!("org/gnome/{folder}")
        };
        let key = match folder {
            "com/ubuntu/update-notifier" => "show-livepatch-status-icon='v'",
            "desktop/notifications" => "show-in-lock-screen='v'",
            "TextEditor" => "style-scheme='v'",
            _ => "k=1",
        };
        tree += &format!("[{full}]\n{key}\n\n");
    }
    tree += "[org/gnome/mutter]\ndynamic-workspaces='v'\n\n";
    tree += "[org/gnome/shell]\nlast-selected-power-profile='v'\nremember-mount-password='v'\n\n";
    tree +=
        "[org/gnome/Ptyxis]\ndefault-profile-uuid='abc'\nfont-name='v'\nuse-system-font='v'\n\n";
    tree += "[org/gnome/Ptyxis/Profiles/abc]\npalette='catppuccin-mocha'\n\n";
    tree += &format!(
        "[org/gnome/deja-dup]\nexclude-list=['{home}/Videos']\nlast-run=x\n\n[org/gnome/deja-dup/drive]\nfolder=x\n\n",
        home = home.display()
    );
    tree += "[org/gtk/settings/file-chooser]\nk=1\n\n[org/gtk/gtk4/settings/file-chooser]\nk=1\n";
    let runs = t.path().join("dconf-runs");
    let dconf = format!(
        "echo \"$*\" >> '{runs}'\n[ \"$1 $2\" = \"dump /\" ] || exit 1\ncat <<'EOF'\n{tree}EOF\n",
        runs = runs.display()
    );
    let gsettings = "echo \"['ext@$3']\"\n";
    let (ok, setup) = snapshot_with(t.path(), &dconf, Some(gsettings));
    assert!(ok);
    let d = std::fs::read_to_string(setup.join("desktop-settings.dconf")).unwrap();
    assert!(d.starts_with("# More desktop settings:"), "{d}");
    // Full section names, and an empty folder doesn't stop it halfway.
    assert!(!d.contains("[org/gnome/desktop/wm/keybindings]"));
    assert!(d.contains("[org/gnome/shell/keybindings]\nk=1\n\n"));
    assert!(d.contains(
        "[org/gnome/shell]\nlast-selected-power-profile='v'\nremember-mount-password='v'\n\n"
    ));
    // Backups: the home folder as @HOME@, without what changes by itself.
    assert!(d.contains("[org/gnome/deja-dup]\nexclude-list=['@HOME@/Videos']\n\n[org/gnome/deja-dup/drive]\nfolder=x\n"), "{d}");
    assert!(!d.contains("last-run"));
    assert!(d.ends_with("# ptyxis-palette='catppuccin-mocha'\n"));
    let look = std::fs::read_to_string(setup.join("gnome-desktop.dconf")).unwrap();
    assert!(look.contains("[desktop/interface]\nk=1\n"));
    assert!(look.contains("[mutter]\ndynamic-workspaces='v'\n"));
    assert!(look.ends_with(
        "[shell]\nenabled-extensions=['ext@enabled-extensions']\ndisabled-extensions=['ext@disabled-extensions']\n"
    ));
    assert_eq!(std::fs::read_to_string(&runs).unwrap(), "dump /\n");
}

/// The snapshots dconf and gsettings make, and which of them each one's failure must leave
/// as it was.
const FROM_DCONF: [&str; 4] = [
    "gnome-desktop.dconf",
    "gnome-shortcuts.dconf",
    "gnome-extension-settings.dconf",
    "desktop-settings.dconf",
];
const FROM_GSETTINGS: [&str; 2] = ["gnome-desktop.dconf", "dock-favorites.txt"];

/// Bug (6b2ea3c): a failed read of the desktop settings replaced the saved ones. Invariant:
/// whichever of dconf and gsettings fails (or gives nothing), every snapshot made from it is
/// left as it was, byte for byte, nothing half-written is left beside it, dot snapshot
/// fails, and the snapshots that could be read are written. Counterexample (before): only
/// desktop-settings.dconf was kept, and gnome-desktop.dconf, the shortcuts, the extensions'
/// settings and the dock were written from nothing.
#[test]
fn a_failed_read_of_the_desktop_settings_leaves_them_as_they_were() {
    let works =
        "[ \"$1 $2\" = \"dump /\" ] || exit 1\nprintf '[org/gnome/desktop/interface]\\nk=1\\n'\n";
    let shell_works = "echo \"['a@b']\"\n";
    for (dconf, dconf_ok) in [(works, true), ("exit 1\n", false)] {
        for (gsettings, gsettings_ok) in [
            (shell_works, true),
            ("echo 'No such schema' >&2; exit 1\n", false),
            ("exit 0\n", false),
        ] {
            let t = tempfile::tempdir().unwrap();
            let (ok, setup) = snapshot_with(t.path(), dconf, Some(gsettings));
            let case = format!("dconf works: {dconf_ok}, gsettings works: {gsettings_ok}");
            assert_eq!(ok, dconf_ok && gsettings_ok, "{case}");
            let mut kept: Vec<&str> = Vec::new();
            if !dconf_ok {
                kept.extend(FROM_DCONF);
            }
            if !gsettings_ok {
                kept.extend(FROM_GSETTINGS);
            }
            for f in FROM_DCONF.iter().chain(&FROM_GSETTINGS) {
                let saved = std::fs::read(repo().join("setup").join(f)).unwrap();
                let now = std::fs::read(setup.join(f)).unwrap();
                assert_eq!(kept.contains(f), now == saved, "{f} ({case})");
                assert!(!setup.join(format!("{f}.new")).exists(), "{f}.new ({case})");
            }
        }
    }
}

/// Obsidian's settings in a vault's .obsidian folder, and the vault it's in, as obsidian.json
/// names it.
fn obsidian_home(home: &Path, vault: Option<&str>, files: &[(&str, &str)]) {
    let config = home.join(".var/app/md.obsidian.Obsidian/config/obsidian");
    std::fs::create_dir_all(&config).unwrap();
    let Some(vault) = vault else { return };
    let path = home.join(vault);
    std::fs::write(
        config.join("obsidian.json"),
        format!(
            r#"{{"vaults": {{"x": {{"path": "{}", "open": true}}}}}}"#,
            path.display()
        ),
    )
    .unwrap();
    for (f, text) in files {
        let f = path.join(".obsidian").join(f);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, text).unwrap();
    }
}

/// Every file in a folder, by its path inside it, with what's in it.
fn files_in(dir: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
    let mut out = std::collections::BTreeMap::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                todo.push(p);
            } else {
                let rel = p.strip_prefix(dir).unwrap().to_string_lossy().into_owned();
                out.insert(rel, std::fs::read(&p).unwrap());
            }
        }
    }
    out
}

/// Bug (51718e3): on a computer without a vault, dot save deleted the saved Obsidian
/// settings. Invariant: without a vault Obsidian knows (no obsidian.json, a vault that isn't
/// there, or one without settings), they're left exactly as they were, and with one, they're
/// its settings, without its open tabs (workspace*.json) or its plugins' files.
#[test]
fn obsidians_settings_come_from_the_vault_and_stay_without_one() {
    let saved = files_in(&repo().join("setup/apps/obsidian"));
    assert!(!saved.is_empty());
    for vault in [None, Some("gone"), Some("empty")] {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().join("home");
        obsidian_home(&home, vault, &[]);
        if vault == Some("empty") {
            std::fs::create_dir_all(home.join("empty")).unwrap();
        }
        let (_, setup) = snapshot(t.path(), "exit 0\n");
        assert_eq!(files_in(&setup.join("apps/obsidian")), saved, "{vault:?}");
    }
    let t = tempfile::tempdir().unwrap();
    let home = t.path().join("home");
    obsidian_home(
        &home,
        Some("notes"),
        &[
            ("app.json", "{}"),
            ("themes/T/theme.css", "a{}"),
            ("workspace.json", "{}"),
            ("workspace-mobile.json", "{}"),
            ("plugins/p/data.json", "{\"token\": 1}"),
        ],
    );
    let (_, setup) = snapshot(t.path(), "exit 0\n");
    let now: Vec<String> = files_in(&setup.join("apps/obsidian")).into_keys().collect();
    assert_eq!(now, ["app.json", "themes/T/theme.css"]);
}

/// Claude Code's settings: the whole ~/.claude/settings.json saved, home folder as @HOME@, and
/// one that isn't JSON leaves the saved copy as it was.
#[test]
fn claude_code_settings_saved_whole() {
    let t = tempfile::tempdir().unwrap();
    let claude = t.path().join("home/.claude");
    std::fs::create_dir_all(&claude).unwrap();
    let mine = format!(
        r#"{{"theme": "dark", "model": "opus", "statusLine": {{"type": "command", "command": "{}/bin/line"}}}}"#,
        t.path().join("home").display()
    );
    std::fs::write(claude.join("settings.json"), mine).unwrap();
    let (_, setup) = snapshot(t.path(), "exit 0\n");
    let saved: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(setup.join("apps/claude-settings.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        saved,
        serde_json::json!({"theme": "dark", "model": "opus",
                           "statusLine": {"type": "command", "command": "@HOME@/bin/line"}})
    );

    let t = tempfile::tempdir().unwrap();
    let claude = t.path().join("home/.claude");
    std::fs::create_dir_all(&claude).unwrap();
    std::fs::write(claude.join("settings.json"), "{half").unwrap();
    let (_, setup) = snapshot(t.path(), "exit 0\n");
    assert_eq!(
        std::fs::read(setup.join("apps/claude-settings.json")).ok(),
        std::fs::read(repo().join("setup/apps/claude-settings.json")).ok()
    );
}
