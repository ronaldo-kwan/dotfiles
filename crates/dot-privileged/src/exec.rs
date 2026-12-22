//! Doing an op, as root: the actions [`crate::ops::plan`] made for it, one after another,
//! stopping at the first that fails. Programs run from the system's own folders only, with
//! a small environment of the helper's choosing, never the caller's.

use crate::ops::{Action, Op, plan};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Where programs are looked for: the system's folders, nothing of yours.
const PATH: &str = "/usr/sbin:/usr/bin:/sbin:/bin";

/// The files apt holds while it works.
const APT_LOCKS: &[&str] = &[
    "/var/lib/apt/lists/lock",
    "/var/lib/dpkg/lock-frontend",
    "/var/lib/dpkg/lock",
    "/var/cache/apt/archives/lock",
];

/// Does a checked op, sending each line of output to `emit`. The exit code: 0 when it
/// worked, else the failing command's (1 for a file that couldn't be written, 2 for an op
/// that was refused).
pub fn execute(op: &Op, emit: &mut dyn FnMut(String)) -> i32 {
    let scratch = PathBuf::from(format!("/run/dot-helper.{}", std::process::id()));
    let has_chrony = ["/usr/bin/chronyc", "/usr/sbin/chronyc"]
        .iter()
        .any(|p| Path::new(p).exists());
    let caller = crate::ops::caller(
        std::env::var("PKEXEC_UID").ok().as_deref(),
        std::env::var("SUDO_UID").ok().as_deref(),
        &std::fs::read_to_string("/etc/passwd").unwrap_or_default(),
    );
    let actions = match plan(op, &scratch, has_chrony, caller.as_deref()) {
        Ok(a) => a,
        Err(why) => {
            emit(format!("refused: {why}"));
            return 2;
        }
    };
    let needs_scratch = actions
        .iter()
        .any(|a| matches!(a, Action::Write { path, .. } if path.starts_with(&scratch)));
    if needs_scratch {
        // A folder only root can read, made new (it fails if something is there already).
        use std::os::unix::fs::DirBuilderExt;
        if let Err(e) = std::fs::DirBuilder::new().mode(0o700).create(&scratch) {
            emit(format!("couldn't make {}: {e}", scratch.display()));
            return 1;
        }
    }
    let mut code = 0;
    for action in &actions {
        code = act(action, emit);
        if code != 0 {
            break;
        }
    }
    if needs_scratch {
        let _ = std::fs::remove_dir_all(&scratch);
    }
    code
}

fn act(action: &Action, emit: &mut dyn FnMut(String)) -> i32 {
    match action {
        Action::WaitForApt => {
            wait_for_apt(emit);
            0
        }
        Action::Sleep { secs } => {
            std::thread::sleep(Duration::from_secs(*secs));
            0
        }
        Action::Write { path, mode, bytes } => match write(path, *mode, bytes) {
            Ok(()) => 0,
            Err(e) => {
                emit(format!("couldn't write {}: {e}", path.display()));
                1
            }
        },
        Action::Remove { path } => match std::fs::remove_file(path) {
            Ok(()) => 0,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
            Err(e) => {
                emit(format!("couldn't remove {}: {e}", path.display()));
                1
            }
        },
        Action::Run {
            program,
            args,
            env,
            input,
        } => run(program, args, env, input.as_deref(), emit),
    }
}

/// Writes a file: its folders made first, the bytes into a new file beside it, its mode
/// set, then moved into place (so the file is never there half-written).
fn write(path: &Path, mode: u32, bytes: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let dir = path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(dir)?;
    let new = dir.join(format!(
        ".{}.dot-new",
        path.file_name()
            .ok_or(std::io::ErrorKind::InvalidInput)?
            .to_string_lossy()
    ));
    let _ = std::fs::remove_file(&new);
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&new)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    std::fs::set_permissions(&new, std::fs::Permissions::from_mode(mode))?;
    std::fs::rename(&new, path)
}

/// A program's output, line by line, until it closes it. Whatever it writes: a character that
/// isn't UTF-8 (a package's old Latin-1 message) becomes a question mark. Stopping there instead
/// would close its output, and the next thing it wrote would kill it (apt, halfway through).
pub fn output_lines(from: impl Read) -> impl Iterator<Item = String> {
    BufReader::new(from)
        .split(b'\n')
        .map_while(Result::ok)
        .map(|l| String::from_utf8_lossy(l.strip_suffix(b"\r").unwrap_or(&l)).into_owned())
}

/// Runs a program, its output line by line to `emit`, both streams as they come.
fn run(
    program: &str,
    args: &[String],
    env: &[(&str, &str)],
    input: Option<&str>,
    emit: &mut dyn FnMut(String),
) -> i32 {
    let mut command = Command::new(program);
    command
        .args(args)
        .env_clear()
        .env("PATH", PATH)
        .env("LANG", "C.UTF-8")
        .env("HOME", "/root")
        .envs(env.iter().copied())
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(c) => c,
        Err(e) => {
            emit(format!("couldn't start {program}: {e}"));
            return 127;
        }
    };
    if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
        let _ = stdin.write_all(text.as_bytes());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let readers: Vec<_> = [
        child
            .stdout
            .take()
            .map(|o| Box::new(o) as Box<dyn Read + Send>),
        child
            .stderr
            .take()
            .map(|e| Box::new(e) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .flatten()
    .map(|from| {
        let tx = tx.clone();
        std::thread::spawn(move || {
            for line in output_lines(from) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        })
    })
    .collect();
    drop(tx);
    for line in rx {
        emit(line);
    }
    for r in readers {
        let _ = r.join();
    }
    child.wait().ok().and_then(|s| s.code()).unwrap_or(1)
}

/// Waits while another program (Ubuntu's automatic updates, often) uses apt: only one can
/// install at a time. Up to 15 minutes, then it tries anyway.
fn wait_for_apt(emit: &mut dyn FnMut(String)) {
    let busy = || {
        Command::new("fuser")
            .args(APT_LOCKS)
            .env_clear()
            .env("PATH", PATH)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    let mut waited = 0;
    while busy() {
        if waited == 0 {
            emit(
                "waiting for another software update to finish (often Ubuntu's automatic updates)…"
                    .into(),
            );
        }
        std::thread::sleep(Duration::from_secs(5));
        waited += 5;
        if waited >= 900 {
            emit("still busy after 15 minutes; trying anyway".into());
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_written_whole_with_its_mode_and_folders() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        let path = t.path().join("a/b/job");
        write(&path, 0o755, b"#!/bin/sh\n").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"#!/bin/sh\n");
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o755
        );
        write(&path, 0o755, b"again\n").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"again\n");
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1
        );
    }

    #[test]
    fn a_program_s_output_comes_line_by_line_with_its_exit_code() {
        let mut lines = Vec::new();
        let code = run(
            "sh",
            &[
                "-c".into(),
                "read x; echo got $x; echo oops >&2; exit 3".into(),
            ],
            &[],
            Some("hi\n"),
            &mut |l| lines.push(l),
        );
        assert_eq!(code, 3);
        lines.sort();
        assert_eq!(lines, ["got hi", "oops"]);
    }

    /// Once, the program was killed (its output closed) after a character that isn't UTF-8.
    #[test]
    fn a_program_carries_on_after_a_character_that_isnt_utf8() {
        let mut lines = Vec::new();
        let script = "printf 'caf\\351\\r\\n'; sleep 0.2; echo two; exec seq 1 50000";
        let args = ["-c".into(), script.into()];
        let code = run("sh", &args, &[], None, &mut |l| lines.push(l));
        assert_eq!(code, 0);
        assert_eq!(lines[..2], ["caf\u{fffd}", "two"]);
        assert_eq!(lines.len(), 50_002);
    }

    #[test]
    fn programs_get_the_helpers_environment_not_the_callers() {
        // Whatever this test's own PATH and HOME are, the program gets the helper's.
        let mut lines = Vec::new();
        let code = run(
            "sh",
            &["-c".into(), "echo \"$PATH|$HOME|${CARGO:-unset}\"".into()],
            &[],
            None,
            &mut |l| lines.push(l),
        );
        assert_eq!(code, 0);
        assert_eq!(lines, [format!("{PATH}|/root|unset")]);
    }

    #[test]
    fn a_refused_op_does_nothing() {
        let mut lines = Vec::new();
        let code = execute(
            &Op::RemoveFile {
                path: "/etc/passwd".into(),
            },
            &mut |l| lines.push(l),
        );
        assert_eq!(code, 2);
        assert!(lines[0].starts_with("refused:"));
    }
}
