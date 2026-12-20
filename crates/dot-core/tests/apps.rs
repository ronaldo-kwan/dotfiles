//! dot apps: every app from its maker with its packages (for dot check),
//! the login screen's look, and update sources checked against the maker's key (local keys and file:// sources, so no network). The
//! last test is a dry run on this computer, over the network, where no step may fail:
//! cargo test -p dot-core --test apps -- --ignored

mod common;

use common::repo;
use dot_core::apps::{self, Apps};
use dot_core::choices::Choices;
use dot_core::paths::Paths;
use dot_core::root::Root;
use dot_core::step::Ctx;
use dot_core::ui::{Event, Outcome, Recorder};
use std::path::{Path, PathBuf};
use std::process::Command;

fn paths() -> Paths {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    Paths {
        dotfiles: repo(),
        vault: home.join("Documents/Obsidian Vault"),
        home,
    }
}

#[test]
fn every_app_from_its_maker_has_its_parts() {
    // So dot check knows each one's packages.
    let choices: Vec<&str> = apps::entries()
        .iter()
        .map(|e| e.choice)
        .filter(|c| c.starts_with("app:") && !apps::IN_DOCKER.contains(c))
        .collect();
    let parts: Vec<&str> = apps::APP_PARTS.iter().map(|(c, _)| *c).collect();
    assert_eq!(choices, parts);
    for (choice, packages) in apps::APP_PARTS {
        assert!(!packages.is_empty(), "{choice}");
    }
    // The ones in Docker are dot apps' own too.
    for word in apps::IN_DOCKER {
        assert!(apps::entries().iter().any(|e| e.choice == *word), "{word}");
    }
}

#[test]
fn every_desktop_settings_file_is_in_setup() {
    for (file, _) in dot_core::install::DCONF_FILES {
        assert!(repo().join("setup").join(file).is_file(), "{file}");
    }
}

#[test]
fn the_login_screen_gets_the_desktops_look() {
    let (p, c, ui) = (paths(), Choices::default(), Recorder::default());
    let ctx = Ctx {
        paths: &p,
        choices: &c,
        ui: &ui,
        dry_run: true,
    };
    let root = Root::new(true);
    let t = tempfile::tempdir().unwrap();
    let a = Apps::new(&ctx, &root, t.path().into());
    let settings = a.login_settings();
    assert!(settings.contains(
        "[com/ubuntu/login-screen]\nbackground-picture-uri='file:///usr/share/backgrounds/dotfiles/login-blurred.jpg'\nbackground-size='cover'\n"
    ));
    // The desktop's dark theme, accent colour and font, as saved.
    let desktop = std::fs::read_to_string(repo().join("setup/gnome-desktop.dconf")).unwrap();
    for key in ["color-scheme=", "accent-color=", "font-name="] {
        let saved = desktop
            .lines()
            .skip_while(|l| *l != "[desktop/interface]")
            .find(|l| l.starts_with(key))
            .unwrap();
        assert!(settings.contains(&format!("{saved}\n")), "{key}");
    }
    if Path::new("/usr/share/dconf/profile/gdm").exists() {
        let profile = a.login_profile();
        assert!(profile.starts_with("# Written by ~/dotfiles"));
        assert!(profile.lines().any(|l| l == "system-db:gdm"));
    }
}

/// Makes a key (in its own gpg folder) and returns its file and fingerprint.
fn key(gnupg: &Path, who: &str) -> (PathBuf, String) {
    let gpg = |args: &[&str]| {
        Command::new("gpg")
            .arg("--homedir")
            .arg(gnupg)
            .args(["--batch", "--yes", "--quiet", "--passphrase", ""])
            .args(args)
            .output()
            .unwrap()
    };
    let uid = format!("Test {who} <{who}@test.invalid>");
    assert!(
        gpg(&["--quick-gen-key", &uid, "ed25519", "sign", "never"])
            .status
            .success()
    );
    let file = gnupg.parent().unwrap().join(format!("key-{who}.gpg"));
    let exported = gpg(&["--export", &format!("{who}@test.invalid")]);
    std::fs::write(&file, exported.stdout).unwrap();
    let shown = gpg(&["--show-keys", "--with-colons", file.to_str().unwrap()]);
    let fpr = String::from_utf8_lossy(&shown.stdout)
        .lines()
        .find(|l| l.starts_with("fpr:"))
        .unwrap()
        .split(':')
        .nth(9)
        .unwrap()
        .to_owned();
    (file, fpr)
}

/// A file:// update source whose InRelease has a binary signature in a text frame, as Claude
/// Desktop's had from December 2026: gpgv refuses the file as it is, apt checks the signature
/// against the text and trusts it. `text`: what the frame holds (the signed text, else).
fn binary_inrelease(
    root: &Path,
    gnupg: &Path,
    name: &str,
    who: &str,
    text: Option<&str>,
) -> String {
    let dists = root.join(name).join("dists/s");
    std::fs::create_dir_all(&dists).unwrap();
    let signed = dists.join("signed");
    std::fs::write(&signed, "Suite: s\nOrigin: T").unwrap();
    let out = Command::new("gpg")
        .arg("--homedir")
        .arg(gnupg)
        .args([
            "--batch",
            "--quiet",
            "--armor",
            "--detach-sign",
            "--local-user",
        ])
        .arg(format!("{who}@test.invalid"))
        .arg("--output")
        .arg("-")
        .arg(&signed)
        .output()
        .unwrap();
    assert!(out.status.success());
    std::fs::remove_file(&signed).unwrap();
    let file = format!(
        "-----BEGIN PGP SIGNED MESSAGE-----\nHash: SHA512\n\n{}\n{}",
        text.unwrap_or("Suite: s\nOrigin: T"),
        String::from_utf8_lossy(&out.stdout)
    );
    std::fs::write(dists.join("InRelease"), file).unwrap();
    format!("file://{}", root.join(name).display())
}

/// A file:// update source with a Release signed by `who`: inside (InRelease) or beside it.
fn source(root: &Path, gnupg: &Path, name: &str, who: &str, inline: bool) -> String {
    let dists = root.join(name).join("dists/s");
    std::fs::create_dir_all(&dists).unwrap();
    std::fs::write(dists.join("Release"), "Suite: s\n").unwrap();
    let sign = |args: &[&str]| {
        let ok = Command::new("gpg")
            .arg("--homedir")
            .arg(gnupg)
            .args([
                "--batch",
                "--yes",
                "--quiet",
                "--local-user",
                &format!("{who}@test.invalid"),
            ])
            .args(args)
            .status()
            .unwrap()
            .success();
        assert!(ok);
    };
    let release = dists.join("Release");
    if inline {
        sign(&[
            "--clearsign",
            "-o",
            dists.join("InRelease").to_str().unwrap(),
            release.to_str().unwrap(),
        ]);
        std::fs::remove_file(&release).unwrap();
    } else {
        sign(&[
            "--detach-sign",
            "-o",
            dists.join("Release.gpg").to_str().unwrap(),
            release.to_str().unwrap(),
        ]);
    }
    format!("file://{}", root.join(name).display())
}

#[test]
fn update_sources_are_checked_against_the_makers_key() {
    let t = tempfile::tempdir().unwrap();
    let gnupg = t.path().join("gnupg");
    std::fs::create_dir(&gnupg).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&gnupg, std::fs::Permissions::from_mode(0o700)).unwrap();
    let (key_a, fpr_a) = key(&gnupg, "a");
    let (key_x, fpr_x) = key(&gnupg, "x");
    let both = t.path().join("key-ax.gpg");
    std::fs::write(
        &both,
        [
            std::fs::read(&key_a).unwrap(),
            std::fs::read(&key_x).unwrap(),
        ]
        .concat(),
    )
    .unwrap();
    let repos = t.path().join("repos");

    let (p, c, ui) = (paths(), Choices::default(), Recorder::default());
    let ctx = Ctx {
        paths: &p,
        choices: &c,
        ui: &ui,
        dry_run: true,
    };
    let root = Root::new(true);
    let work = t.path().join("work");
    std::fs::create_dir(&work).unwrap();
    let a = Apps::new(&ctx, &root, work.clone());
    let check = |name: &str, key: &Path, fpr: &str, repo: &str| {
        a.signed_source(name, key.to_str().unwrap(), fpr, repo, "s")
    };

    let inline = source(&repos, &gnupg, "inline", "a", true);
    let detached = source(&repos, &gnupg, "detached", "a", false);
    let theirs = source(&repos, &gnupg, "theirs", "x", true);
    assert_eq!(check("in", &key_a, &fpr_a, &inline), Ok(()));
    assert_eq!(check("det", &key_a, &fpr_a, &detached), Ok(()));
    assert_eq!(
        std::fs::read_to_string(work.join("det.Release")).unwrap(),
        "Suite: s\n"
    );
    // Signed by someone else's key: refused, and no unsigned list left behind.
    assert!(
        check("theirs", &key_a, &fpr_a, &theirs)
            .unwrap_err()
            .contains("isn't signed")
    );
    assert!(!work.join("theirs.Release").exists());
    // A key file with an extra key in it: refused (apt would trust both).
    let extra = check("extra", &both, &fpr_a, &inline).unwrap_err();
    assert!(extra.contains("holds 2 key(s)"), "{extra}");
    // Both expected: fine, in any order.
    assert_eq!(
        check("both", &both, &format!("{fpr_x} {fpr_a}"), &inline),
        Ok(())
    );
    // An expected key missing from the file: refused.
    assert!(check("missing", &key_a, &format!("{fpr_a} {fpr_x}"), &inline).is_err());
    // Someone else's key, or a file that isn't a key at all: refused.
    assert!(check("other", &key_x, &fpr_a, &inline).is_err());
    let readme = repo().join("README.md");
    assert!(check("readme", &readme, &fpr_a, &inline).is_err());
    // An armoured key file works too.
    let armoured = t.path().join("key-a.asc");
    let out = Command::new("gpg")
        .arg("--homedir")
        .arg(&gnupg)
        .args(["--batch", "--armor", "--export", "a@test.invalid"])
        .output()
        .unwrap();
    std::fs::write(&armoured, out.stdout).unwrap();
    assert_eq!(check("asc", &armoured, &fpr_a, &inline), Ok(()));
    // Release.gpg from someone else's key: refused.
    let theirs_detached = source(&repos, &gnupg, "theirs-detached", "x", false);
    assert!(check("theirs-det", &key_a, &fpr_a, &theirs_detached).is_err());
    assert!(!work.join("theirs-det.Release").exists());
    // A binary signature in InRelease's frame: checked against the text, as apt does.
    let binary = binary_inrelease(&repos, &gnupg, "binary", "a", None);
    let refused_by_gpgv = Command::new("gpgv")
        .arg("--keyring")
        .arg(&key_a)
        .arg(repos.join("binary/dists/s/InRelease"))
        .output()
        .unwrap();
    assert!(!refused_by_gpgv.status.success());
    assert_eq!(check("bin", &key_a, &fpr_a, &binary), Ok(()));
    assert_eq!(
        std::fs::read_to_string(work.join("bin.Release")).unwrap(),
        "Suite: s\nOrigin: T\n"
    );
    // ...but not when the text was changed after signing, or by someone else's key.
    let changed = binary_inrelease(&repos, &gnupg, "changed", "a", Some("Suite: s\nOrigin: U"));
    assert!(check("changed", &key_a, &fpr_a, &changed).is_err());
    assert!(!work.join("changed.Release").exists());
    let theirs_binary = binary_inrelease(&repos, &gnupg, "theirs-binary", "x", None);
    assert!(check("theirs-bin", &key_a, &fpr_a, &theirs_binary).is_err());
    // The clear-signed one leaves its text too, as it always did.
    assert_eq!(
        std::fs::read_to_string(work.join("in.Release")).unwrap(),
        "Suite: s\n"
    );
    // Nothing signed at all.
    let bare = repos.join("bare/dists/s");
    std::fs::create_dir_all(&bare).unwrap();
    std::fs::write(bare.join("Release"), "Suite: s\n").unwrap();
    let bare_url = format!("file://{}", repos.join("bare").display());
    assert!(check("bare", &key_a, &fpr_a, &bare_url).is_err());
}

/// Every step's title and how it ended, from a dry run's summary (bash: its table's lines).
fn rust_dry_run() -> Vec<(String, String)> {
    let (p, ui) = (paths(), Recorder::default());
    let root = Root::new(true);
    let code = apps::run(
        &p,
        &ui,
        &root,
        &apps::Options {
            yes: false,
            dry_run: true,
            only: None,
        },
    );
    assert_eq!(code, 0, "{:?}", ui.events());
    ui.events()
        .into_iter()
        .find_map(|e| match e {
            Event::Summary(r) => Some(r),
            _ => None,
        })
        .unwrap()
        .into_iter()
        .map(|(t, o, _)| {
            let how = match o {
                Outcome::Done => "done",
                Outcome::Skipped(_) => "skipped",
                Outcome::Failed(_) => "FAILED",
            };
            (t, how.to_owned())
        })
        .collect()
}

#[test]
#[ignore]
fn a_dry_run_fails_no_step() {
    let steps = rust_dry_run();
    assert!(steps.len() > 10, "{steps:?}");
    for (title, how) in &steps {
        assert_ne!(how, "FAILED", "{title}");
    }
}

/// Every step the window lists reads in plain words when shown in Plain mode: the name of
/// every entry, and what a run of two of them records. (A run of them all downloads, so it
/// isn't made here.)
#[test]
fn step_names_are_plain_when_shown() {
    for e in apps::entries() {
        let n = apps::step_name(&e);
        assert!(dot_core::plain::is_plain(n.shown(true)), "{n:?}");
        assert_eq!(n.label, apps::title(&e), "the terminal keeps the label");
    }
    let (p, ui) = (paths(), Recorder::default());
    let code = apps::run(
        &p,
        &ui,
        &Root::new(true),
        &apps::Options {
            dry_run: true,
            only: Some("updates".into()),
            ..apps::Options::default()
        },
    );
    assert_eq!(code, 0, "{:?}", ui.events());
    let names = ui.step_names();
    assert_eq!(names.len(), 4, "{names:?}");
    for n in names {
        assert!(dot_core::plain::is_plain(n.shown(true)), "{n:?}");
    }
}

/// The window's Set up and Install buttons: dot apps with just that one, whatever the
/// computer's choices say, and no checklist (the button was the go-ahead).
#[test]
fn only_the_one_asked_for() {
    // An app: its step and the one that installs the queued packages, nothing else.
    let (p, ui) = (paths(), Recorder::default());
    let titles = |ui: &Recorder| {
        ui.events()
            .iter()
            .find_map(|e| match e {
                Event::Plan(titles) => {
                    Some(titles.iter().map(|t| t.label.clone()).collect::<Vec<_>>())
                }
                _ => None,
            })
            .unwrap()
    };
    apps::run(
        &p,
        &ui,
        &Root::new(true),
        &apps::Options {
            dry_run: true,
            only: Some("pkg:vlc".into()),
            ..apps::Options::default()
        },
    );
    let ubuntu = apps::entries()
        .into_iter()
        .find(|e| e.choice == "pkg:*")
        .unwrap();
    assert_eq!(
        titles(&ui),
        [
            apps::title(&ubuntu),
            "Install: the apps above, together".to_owned()
        ]
    );
    assert!(ui.asked.lock().unwrap().is_empty(), "asked: {:?}", ui.asked);

    let (p, ui) = (paths(), Recorder::default());
    let code = apps::run(
        &p,
        &ui,
        &Root::new(true),
        &apps::Options {
            dry_run: true,
            only: Some("updates".into()),
            ..apps::Options::default()
        },
    );
    assert_eq!(code, 0, "{:?}", ui.events());
    let events = ui.events();
    let plan = events
        .iter()
        .find_map(|e| match e {
            Event::Plan(titles) => Some(titles.iter().map(|t| t.label.clone()).collect::<Vec<_>>()),
            _ => None,
        })
        .unwrap();
    let updates: Vec<String> = apps::entries()
        .iter()
        .filter(|e| e.choice == "updates")
        .map(apps::title)
        .collect();
    assert_eq!(updates.len(), 2);
    assert_eq!(
        plan, updates,
        "no apps, so no step to install them together"
    );
    assert!(ui.asked.lock().unwrap().is_empty(), "asked: {:?}", ui.asked);
}
