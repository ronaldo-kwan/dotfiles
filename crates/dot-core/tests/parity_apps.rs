//! dot apps against bin/install-apps.sh: the same entries, the same files for the login
//! screen, and update sources checked the same way (local keys and file:// sources, so no
//! network). The last test runs both as dry runs on this computer, over the network, and
//! compares every step: cargo test -p dot-core --test parity_apps -- --ignored
//! (Delete with install-apps.sh.)

use dot_core::apps::{self, Apps};
use dot_core::choices::Choices;
use dot_core::paths::Paths;
use dot_core::root::Root;
use dot_core::step::Ctx;
use dot_core::ui::{Event, Outcome, Recorder};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The repo this test runs in. (CARGO_MANIFEST_DIR as the test runs, not env!: a test binary
/// cargo reuses for another copy of the repo, like the checks before a push make, would look
/// in that copy, maybe gone by then.)
fn repo() -> PathBuf {
    std::fs::canonicalize(
        PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo test sets it"))
            .join("../.."),
    )
    .unwrap()
}

/// What install-apps.sh says, with its functions loaded (it stops before running when sourced).
fn bash(script: &str) -> String {
    let out = Command::new("bash")
        .args([
            "-c",
            &format!(r#"source "$1/bin/install-apps.sh"; {script}"#),
            "_",
        ])
        .arg(repo())
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn paths() -> Paths {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    Paths {
        dotfiles: repo(),
        vault: home.join("Documents/Obsidian Vault"),
        home,
    }
}

#[test]
fn the_same_entries_in_the_same_order() {
    let bash = bash(
        r#"for e in "${APPS[@]}"; do IFS='|' read -r c n _ _ v <<< "$e"; echo "$c|$n|${v:-Install}"; done"#,
    );
    let rust: Vec<String> = apps::entries()
        .iter()
        .map(|e| format!("{}|{}|{}", e.choice, e.name, e.verb))
        .collect();
    assert_eq!(rust, bash.lines().collect::<Vec<_>>());
}

#[test]
fn the_login_screen_files_are_the_same() {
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
    assert_eq!(a.login_settings(), bash("login_settings"));
    if Path::new("/usr/share/dconf/profile/gdm").exists() {
        assert_eq!(a.login_profile(), bash("login_profile"));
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
fn a_dry_run_ends_every_step_the_same_way() {
    let out = Command::new(repo().join("bin/install-apps.sh"))
        .env("DRY_RUN", "1")
        .env("NO_COLOR", "1")
        .env("DOT_PLAIN", "1")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    let table: Vec<(String, String)> = text
        .lines()
        .skip_while(|l| !l.starts_with("── Summary"))
        .skip(1)
        .take_while(|l| l.starts_with("  "))
        .map(|l| {
            let l = l.trim();
            let (icon, rest) = l.split_at(l.find(' ').unwrap());
            let how = match icon {
                "✔" => "done",
                "↷" | "–" => "skipped",
                _ => "FAILED",
            };
            // The title, as the table cuts it: up to the first double space.
            (
                rest.trim().split("  ").next().unwrap().to_owned(),
                how.to_owned(),
            )
        })
        .collect();
    let rust = rust_dry_run();
    assert_eq!(rust.len(), table.len());
    for ((rt, rh), (bt, bh)) in rust.iter().zip(&table) {
        let cut = bt.trim_end_matches('…');
        assert!(rt.starts_with(cut), "{rt} / {bt}");
        assert_eq!(rh, bh, "{rt}");
    }
}
