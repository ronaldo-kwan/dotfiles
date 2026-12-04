//! What the dotfiles added to this computer, for dot uninstall: one line per thing they
//! installed or switched on that wasn't there before (flatpak:<ID>, extension:<uuid>, …),
//! so uninstall removes only those. A computer set up before the record was kept gets
//! "legacy": then nobody knows what was there before. The same as added_init and
//! mark_added in lib.sh did, the same file (ADDED_FILE, ~/.local/state/dotfiles/added).

use crate::step::Ctx;
use std::path::PathBuf;

fn file(ctx: &Ctx) -> PathBuf {
    file_in(&ctx.paths.home)
}

/// The record, for this home folder (ADDED_FILE elsewhere, for tests).
pub fn file_in(home: &std::path::Path) -> PathBuf {
    std::env::var_os("ADDED_FILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/state/dotfiles/added"))
}

/// Starts the record (at the start of a run, before anything is installed), unless there
/// is one: what was already here isn't counted as added.
pub fn init(ctx: &Ctx) {
    let f = file(ctx);
    if ctx.dry_run || f.exists() {
        return;
    }
    let weekly_job = std::env::var_os("WEEKLY_JOB")
        .map(PathBuf::from)
        .unwrap_or_else(|| "/etc/cron.weekly/system-update".into());
    let bashrc_ours = std::fs::canonicalize(ctx.paths.home.join(".bashrc"))
        .is_ok_and(|b| b.starts_with(&ctx.paths.dotfiles));
    let mut text =
        "# What the dotfiles added to this computer (dot uninstall removes only these).\n"
            .to_owned();
    if weekly_job.exists() || crate::install::wallpaper(ctx).exists() || bashrc_ours {
        text +=
            "# Set up before this record was kept, so what was there before isn't known:\nlegacy\n";
    }
    let _ = std::fs::create_dir_all(f.parent().expect("a folder"));
    let _ = std::fs::write(&f, text);
}

/// Notes that the dotfiles added it (nothing in a dry run).
pub fn mark(ctx: &Ctx, item: &str) {
    if ctx.dry_run {
        return;
    }
    let f = file(ctx);
    if !f.exists() {
        init(ctx);
    }
    let text = std::fs::read_to_string(&f).unwrap_or_default();
    if !text.lines().any(|l| l == item) {
        use std::io::Write;
        if let Ok(mut out) = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(&f)
        {
            let _ = writeln!(out, "{item}");
        }
    }
}

/// Did the dotfiles add it? Yes for everything without a record, or with a legacy one
/// (set up before the record was kept: nobody knows what was there before).
pub fn was_added(home: &std::path::Path, item: &str) -> bool {
    match std::fs::read_to_string(file_in(home)) {
        Ok(text) => text.lines().any(|l| l == "legacy" || l == item),
        Err(_) => true,
    }
}
