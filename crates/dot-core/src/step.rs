//! What a setup step (dot install's, and later the others') has to hand: where things are,
//! what was chosen, the Ui, and whether it's a dry run. In a dry run a step says what it
//! would change ("would run: …") and changes nothing, but downloads are still made and
//! checked, the point of GitHub's dry runs.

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

    /// What the step just changed (only when it really changed something): silent in a dry
    /// run, where its "would …" lines say it.
    pub fn did(&self, text: impl Into<String>) {
        if !self.dry_run {
            self.ui.event(Event::Changed(text.into()));
        }
    }

    pub fn warn(&self, text: impl Into<String>) {
        self.ui.event(Event::Warn(text.into()));
    }

    /// Runs a command, its output shown. In a dry run only says it would. True if it worked.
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

/// A program's output, if it ran and worked (its errors hidden).
pub fn output(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Did a program run and work? (Its output hidden.)
pub fn works(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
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

/// The Flatpak apps installed (for you and for everyone), by ID: one `flatpak list` in
/// place of a `flatpak info` for each app.
pub fn flatpak_apps() -> Vec<String> {
    Command::new("flatpak")
        .args(["list", "--app", "--columns=application"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(|l| l.trim().to_owned())
                .filter(|l| !l.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// `code --list-extensions`: VS Code's extensions, None if it couldn't say. It starts VS
/// Code's Electron (a fifth of a second), so the answer is kept until VS Code's list of
/// extensions changes (~/.vscode/extensions/extensions.json: VS Code rewrites it as it
/// installs or removes one), and dot check and its fresh snapshots ask at the same time.
pub fn vscode_extensions() -> Option<String> {
    use std::sync::Mutex;
    type Stamp = Option<(std::time::SystemTime, u64)>;
    static LAST: Mutex<Option<(Stamp, Option<String>)>> = Mutex::new(None);
    let stamp: Stamp = std::env::var_os("HOME").and_then(|h| {
        let m = std::fs::metadata(Path::new(&h).join(".vscode/extensions/extensions.json")).ok()?;
        Some((m.modified().ok()?, m.len()))
    });
    let mut last = LAST
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((s, list)) = last.as_ref()
        && *s == stamp
        && stamp.is_some()
    {
        return list.clone();
    }
    let list = Command::new("code")
        .arg("--list-extensions")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    *last = Some((stamp, list.clone()));
    list
}

/// Is an environment setting "1" (DEFER_DESKTOP=1, FLATPAKS_WAIT=1, …)?
pub fn env_on(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| v == "1")
}

/// The other way: this home folder in a file's text as @HOME@, for setup/. Only the whole
/// folder: /home/me2 doesn't start with the home folder /home/me (once it did, and became
/// /home/<you>2 on another computer).
pub fn unfill_home(text: &str, home: &Path) -> String {
    let home = home.to_string_lossy();
    if home.is_empty() {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(&*home) {
        let after = &rest[i + home.len()..];
        let whole = !after.starts_with(|c: char| c.is_alphanumeric() || "._-".contains(c));
        out += &rest[..i];
        out += if whole { "@HOME@" } else { &home };
        rest = after;
    }
    out + rest
}

/// A saved setup/ file's text, with @HOME@ turned into this home folder (the scripts that
/// save them store it that way).
pub fn fill_home(text: &str, home: &Path) -> String {
    text.replace("@HOME@", &home.to_string_lossy())
}

/// [`fill_home`] for a file that may not be text.
fn fill_home_bytes(bytes: &[u8], home: &Path) -> Vec<u8> {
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
    /// each run). After that, the one replaced is kept as <name>.prev. `say`: a line
    /// naming it, when it changed. True when it changed (or in a dry run, would).
    pub fn put_file(&self, src: &Path, dst: &Path, say: bool) -> Result<bool, String> {
        // As bytes, not text: some are binary (qBittorrent's theme is a zip file).
        let saved = std::fs::read(src).map_err(|e| format!("{}: {e}", src.display()))?;
        let text = fill_home_bytes(&saved, &self.paths.home);
        if dst.is_file() && std::fs::read(dst).is_ok_and(|now| now == text) {
            return Ok(false);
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
            return Ok(true);
        }
        let dir = dst.parent().expect("a file's folder");
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        if dst.is_file() {
            std::fs::rename(dst, &keep).map_err(|e| e.to_string())?;
        }
        std::fs::write(dst, text).map_err(|e| format!("{}: {e}", self.tilde(dst)))?;
        if say {
            self.did(self.tilde(dst));
        }
        Ok(true)
    }

    /// Runs a long, noisy command (flatpak install) with only a line saying what it does.
    /// Its output goes to ~/.cache/dotfiles/dot-install.log, and if it fails, its last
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

    /// A command's output, quietly (its errors hidden), or None if it failed.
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

    proptest::proptest! {
        #![proptest_config(crate::cases(64))]
        /// Bug (6b2ea3c): every run moved the file it replaced to .orig, so once an app
        /// rewrote its settings (qBittorrent does), your file from before the dotfiles was
        /// gone. Whatever the apps write in between, and however often dot install runs, the
        /// first file replaced stays in .orig and the last one in .prev.
        #[test]
        fn the_first_file_replaced_is_kept_for_good(
            yours in proptest::option::of("[a-z]{0,3}"),
            runs in proptest::collection::vec(
                (proptest::option::of("[a-z]{0,3}"), "[a-z]{0,3}"),
                1..6,
            ),
        ) {
            let t = tempfile::tempdir().unwrap();
            let paths = Paths {
                home: t.path().into(),
                dotfiles: t.path().join("d"),
                vault: t.path().join("v"),
            };
            let ui = Recorder::default();
            let ctx = Ctx { paths: &paths, choices: &Choices::default(), ui: &ui, dry_run: false };
            let (src, conf) = (t.path().join("src"), t.path().join("conf"));
            let read = |name: &str| std::fs::read_to_string(t.path().join(name)).ok();
            if let Some(y) = &yours {
                std::fs::write(&conf, y).unwrap();
            }
            // The model: (the file, .orig, .prev).
            let (mut now, mut orig, mut prev) = (yours.clone(), None::<String>, None::<String>);
            for (app_wrote, saved) in runs {
                if let Some(a) = app_wrote {
                    std::fs::write(&conf, &a).unwrap();
                    now = Some(a);
                }
                std::fs::write(&src, &saved).unwrap();
                ctx.put_file(&src, &conf, false).unwrap();
                if now.as_ref() != Some(&saved) {
                    if let Some(n) = now.take() {
                        if orig.is_none() { orig = Some(n) } else { prev = Some(n) }
                    }
                    now = Some(saved);
                }
                proptest::prop_assert_eq!(read("conf"), now.clone());
                proptest::prop_assert_eq!(read("conf.orig"), orig.clone());
                proptest::prop_assert_eq!(read("conf.prev"), prev.clone());
            }
        }
    }

    mod home {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #![proptest_config(crate::cases(256))]
            /// A file saved with @HOME@ for the home folder comes back as it was here, and
            /// on another computer with that computer's home folder in the same places. Not
            /// a folder that only starts like it: /home/me2 isn't in /home/me. (The one
            /// thing that can't come back: the text @HOME@ itself, which has no way to be
            /// written down, so such text isn't generated here.)
            #[test]
            fn home_folders_come_back_and_others_stay(
                user in "[a-z]{1,6}",
                parts in proptest::collection::vec(prop_oneof![
                    Just(None),
                    // (No h: other text never spells a home folder by chance.)
                    "[a-gi-z0-9 '\"=,:/._-]{0,8}".prop_map(Some),
                ], 0..8),
                other in "[a-z]{1,6}",
            ) {
                let (here, there) = (format!("/home/{user}"), format!("/home/{other}x"));
                let piece = |p: &Option<String>, home: &str| p.clone().unwrap_or_else(|| home.to_owned());
                let text: String = parts.iter().map(|p| piece(p, &here)).collect();
                let saved = unfill_home(&text, Path::new(&here));
                prop_assert_eq!(fill_home(&saved, Path::new(&here)), text.clone());
                // Elsewhere, each whole home folder is that computer's, and a longer name that
                // starts like it (/home/me2) stays as it was.
                let expected: String = parts
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        let next: String = parts[i + 1..].iter().map(|p| piece(p, &here)).collect();
                        let whole = !next.starts_with(|c: char| c.is_ascii_alphanumeric() || "._-".contains(c));
                        match p {
                            None if whole => there.clone(),
                            _ => piece(p, &here),
                        }
                    })
                    .collect();
                prop_assert_eq!(fill_home(&saved, Path::new(&there)), expected);
            }
        }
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
