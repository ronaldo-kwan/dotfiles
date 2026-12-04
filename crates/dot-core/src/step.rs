//! What a setup step (dot install's, and later the others') has to hand: where things are,
//! what was chosen, the Ui, and whether it's a dry run. In a dry run a step says what it
//! would change ("would run: …") and changes nothing, but downloads are still made and
//! checked, the point of GitHub's dry runs. The same as run, run_quiet and did in lib.sh.

use crate::choices::Choices;
use crate::paths::Paths;
use crate::ui::{self, Event, Ui};
use std::path::Path;
use std::process::{Command, Stdio};

pub struct Ctx<'a> {
    pub paths: &'a Paths,
    pub choices: &'a Choices,
    pub ui: &'a dyn Ui,
    pub dry_run: bool,
}

impl Ctx<'_> {
    /// A line inside the step.
    pub fn line(&self, text: impl Into<String>) {
        self.ui.event(Event::Line(text.into()));
    }

    /// What the step just changed: silent in a dry run, where its "would …" lines say it.
    pub fn did(&self, text: impl Into<String>) {
        if !self.dry_run {
            self.line(text);
        }
    }

    pub fn warn(&self, text: impl Into<String>) {
        self.ui.event(Event::Warn(text.into()));
    }

    /// Runs a command, its output shown; in a dry run only says it would. True if it worked.
    pub fn run(&self, command: Command) -> bool {
        if self.dry_run {
            self.line(format!("would run: {}", shown(&command)));
            return true;
        }
        ui::run(self.ui, command).is_ok_and(|s| s.success())
    }

    /// The same, without the command's own output.
    pub fn run_quiet(&self, mut command: Command) -> bool {
        if self.dry_run {
            return self.run(command);
        }
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }

    /// A path with ~ for the home folder, for messages.
    pub fn tilde(&self, path: &Path) -> String {
        self.paths.tilde(path)
    }
}

/// A command as you'd type it: its program and arguments, with spaces between.
pub fn shown(command: &Command) -> String {
    std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|a| a.to_string_lossy())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Is a program installed (on PATH)?
pub fn have(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|dir| {
            let p = dir.join(program);
            p.is_file()
                && std::fs::metadata(&p).is_ok_and(|m| {
                    std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o111 != 0
                })
        })
    })
}

/// Is an environment setting "1" (DEFER_DESKTOP=1, FLATPAKS_WAIT=1, …)?
pub fn env_on(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| v == "1")
}

/// A saved setup/ file's text, with @HOME@ turned into this home folder (the scripts that
/// save them store it that way).
pub fn fill_home(text: &str, home: &Path) -> String {
    text.replace("@HOME@", &home.to_string_lossy())
}

/// [`fill_home`] for a file that may not be text.
pub fn fill_home_bytes(bytes: &[u8], home: &Path) -> Vec<u8> {
    let (from, to) = (b"@HOME@", home.as_os_str().as_encoded_bytes());
    let mut out = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while let Some(i) = rest.windows(from.len()).position(|w| w == from) {
        out.extend_from_slice(&rest[..i]);
        out.extend_from_slice(to);
        rest = &rest[i + from.len()..];
    }
    out.extend_from_slice(rest);
    out
}

impl Ctx<'_> {
    /// A note inside the step: "• applies from your next login".
    pub fn note(&self, text: impl AsRef<str>) {
        self.line(format!("• {}", text.as_ref()));
    }

    /// Copies files into a folder (made if needed), or in a dry run says it would.
    pub fn copy_into(&self, dir: &Path, files: &[std::path::PathBuf]) -> Result<(), String> {
        if self.dry_run {
            self.line(format!(
                "would copy {} file(s) into {}",
                files.len(),
                self.tilde(dir)
            ));
            return Ok(());
        }
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        for f in files {
            let name = f.file_name().expect("a file");
            std::fs::copy(f, dir.join(name)).map_err(|e| format!("{}: {e}", f.display()))?;
        }
        Ok(())
    }

    /// Puts a saved file in place, @HOME@ filled in. Nothing if it's the same already. The
    /// first time, a file of yours there is kept as <name>.orig (your file from before the
    /// dotfiles, never replaced later: apps rewrite their settings, so they differ again
    /// each run); after that, the one replaced is kept as <name>.prev. `say`: a line
    /// naming it.
    pub fn put_file(&self, src: &Path, dst: &Path, say: bool) -> Result<(), String> {
        // As bytes, not text: some are binary (qBittorrent's theme is a zip file).
        let saved = std::fs::read(src).map_err(|e| format!("{}: {e}", src.display()))?;
        let text = fill_home_bytes(&saved, &self.paths.home);
        if dst.is_file() && std::fs::read(dst).is_ok_and(|now| now == text) {
            return Ok(());
        }
        let orig = std::path::PathBuf::from(format!("{}.orig", dst.display()));
        let keep = if std::fs::symlink_metadata(&orig).is_ok() {
            std::path::PathBuf::from(format!("{}.prev", dst.display()))
        } else {
            orig
        };
        if self.dry_run {
            let kept = if dst.is_file() {
                let ext = keep.extension().unwrap_or_default().to_string_lossy();
                format!(" (yours kept as .{ext})")
            } else {
                String::new()
            };
            self.line(format!("would write {}{kept}", self.tilde(dst)));
            return Ok(());
        }
        let dir = dst.parent().expect("a file's folder");
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        if dst.is_file() {
            std::fs::rename(dst, &keep).map_err(|e| e.to_string())?;
        }
        std::fs::write(dst, text).map_err(|e| format!("{}: {e}", self.tilde(dst)))?;
        if say {
            self.line(self.tilde(dst));
        }
        Ok(())
    }

    /// Runs a long, noisy command (flatpak install) with only a line saying what it does;
    /// its output goes to ~/.cache/dotfiles/dot-install.log, and if it fails, its last
    /// lines are shown. The window shows the output under Details instead. True if it worked.
    pub fn quiet(&self, label: &str, mut command: Command) -> bool {
        if self.dry_run || self.ui.captures_output() {
            if !self.dry_run {
                self.line(format!("{label}…"));
            }
            return self.run(command);
        }
        self.line(format!("{label}…"));
        let log = self.paths.home.join(".cache/dotfiles/dot-install.log");
        let _ = std::fs::create_dir_all(log.parent().expect("in .cache"));
        let output = command.stdin(Stdio::null()).output();
        let (ok, text) = match output {
            Ok(o) => (
                o.status.success(),
                format!(
                    "{}{}",
                    String::from_utf8_lossy(&o.stdout),
                    String::from_utf8_lossy(&o.stderr)
                ),
            ),
            Err(e) => (false, e.to_string()),
        };
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log)
        {
            let _ = writeln!(f, "\n### {}\n{text}", shown(&command));
        }
        if !ok {
            let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
            for l in &lines[lines.len().saturating_sub(12)..] {
                self.line(format!("  │ {l}"));
            }
            self.line(format!("  Full log: {}", self.tilde(&log)));
        }
        ok
    }

    /// Does a check (a command that changes nothing: flatpak info, git rev-parse) succeed?
    /// Quietly, and in dry runs too.
    pub fn run_quiet_ok(&self, mut command: Command) -> bool {
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }

    /// A command's output, quietly (its errors hidden); None if it failed.
    pub fn output_of(&self, mut command: Command) -> Option<String> {
        let out = command
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

/// `cmd args` for building a command in one line.
pub fn cmd(program: &str, args: &[&str]) -> Command {
    let mut c = Command::new(program);
    c.args(args);
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::Recorder;

    #[test]
    fn a_dry_run_says_what_it_would_run_and_runs_nothing() {
        let t = tempfile::tempdir().unwrap();
        let paths = Paths {
            home: t.path().into(),
            dotfiles: t.path().join("d"),
            vault: t.path().join("v"),
        };
        let ui = Recorder::default();
        let ctx = Ctx {
            paths: &paths,
            choices: &Choices::default(),
            ui: &ui,
            dry_run: true,
        };
        let mut c = Command::new("touch");
        c.arg(t.path().join("made"));
        assert!(ctx.run(c));
        ctx.did("not shown in a dry run");
        assert!(!t.path().join("made").exists());
        assert_eq!(
            ui.events(),
            [Event::Line(format!(
                "would run: touch {}",
                t.path().join("made").display()
            ))]
        );
    }

    #[test]
    fn put_file_keeps_yours_once_and_the_last_one_replaced() {
        let t = tempfile::tempdir().unwrap();
        let paths = Paths {
            home: t.path().into(),
            dotfiles: t.path().join("d"),
            vault: t.path().join("v"),
        };
        let ui = Recorder::default();
        let ctx = Ctx {
            paths: &paths,
            choices: &Choices::default(),
            ui: &ui,
            dry_run: false,
        };
        let (src, conf) = (t.path().join("src"), t.path().join("conf"));
        let read = |name: &str| std::fs::read_to_string(t.path().join(name)).unwrap();
        std::fs::write(&src, "saved\n").unwrap();
        std::fs::write(&conf, "mine\n").unwrap();
        ctx.put_file(&src, &conf, false).unwrap();
        std::fs::write(&conf, "changed-by-the-app\n").unwrap();
        ctx.put_file(&src, &conf, false).unwrap();
        assert_eq!(read("conf"), "saved\n");
        assert_eq!(read("conf.orig"), "mine\n"); // yours from before, kept on a second run
        assert_eq!(read("conf.prev"), "changed-by-the-app\n");
    }

    #[test]
    fn home_is_filled_in_text_and_binary_alike() {
        let home = Path::new("/home/me");
        assert_eq!(
            fill_home_bytes(b"a=@HOME@/x @HOME@", home),
            b"a=/home/me/x /home/me"
        );
        let binary = [0xff, 0x00, b'@', b'H', b'O', b'M', b'E', b'@', 0xfe];
        assert_eq!(
            fill_home_bytes(&binary, home),
            [&[0xff, 0x00][..], b"/home/me", &[0xfe]].concat()
        );
        assert_eq!(fill_home_bytes(b"nothing", home), b"nothing");
    }

    #[test]
    fn programs_on_path() {
        assert!(have("sh"));
        assert!(!have("surely-not-a-program-here"));
    }
}
