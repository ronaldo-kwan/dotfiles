//! dot fresh: the same system check as bootstrap.sh's copy (which runs before the app is
//! there), on made-up /etc/os-release files and desktops; and with `-- --ignored`, a dry run
//! on this computer, over the network, where no step may fail.

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

/// The repo this test runs in. (CARGO_MANIFEST_DIR as the test runs, not env!: a test binary
/// cargo reuses for another copy of the repo, like the checks before a push make, would look
/// in that copy, maybe gone by then.)
fn repo() -> PathBuf {
    PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo test sets it")).join("../..")
}

/// (stdout, exit code) of a system check.
fn check(command: &mut Command, os_release: &Path, desktop: &str, any: bool) -> (String, i32) {
    command
        .env("OS_RELEASE_FILE", os_release)
        .env("XDG_CURRENT_DESKTOP", desktop)
        .env("NO_COLOR", "1")
        .env_remove("DOTFILES_SYSTEM_CHECKED")
        .env_remove("DOTFILES_ANY_SYSTEM")
        .stdin(std::process::Stdio::null());
    if any {
        command.env("DOTFILES_ANY_SYSTEM", "1");
    }
    let out = command.output().unwrap();
    (
        String::from_utf8_lossy(&out.stdout).trim_end().to_owned(),
        out.status.code().unwrap_or(-1),
    )
}

#[test]
fn the_same_system_check() {
    let t = tempfile::tempdir().unwrap();
    let systems = [
        (
            "ubuntu",
            "ID=ubuntu\nVERSION_ID=\"26.04\"\nPRETTY_NAME=\"Ubuntu 26.04 LTS\"\n",
        ),
        (
            "older",
            "ID=ubuntu\nVERSION_ID=\"24.04\"\nPRETTY_NAME=\"Ubuntu 24.04 LTS\"\n",
        ),
        (
            "mint",
            "ID=linuxmint\nID_LIKE=\"ubuntu debian\"\nVERSION_ID=\"22\"\nPRETTY_NAME=\"Linux Mint 22\"\n",
        ),
        (
            "fedora",
            "ID=fedora\nVERSION_ID=41\nPRETTY_NAME=\"Fedora Linux 41\"\n",
        ),
        ("debian", "ID=debian\nPRETTY_NAME=\"Debian GNU/Linux 13\"\n"),
    ];
    for (name, text) in systems {
        let file = t.path().join(name);
        std::fs::write(&file, text).unwrap();
        for desktop in ["ubuntu:GNOME", "KDE", "X-Cinnamon"] {
            for any in [false, true] {
                let mut bash = Command::new("bash");
                bash.args([
                    "-c",
                    r#"source <(sed -n '/^check_system() {/,/^}/p' "$1/bootstrap.sh"); check_system; echo checked"#,
                    "_",
                ])
                .arg(repo());
                let (bash_said, bash_code) = check(&mut bash, &file, desktop, any);
                let mut rust = common::dot();
                rust.args(["check-system"]).arg(&file);
                let (rust_said, rust_code) = check(&mut rust, &file, desktop, any);
                // bootstrap.sh's says "checked" when it carries on (the script goes on after it).
                let (bash_said, bash_code) = match bash_said.strip_suffix("checked") {
                    Some(said) => (said.trim_end().to_owned(), 0),
                    None => (bash_said, bash_code),
                };
                let case = format!("{name} on {desktop}, DOTFILES_ANY_SYSTEM={any}");
                assert_eq!(rust_said, bash_said, "{case}");
                assert_eq!(rust_code, bash_code, "{case}");
            }
        }
    }
}

/// Every step's title and how it ended, from a dry run's summary table.
fn table(text: &str) -> Vec<(String, &'static str)> {
    text.lines()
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
            (rest.trim().split("  ").next().unwrap().to_owned(), how)
        })
        .collect()
}

#[test]
#[ignore]
fn a_dry_run_fails_no_step() {
    let out = common::dot()
        .args(["fresh", "--yes"])
        .env("DOTFILES", repo())
        .env("DRY_RUN", "1")
        .env("DOTFILES_ANY_SYSTEM", "1")
        .env("NO_COLOR", "1")
        .env("DOT_PLAIN", "1")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let steps = table(&String::from_utf8_lossy(&out.stdout));
    assert_eq!(steps.len(), 6, "{steps:?}");
    for (title, how) in &steps {
        assert_ne!(*how, "FAILED", "{title}");
    }
}

mod yes_isnt_consent {
    use super::*;
    use proptest::prelude::*;

    /// An /etc/os-release and a desktop the dotfiles aren't made for, but that the check asks
    /// about rather than refusing: Ubuntu of another version, a system based on Ubuntu, or
    /// Ubuntu 26.04 with another desktop.
    fn system() -> impl Strategy<Value = (String, &'static str)> {
        let os = prop_oneof![
            "2[0-5]\\.(04|10)".prop_map(|v| format!("ID=ubuntu\nVERSION_ID=\"{v}\"\n")),
            Just("ID=ubuntu\nVERSION_ID=\"26.04\"\n".to_owned()),
            ("linuxmint|pop|zorin|elementary", "[0-9]{1,2}").prop_map(|(id, v)| format!(
                "ID={id}\nID_LIKE=\"ubuntu debian\"\nVERSION_ID=\"{v}\"\n"
            )),
        ];
        let desktop = prop_oneof![
            Just("ubuntu:GNOME"),
            Just("GNOME"),
            Just("KDE"),
            Just("X-Cinnamon"),
            Just("XFCE")
        ];
        (os, desktop).prop_filter("one the check asks about", |(os, d)| {
            !(os.contains("ID=ubuntu\n") && os.contains("26.04") && d.contains("GNOME"))
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 16, failure_persistence: None, ..ProptestConfig::default() })]
        /// Bug (0a5e554), back in the Rust app: --yes said yes to "Carry on anyway?" on a
        /// system the dotfiles aren't made for. Invariant: on any such system, dot fresh
        /// --yes stops at the system check, before any step, and says how to carry on.
        #[test]
        fn dot_fresh_yes_stops_at_the_system_check((os, desktop) in system()) {
            let t = tempfile::tempdir().unwrap();
            let file = t.path().join("os-release");
            std::fs::write(&file, &os).unwrap();
            let mut fresh = common::dot();
            fresh.args(["fresh", "--yes", "--dry-run"]).env("DOTFILES", repo());
            let (said, code) = check(&mut fresh, &file, desktop, false);
            prop_assert_eq!(code, 1, "{}", said);
            prop_assert!(said.contains("--yes doesn't answer this one"), "{}", said);
            prop_assert!(!said.contains("Carrying on") && !said.contains("Summary"), "{}", said);
        }
    }
}
