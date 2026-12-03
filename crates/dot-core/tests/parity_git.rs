//! The bash scripts still use their own auto_message (the bash dot) and diff_lines
//! (bin/lib.sh: dot check shows what a pull would change with it). These run both on the
//! same inputs, so they can't drift apart. (Delete with the bash versions.)

use dot_core::git;
use dot_core::style::Style;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// The repo this test runs in. (CARGO_MANIFEST_DIR as the test runs, not env!: a test binary
/// cargo reuses for another copy of the repo, like the checks before a push make, would look
/// in that copy, maybe gone by then.)
fn repo() -> PathBuf {
    PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo test sets it")).join("../..")
}

fn bash(script: &str, args: &[&str], stdin: &str) -> String {
    let mut child = Command::new("bash")
        .args(["-c", script, "_"])
        .arg(repo())
        .args(args)
        .env("NO_COLOR", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "bash {script}");
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn auto_message_says_the_same() {
    let cases: &[&[&str]] = &[
        &[],
        &["setup/desktop-settings.dconf"],
        &["bash/.bashrc", "setup/flatpaks.txt"],
        &[
            "setup/apps/brave-settings.json",
            "setup/apps/code/settings.json",
        ],
        &[
            "bash/.bashrc",
            "setup/flatpaks.txt",
            "setup/dock-favorites.txt",
            "README.md",
        ],
        &[
            "bin/lib.sh",
            "dot",
            "scripts/x.py",
            ".githooks/pre-push",
            "LICENSE",
        ],
        &[
            ".github/workflows/check.yml",
            "docs/apps.md",
            "home/git/.gitconfig",
        ],
        &[
            "setup/vscode-extensions.txt",
            "setup/gnome-extensions.txt",
            "setup/apt-packages.txt",
        ],
    ];
    for files in cases {
        let rust = git::auto_message(&files.iter().map(|f| f.to_string()).collect::<Vec<_>>());
        let input: String = files.iter().map(|f| format!("{f}\n")).collect();
        let bash = bash(
            r#"source <(sed -n '/^auto_message()/,/^}/p' "$1/dot"); auto_message"#,
            &[],
            &input,
        );
        assert_eq!(rust, bash.trim_end(), "{files:?}");
    }
}

#[test]
fn diff_lines_says_the_same() {
    let long: String = (1..=30).map(|i| format!("+line {i}\n")).collect();
    let cases = [
        "diff --git a/setup/x.json b/setup/x.json\nindex 1..2 100644\n--- a/setup/x.json\n+++ b/setup/x.json\n@@ -1 +1 @@\n-\"font\": \"Arial\"\n+\"font\": \"Roboto\"\n".to_owned(),
        format!("diff --git a/f b/f\n{long}"),
        "diff --git a/i.png b/i.png\nBinary files a/i.png and b/i.png differ\n".to_owned(),
        "diff --git a/n b/n\nnew file mode 100644\n--- /dev/null\n+++ b/n\n@@ -0,0 +1 @@\n+new\n\\ No newline at end of file\n".to_owned(),
        format!("diff --git a/w b/w\n+{}\n", "y".repeat(150)),
        String::new(),
    ];
    for diff in &cases {
        for max in ["5", "40"] {
            let rust = git::diff_lines(diff, max.parse().unwrap(), "git diff", &Style::PLAIN);
            let bash = bash(
                r#"source "$1/bin/lib.sh"; diff_lines "$2" "git diff""#,
                &[max],
                diff,
            );
            let bash: Vec<&str> = bash.lines().collect();
            assert_eq!(rust, bash, "max {max}, diff:\n{diff}");
        }
    }
}
