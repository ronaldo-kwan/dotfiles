//! dot snapshot with a stand-in dconf (and no gsettings, flatpak or code): the desktop
//! settings written as before (full section names, @HOME@ for the home folder, an empty
//! folder not stopping it halfway), and when dconf fails, the saved ones left as they were.
//! (parity_snapshot.rs compared it with scripts/snapshot.sh, byte for byte, before the script
//! went.)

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
/// (this shell script), sort and cp. Its exit code, and the copy.
fn snapshot(t: &Path, dconf: &str) -> (bool, PathBuf) {
    let bin = t.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let f = bin.join("dconf");
    std::fs::write(&f, format!("#!/bin/sh\n{dconf}")).unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
    for p in ["sh", "sort", "cp"] {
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
    let out = Command::new(env!("CARGO_BIN_EXE_dot"))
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
    // names a folder in the home folder.
    let dconf = format!(
        r#"case "$1 $2" in
  "dump /org/gnome/desktop/wm/keybindings/") exit 0 ;;
  "dump /org/gnome/deja-dup/") printf '[/]\nexclude-list=[%s]\nlast-run=x\n\n[drive]\nfolder=x\n' "'{home}/Videos'" ;;
  dump*) printf '[/]\nk=1\n' ;;
  "read /org/gnome/Ptyxis/default-profile-uuid") echo "'abc'" ;;
  "read /org/gnome/Ptyxis/Profiles/abc/palette") echo "'catppuccin-mocha'" ;;
  read*) echo "'v'" ;;
esac
"#,
        home = home.display()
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
