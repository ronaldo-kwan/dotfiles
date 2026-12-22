//! The built dot command, run the way a terminal runs it, against a stand-in dotfiles folder
//! whose scripts only say what they were asked to run.

mod common;

use std::path::{Path, PathBuf};
use std::process::Output;

fn script(path: &Path, text: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, format!("#!/bin/sh\n{text}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// A home folder with a stand-in dotfiles folder: its dot, and its VM test that prints its
/// arguments.
fn home() -> (tempfile::TempDir, PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let dotfiles = t.path().join("code/github/dotfiles");
    script(&dotfiles.join("dot"), "echo \"bash dot: $*\"");
    script(
        &dotfiles.join("scripts/test-vm.sh"),
        "echo \"test-vm: $* in $DOTFILES\"",
    );
    (t, dotfiles)
}

fn dot_in(home: &Path, args: &[&str]) -> Output {
    common::dot()
        .args(args)
        .env("HOME", home)
        .env_remove("DOTFILES")
        .env("NO_COLOR", "1")
        .output()
        .unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn version_says_the_apps_and_the_dotfiles() {
    let (t, _) = home();
    let out = dot_in(t.path(), &["--version"]);
    assert!(out.status.success());
    // Not a git repo here, so only the app's own.
    assert_eq!(stdout(&out), format!("dot {}\n", env!("CARGO_PKG_VERSION")));
}

#[test]
fn without_a_screen_or_arguments_it_shows_the_help() {
    let (t, _) = home();
    let out = dot_in(t.path(), &[]);
    assert!(out.status.success());
    assert!(stdout(&out).contains("dot: your dotfiles in one command"));
}

#[test]
fn vm_runs_the_scripts_test_with_its_arguments() {
    let (t, dotfiles) = home();
    let out = dot_in(t.path(), &["vm", "--no-cache", "two words"]);
    assert_eq!(
        stdout(&out),
        format!("test-vm: --no-cache two words in {}\n", dotfiles.display())
    );
}

#[test]
fn edit_opens_the_dotfiles_in_vs_code() {
    // A stand-in code, first on PATH: the real VS Code never opens.
    let (t, dotfiles) = home();
    let bin = t.path().join("bin");
    script(&bin.join("code"), "echo \"code: $*\"");
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let out = common::dot()
        .arg("edit")
        .env("HOME", t.path())
        .env("PATH", path)
        .env_remove("DOTFILES")
        .output()
        .unwrap();
    assert_eq!(stdout(&out), format!("code: {}\n", dotfiles.display()));
}

#[test]
fn help_options_explain_without_running_anything() {
    let (t, _) = home();
    for args in [
        &["install", "--yes", "--help"][..],
        &["check", "-h"],
        &["help", "vm"],
    ] {
        let out = dot_in(t.path(), args);
        assert!(out.status.success(), "{args:?}");
        assert!(!stdout(&out).contains("bash dot"), "{args:?}");
        assert!(stdout(&out).contains("\ndot "), "{args:?}");
    }
}

#[test]
fn wrong_command_lines_exit_2_with_a_hint() {
    let (t, _) = home();
    let out = dot_in(t.path(), &["psuh"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("Did you mean: dot push?"));
    let out = dot_in(t.path(), &["notes"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("dot notes is now: dot push"));
    assert_eq!(
        dot_in(t.path(), &["help", "frobnicate"]).status.code(),
        Some(2)
    );
    assert_eq!(dot_in(t.path(), &["commands"]).status.code(), Some(2));
}

#[test]
fn push_pull_and_save_are_the_apps_own() {
    // The stand-in dotfiles aren't a git repo: the Rust push says so (the bash one isn't run).
    let (t, _) = home();
    for args in [&["push", "--yes"][..], &["save"]] {
        let out = dot_in(t.path(), args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(stderr(&out).contains("isn't on a branch"), "{args:?}");
        assert!(!stdout(&out).contains("bash dot"), "{args:?}");
    }
    assert_eq!(
        dot_in(t.path(), &["push", "--frobnicate"]).status.code(),
        Some(2)
    );
    assert_eq!(dot_in(t.path(), &["pull", "now"]).status.code(), Some(2));
}

#[test]
fn dot_cd_says_where_it_works() {
    let (t, _) = home();
    let out = dot_in(t.path(), &["cd"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("dot() function"));
}

#[test]
fn without_the_dotfiles_it_says_where_it_looked() {
    let t = tempfile::tempdir().unwrap();
    let out = dot_in(t.path(), &["check"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("set DOTFILES"));
}

#[test]
fn helper_ping_says_so_when_there_is_no_helper() {
    let (t, _) = home();
    let out = dot_in(
        t.path(),
        &[
            "helper-ping",
            "--no-pkexec",
            "--helper",
            "/nonexistent/dot-helper",
        ],
    );
    assert!(!out.status.success());
    assert!(stderr(&out).contains("didn't answer"));
}

/// Bug: `dot help | head -1` said "thread 'main' panicked … Broken pipe", and dot install
/// stopped halfway through its steps when what read its output went away.
#[test]
fn it_carries_on_when_no_one_reads_its_output() {
    let (t, _) = home();
    for args in [&["help"][..], &["commands", "--json"], &["no-such-command"]] {
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        let status = common::dot()
            .args(args)
            .env("HOME", t.path())
            .env_remove("DOTFILES")
            .stdout(writer.try_clone().unwrap())
            .stderr(writer)
            .status()
            .unwrap();
        let expected = if args[0] == "no-such-command" { 2 } else { 0 };
        assert_eq!(status.code(), Some(expected), "{args:?}");
    }
}

/// Bug: Ctrl+C at a question left the terminal without a cursor.
#[test]
fn ctrl_c_at_a_question_brings_the_cursor_back() {
    let (t, dotfiles) = home();
    let git = |args: &[&str]| {
        let done = std::process::Command::new("git")
            .arg("-C")
            .arg(&dotfiles)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(args)
            .env("HOME", t.path())
            .status()
            .unwrap();
        assert!(done.success(), "git {args:?}");
    };
    let github = t.path().join("github.git");
    git(&["init", "-q", "-b", "main"]);
    git(&["init", "-q", "--bare", github.to_str().unwrap()]);
    git(&["remote", "add", "origin", github.to_str().unwrap()]);
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "x"]);
    git(&["push", "-q", "-u", "origin", "main"]);
    std::fs::write(dotfiles.join("new.txt"), "new\n").unwrap();
    // A terminal of its own: Ctrl+C once the question is there, then what dot printed.
    let in_a_terminal = r#"
import os, pty, select, sys, time
pid, fd = pty.fork()
if pid == 0:
    os.execv(sys.argv[1], ["dot", "push", "--no-snapshot"])
out, pressed, end = b"", False, time.time() + 30
while time.time() < end:
    if not select.select([fd], [], [], 0.2)[0]:
        if not pressed and b"Change the message" in out:
            os.write(fd, b"\x03")
            pressed = True
        continue
    try:
        out += os.read(fd, 65536)
    except OSError:
        break
else:
    os.kill(pid, 9)
os.waitpid(pid, 0)
assert pressed, out
hidden, shown = out.rfind(b"\x1b[?25l"), out.rfind(b"\x1b[?25h")
assert 0 <= hidden < shown, out[-200:]
"#;
    let app = common::dot();
    let mut python = std::process::Command::new("python3");
    python
        .args(["-I", "-c", in_a_terminal])
        .arg(app.get_program())
        .env("HOME", t.path())
        .env("TERM", "xterm-256color")
        .env_remove("DOTFILES")
        .env_remove("YES_ALL");
    for (name, value) in app.get_envs() {
        match value {
            Some(v) => python.env(name, v),
            None => python.env_remove(name),
        };
    }
    let out = python.output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
}
