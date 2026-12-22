//! What dot push writes and shows: the commit message from what changed (auto_message), and
//! the lines that changed (diff_lines, which dot check's fixes show too). The expected
//! answers are the bash dot's and lib.sh's, recorded when parity_git.rs compared them, before
//! those went.

use dot_core::git;
use dot_core::style::Style;

/// Bug: Save to GitHub showed no lines for a file with an accent or a space in its name: git
/// writes the first as "b/\\303\\211…" in a diff, and a tab after the second.
#[test]
fn a_files_lines_are_found_whatever_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let ok = std::process::Command::new("git")
            .arg("-C")
            .arg(dir.path())
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(args)
            .status()
            .unwrap();
        assert!(ok.success(), "git {args:?}");
    };
    let names = ["plain.txt", "Été.txt", "my file.txt"];
    git(&["init", "-q"]);
    for n in names {
        std::fs::write(dir.path().join(n), "old\n").unwrap();
    }
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "x"]);
    for n in names {
        std::fs::write(dir.path().join(n), "new\n").unwrap();
    }
    let changes = git::changes(dir.path(), true);
    assert_eq!(changes.len(), 3);
    for c in changes {
        assert_eq!(c.lines, ["-old", "+new"], "{}", c.path);
    }
}

#[test]
fn the_commit_message_says_what_changed() {
    let cases: &[(&[&str], &str)] = &[
        (&[], "Update settings"),
        (&["setup/desktop-settings.dconf"], "Update desktop settings"),
        (
            &["bash/.bashrc", "setup/flatpaks.txt"],
            "Update bash config and Flatpak apps",
        ),
        (
            &[
                "setup/apps/brave-settings.json",
                "setup/apps/code/settings.json",
            ],
            "Update Brave settings and app settings",
        ),
        (
            &[
                "bash/.bashrc",
                "setup/flatpaks.txt",
                "setup/dock-favorites.txt",
                "README.md",
            ],
            "Update bash config, Flatpak apps and 2 more",
        ),
        (
            &[
                "bin/lib.sh",
                "dot",
                "scripts/x.py",
                ".githooks/pre-push",
                "LICENSE",
            ],
            "Update scripts and LICENSE",
        ),
        (
            &[
                ".github/workflows/check.yml",
                "docs/apps.md",
                "home/git/.gitconfig",
            ],
            "Update CI, docs and home config",
        ),
        (
            &[
                "setup/vscode-extensions.txt",
                "setup/gnome-extensions.txt",
                "setup/apt-packages.txt",
            ],
            "Update VS Code extensions, GNOME extensions and app list",
        ),
    ];
    for (files, want) in cases {
        let files: Vec<String> = files.iter().map(|f| (*f).to_owned()).collect();
        assert_eq!(git::auto_message(&files), *want, "{files:?}");
    }
}

#[test]
fn the_lines_that_changed() {
    let lines = |diff: &str, max: usize| git::diff_lines(diff, max, "git diff", &Style::PLAIN);
    let font = "diff --git a/setup/x.json b/setup/x.json\nindex 1..2 100644\n--- a/setup/x.json\n+++ b/setup/x.json\n@@ -1 +1 @@\n-\"font\": \"Arial\"\n+\"font\": \"Roboto\"\n";
    for max in [5, 40] {
        assert_eq!(
            lines(font, max),
            [
                "  setup/x.json:",
                "    - \"font\": \"Arial\"",
                "    + \"font\": \"Roboto\""
            ]
        );
    }
    // A long one, cut, saying how to see the rest.
    let long: String = (1..=30).map(|i| format!("+line {i}\n")).collect();
    let long = format!("diff --git a/f b/f\n{long}");
    let mut want = vec!["  f:".to_owned()];
    want.extend((1..=4).map(|i| format!("    + line {i}")));
    want.push("  … and 26 more lines (git diff to see all)".into());
    assert_eq!(lines(&long, 5), want);
    let mut all = vec!["  f:".to_owned()];
    all.extend((1..=30).map(|i| format!("    + line {i}")));
    assert_eq!(lines(&long, 40), all);
    // A binary file, a new one, a line cut at 110 characters, and nothing.
    assert_eq!(
        lines(
            "diff --git a/i.png b/i.png\nBinary files a/i.png and b/i.png differ\n",
            5
        ),
        ["  i.png:", "    (binary file)"]
    );
    assert_eq!(
        lines(
            "diff --git a/n b/n\nnew file mode 100644\n--- /dev/null\n+++ b/n\n@@ -0,0 +1 @@\n+new\n\\ No newline at end of file\n",
            5
        ),
        ["  n:", "    + new"]
    );
    assert_eq!(
        lines(&format!("diff --git a/w b/w\n+{}\n", "y".repeat(150)), 5),
        ["  w:".to_owned(), format!("    + {}", "y".repeat(110))]
    );
    assert!(lines("", 5).is_empty());
}
