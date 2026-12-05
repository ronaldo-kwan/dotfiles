//! dot snapshot with a stand-in dconf (and no gsettings, flatpak or code): the desktop
//! settings written as before (full section names, @HOME@ for the home folder, an empty
//! folder not stopping it halfway), and when dconf fails, the saved ones left as they were.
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
    let bin = t.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let f = bin.join("dconf");
    std::fs::write(&f, format!("#!/bin/sh\n{dconf}")).unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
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
    // A setting in every folder, but none in the window shortcuts (an empty folder); Backups
    // names a folder in the home folder. dot asks dconf for all of it at once (`dconf dump
    // /`); each run is written down, to see that it was once.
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
    let (ok, setup) = snapshot(t.path(), &dconf);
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
    assert_eq!(std::fs::read_to_string(&runs).unwrap(), "dump /\n");
}

#[test]
fn a_failed_read_of_the_desktop_settings_leaves_them_as_they_were() {
    let t = tempfile::tempdir().unwrap();
    let (ok, setup) = snapshot(t.path(), "exit 1\n");
    assert!(!ok);
    let saved = std::fs::read(repo().join("setup/desktop-settings.dconf")).unwrap();
    assert_eq!(
        std::fs::read(setup.join("desktop-settings.dconf")).unwrap(),
        saved
    );
    assert!(!setup.join("desktop-settings.dconf.new").exists());
}

/// Claude Code's settings: the whole ~/.claude/settings.json saved, home folder as @HOME@;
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
