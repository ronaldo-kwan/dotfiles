//! The two fonts that aren't Ubuntu packages, each pinned to one version and its checksum,
//! so every computer gets the same font and a changed file is never used:
//!
//! - RobotoMono Nerd Font (the terminal's): Roboto Mono plus the icons the prompt uses
//! - Roboto Mono (the desktop's monospace font), from Google Fonts' own repo
//!
//! Moving to a newer one: docs/maintenance.md. (GitHub's weekly check says when the Nerd
//! Font has a newer release.)

use crate::step::{self, Ctx};
use crate::ui::Outcome;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const NERD_FONT_VERSION: &str = "v3.5.1";
pub const NERD_FONT_SHA256: &str =
    "61f53438b240a00c87c92dc2c372db0bbb264473b36a8144ea62babf787f8383";
pub const ROBOTO_MONO_URL: &str = "https://raw.githubusercontent.com/google/fonts/333480ba7b601a89b75e5e84352c6cdf48086593/ofl/robotomono";
/// (file, sha256)
pub const ROBOTO_MONO_FILES: &[(&str, &str)] = &[
    (
        "RobotoMono[wght].ttf",
        "66a80e79d17e4c7cabd162e2916578a4cc08fd19eef6e2a643305eae9c567b2b",
    ),
    (
        "RobotoMono-Italic[wght].ttf",
        "49ac343bb7b070071e53f0a8a501d68d140ed98ebd0a43b6b8fb96cf22f09ff7",
    ),
];

pub fn nerd_font_url() -> String {
    format!(
        "https://github.com/ryanoasis/nerd-fonts/releases/download/{NERD_FONT_VERSION}/RobotoMono.tar.xz"
    )
}

fn fonts_dir(home: &Path) -> PathBuf {
    home.join(".local/share/fonts")
}

/// The terminal's font, and the file saying which archive it came from (the font files
/// themselves don't say).
pub fn nerd_font_dir(home: &Path) -> PathBuf {
    fonts_dir(home).join("RobotoMonoNerdFont")
}

fn mono_font_dir(home: &Path) -> PathBuf {
    fonts_dir(home).join("RobotoMono")
}

fn pin_file(home: &Path) -> PathBuf {
    nerd_font_dir(home).join(".pinned-sha256")
}

/// Is a font family installed, as fontconfig sees it?
pub fn has_font(family: &str) -> bool {
    Command::new("fc-list")
        .args([":", "family"])
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains(family))
}

/// Is the pinned Nerd Font installed (and seen by fontconfig)?
pub fn nerd_font_current(home: &Path) -> bool {
    std::fs::read_to_string(pin_file(home)).is_ok_and(|p| p.trim() == NERD_FONT_SHA256)
        && has_font("RobotoMono Nerd Font")
}

/// Is the pinned Roboto Mono installed? ("Roboto Mono", with a space: the Nerd Font is
/// "RobotoMono".)
pub fn roboto_mono_current(home: &Path) -> bool {
    ROBOTO_MONO_FILES
        .iter()
        .all(|(file, sum)| sha256_of(&mono_font_dir(home).join(file)).as_deref() == Some(*sum))
        && has_font("Roboto Mono")
}

pub fn sha256_of(file: &Path) -> Option<String> {
    let bytes = std::fs::read(file).ok()?;
    Some(
        Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
    )
}

/// Downloads a pinned file and keeps it only if its checksum matches, so a file that
/// changed (or was changed) is never used. In dry runs too: checking it is the point.
pub fn fetch_checked(
    ctx: &Ctx,
    url: &str,
    sha256: &str,
    to: &Path,
    label: &str,
) -> Result<(), String> {
    ctx.line(format!("{label}…"));
    let part = PathBuf::from(format!("{}.part", to.display()));
    let status = Command::new("curl")
        .args(["-fsSL", "--retry", "3", "-o"])
        .arg(&part)
        .arg(url)
        .status();
    match status {
        Ok(s) if s.success() => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err("curl isn't installed (sudo apt install curl)".into());
        }
        _ => {
            let _ = std::fs::remove_file(&part);
            return Err(format!("couldn't download {url} (offline?)"));
        }
    }
    if sha256_of(&part).as_deref() != Some(sha256) {
        let _ = std::fs::remove_file(&part);
        let name = url.rsplit('/').next().unwrap_or(url);
        return Err(format!(
            "{name}: not the expected file (its checksum differs), so it isn't used"
        ));
    }
    std::fs::rename(&part, to).map_err(|e| e.to_string())
}

/// The step: downloads whichever of the two is chosen and isn't the pinned version.
pub fn install_fonts(ctx: &Ctx) -> Outcome {
    let home = &ctx.paths.home;
    let (terminal, desktop) = (
        ctx.choices.chosen("terminal"),
        ctx.choices.chosen("desktop"),
    );
    let want_nerd = terminal && !nerd_font_current(home);
    let want_mono = desktop && !roboto_mono_current(home);
    if !want_nerd && !want_mono {
        if !terminal && !desktop {
            return Outcome::Skipped("not chosen".into());
        }
        ctx.line("already installed");
        return Outcome::Done;
    }
    if !step::have("curl") {
        return Outcome::Skipped(
            "curl isn't installed (sudo apt install curl), so the fonts weren't downloaded".into(),
        );
    }
    let tmp = match tempfile::tempdir() {
        Ok(t) => t,
        Err(e) => return Outcome::Failed(e.to_string()),
    };
    let nerd = || -> Result<(), String> {
        let archive = tmp.path().join("RobotoMono.tar.xz");
        fetch_checked(
            ctx,
            &nerd_font_url(),
            NERD_FONT_SHA256,
            &archive,
            &format!("Downloading RobotoMono Nerd Font {NERD_FONT_VERSION}"),
        )?;
        let extract = tmp.path().join("extract");
        std::fs::create_dir_all(&extract).map_err(|e| e.to_string())?;
        let unpacked = Command::new("tar")
            .arg("-xJf")
            .arg(&archive)
            .arg("-C")
            .arg(&extract)
            .status()
            .is_ok_and(|s| s.success());
        if !unpacked {
            return Err("couldn't unpack the Nerd Font".into());
        }
        let mut files: Vec<PathBuf> = std::fs::read_dir(&extract)
            .map_err(|e| e.to_string())?
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                let n = p.file_name().unwrap_or_default().to_string_lossy();
                n.starts_with("RobotoMonoNerdFont") && n.ends_with(".ttf")
            })
            .collect();
        files.sort();
        if files.is_empty() {
            return Err("the Nerd Font archive has no RobotoMonoNerdFont files".into());
        }
        ctx.copy_into(&nerd_font_dir(home), &files)?;
        if !ctx.dry_run {
            std::fs::write(pin_file(home), format!("{NERD_FONT_SHA256}\n"))
                .map_err(|e| e.to_string())?;
        }
        ctx.did(format!("RobotoMono Nerd Font {NERD_FONT_VERSION}"));
        Ok(())
    };
    let mono = || -> Result<(), String> {
        let dir = tmp.path().join("mono");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let mut files = Vec::new();
        for (name, sum) in ROBOTO_MONO_FILES {
            let url = format!(
                "{ROBOTO_MONO_URL}/{}",
                name.replace('[', "%5B").replace(']', "%5D")
            );
            let to = dir.join(name);
            fetch_checked(
                ctx,
                &url,
                sum,
                &to,
                &format!("Downloading Roboto Mono ({name})"),
            )?;
            files.push(to);
        }
        ctx.copy_into(&mono_font_dir(home), &files)?;
        ctx.did("Roboto Mono");
        Ok(())
    };
    let all = each(ctx, &[(want_nerd, &nerd), (want_mono, &mono)]);
    let mut c = Command::new("fc-cache");
    c.arg("-f").arg(fonts_dir(home));
    if !ctx.run(c) {
        Outcome::Failed("fc-cache failed".into())
    } else if !all {
        Outcome::Failed("a font couldn't be installed".into())
    } else {
        Outcome::Done
    }
}

/// Downloads a font and puts it in place, or says why not.
type Install<'a> = &'a dyn Fn() -> Result<(), String>;

/// Installs the wanted fonts, each on its own: one that can't be downloaded gets a warning and
/// doesn't stop the other. True if none failed.
fn each(ctx: &Ctx, fonts: &[(bool, Install)]) -> bool {
    let mut all = true;
    for (_, install) in fonts.iter().filter(|(want, _)| *want) {
        if let Err(why) = install() {
            ctx.warn(why);
            all = false;
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Once, the desktop's font wasn't tried when the terminal's couldn't be downloaded.
    #[test]
    fn one_font_that_fails_doesnt_stop_the_other() {
        let t = tempfile::tempdir().unwrap();
        let paths = crate::paths::Paths {
            home: t.path().into(),
            dotfiles: t.path().join("d"),
            vault: t.path().join("v"),
        };
        let ui = crate::ui::Recorder::default();
        let choices = crate::choices::Choices::default();
        let ctx = Ctx {
            paths: &paths,
            choices: &choices,
            ui: &ui,
            dry_run: false,
        };
        let ran = std::cell::Cell::new(0);
        let good = || {
            ran.set(ran.get() + 1);
            Ok(())
        };
        let bad = || Err("offline".to_owned());
        assert!(!each(&ctx, &[(true, &bad), (true, &good), (false, &good)]));
        assert_eq!(ran.get(), 1);
        assert!(each(&ctx, &[(false, &bad), (true, &good)]));
    }
}
