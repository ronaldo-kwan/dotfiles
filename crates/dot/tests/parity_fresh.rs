//! dot fresh against bin/fresh-install.sh: the same terminal tools, the same system check
//! (on made-up /etc/os-release files and desktops), and with `-- --ignored`, a dry run of
//! both on this computer, over the network, every step ending the same way.
//! (Delete with fresh-install.sh.)

use std::path::{Path, PathBuf};
use std::process::Command;

/// The repo this test runs in. (CARGO_MANIFEST_DIR as the test runs, not env!: a test binary
/// cargo reuses for another copy of the repo, like the checks before a push make, would look
/// in that copy, maybe gone by then.)
fn repo() -> PathBuf {
    PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo test sets it")).join("../..")
}

#[test]
fn the_same_terminal_tools() {
    let out = Command::new("bash")
        .args([
            "-c",
            r#"source "$1/bin/lib.sh"; printf '%s\n' "${TOOLS[@]}""#,
            "_",
        ])
        .arg(repo())
        .output()
        .unwrap();
    let bash: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(dot_core::fresh::TOOLS, bash);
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
                    r#"source "$1/bin/lib.sh"; check_system; echo checked"#,
                    "_",
                ])
                .arg(repo());
                let (bash_said, bash_code) = check(&mut bash, &file, desktop, any);
                let mut rust = Command::new(env!("CARGO_BIN_EXE_dot"));
                rust.args(["check-system"]).arg(&file);
                let (rust_said, rust_code) = check(&mut rust, &file, desktop, any);
                // lib.sh's says "checked" when it carries on (the script goes on after it).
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
fn a_dry_run_ends_every_step_the_same_way() {
    let run = |c: &mut Command| {
        let out = c
            .env("DRY_RUN", "1")
            .env("DOTFILES_ANY_SYSTEM", "1")
            .env("NO_COLOR", "1")
            .env("DOT_PLAIN", "1")
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let bash = table(&run(
        Command::new(repo().join("bin/fresh-install.sh")).arg("--yes")
    ));
    let rust = table(&run(
        Command::new(env!("CARGO_BIN_EXE_dot")).args(["fresh", "--yes"])
    ));
    assert_eq!(rust.len(), bash.len(), "{rust:?}\n{bash:?}");
    for ((rt, rh), (_, bh)) in rust.iter().zip(&bash) {
        assert_eq!(rh, bh, "{rt}");
    }
}
