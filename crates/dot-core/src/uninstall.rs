//! dot uninstall: undoes what dot install did, for your user only, so you can go back to
//! Ubuntu's own setup after trying these dotfiles. No password needed.
//!
//! - config links removed; your own files from before (<name>.orig) put back
//! - desktop look, shortcuts and settings back to Ubuntu's defaults
//! - the GNOME extensions it installed removed; the fonts and wallpaper it added deleted
//! - weekly reminder off, secret check off, saved website choices deleted
//!
//! Apps, Flatpaks and the system jobs stay unless you add --apps (they need root, and you
//! may have had some before): then it lists them, you untick any to keep, and it removes the
//! rest, through the root helper (one password). Only what the dotfiles added is listed (the
//! record, crate::added). Apps' own settings and data stay, so reinstalling one brings it
//! back as it was. The NVIDIA driver and Backups always stay; so does
//! ~/code/github/dotfiles. (bin/uninstall.sh did this before the dot app.)

use crate::added;
use crate::apps::{self, APP_PARTS, LOGIN_FILES};
use crate::choices::{Choices, PACKAGES, list_of};
use crate::fonts;
use crate::fresh::TOOLS;
use crate::install::{self, DCONF_FILES};
use crate::links;
use crate::paths::Paths;
use crate::root::Root;
use crate::step::{self, Ctx, cmd, have};
use crate::ui::{Answer, Event, Outcome, Question, Ui};
use dot_privileged::{AptAction, Op, UfwRule};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

#[derive(Debug, Clone, Default)]
pub struct Options {
    /// The apps and system parts too (a checklist).
    pub apps: bool,
    /// Don't ask: everything.
    pub yes: bool,
    /// Only say what it would do.
    pub dry_run: bool,
}

fn output(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim_end().to_owned())
}

fn works(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn path_cmd(program: &str, args: &[&str], path: &Path) -> Command {
    let mut c = cmd(program, args);
    c.arg(path);
    c
}

/// Removes a folder if it's empty (nothing in a dry run).
fn rmdir(ctx: &Ctx, dir: &Path) {
    if !ctx.dry_run {
        let _ = std::fs::remove_dir(dir);
    }
}

// --- What's for your user only --------------------------------------------------------

/// 1. The weekly reminder runs from a linked unit file, so it's switched off before the
///    links go.
fn reminder_off(ctx: &Ctx) -> Outcome {
    if !have("systemctl") || !works("systemctl", &["--user", "show-environment"]) {
        return Outcome::Skipped("no systemd user session".into());
    }
    ctx.run_quiet(cmd(
        "systemctl",
        &["--user", "disable", "--now", "dotfiles-reminder.timer"],
    ));
    ctx.did("weekly reminder off");
    // dot install's pointer to a dotfiles folder elsewhere
    let dropin = ctx
        .paths
        .home
        .join(".config/systemd/user/dotfiles-reminder.service.d/dotfiles-folder.conf");
    if dropin.is_file() {
        ctx.run(path_cmd("rm", &["-f"], &dropin));
        rmdir(ctx, dropin.parent().expect("a folder"));
    }
    Outcome::Done
}

/// 2. The links into the dotfiles go (only those: a file of yours with the same name stays),
///    then what was there before comes back: yours (.orig), or Ubuntu's default (/etc/skel).
fn unlink_configs(ctx: &Ctx) -> Outcome {
    let home = &ctx.paths.home;
    let (mut links_removed, mut put_back) = (0, 0);
    for f in links::config_files(&ctx.paths.config_dir(), PACKAGES) {
        let target = home.join(&f.rel);
        let ours = target.is_symlink()
            && std::fs::canonicalize(&target).ok() == std::fs::canonicalize(&f.source).ok();
        if ours {
            ctx.run(path_cmd("rm", &[], &target));
            links_removed += 1;
            // (Its folder too, if it's empty now; never one with anything else in it.)
            rmdir(ctx, target.parent().expect("in the home folder"));
        } else if target.exists() || target.is_symlink() {
            continue;
        }
        let orig = PathBuf::from(format!("{}.orig", target.display()));
        let skel = Path::new("/etc/skel").join(&f.rel);
        if orig.exists() {
            let mut c = path_cmd("mv", &[], &orig);
            c.arg(&target);
            ctx.run(c);
            ctx.did(format!("put back your {}", ctx.tilde(&target)));
            put_back += 1;
        } else if skel.is_file() {
            let mut c = path_cmd("cp", &[], &skel);
            c.arg(&target);
            ctx.run(c);
            ctx.did(format!("{}: Ubuntu's default", ctx.tilde(&target)));
            put_back += 1;
        }
    }
    ctx.did(format!(
        "{links_removed} links removed, {put_back} of your own files put back"
    ));
    // bat's theme cache still holds the Catppuccin theme: back to bat's own themes.
    if have("batcat")
        && links::bat_theme_ok()
        && ctx.run_quiet(cmd("batcat", &["cache", "--clear"]))
    {
        ctx.did("bat: back to its own themes");
    }
    Outcome::Done
}

/// Takes out the setting dot install put in ~/.claude/settings.json (only that, and only if
/// the record says the dotfiles added it), so Claude Code credits itself again.
fn claude_credit_back(ctx: &Ctx) -> Outcome {
    let file = crate::claude::settings_file(&ctx.paths.home);
    if !added::was_added(&ctx.paths.home, crate::claude::ADDED) || !crate::claude::credit_off(&file)
    {
        return Outcome::Skipped("not set by the dotfiles".into());
    }
    if ctx.dry_run {
        ctx.line(format!(
            "would take the credit setting out of {}",
            ctx.tilde(&file)
        ));
        return Outcome::Done;
    }
    match crate::claude::remove_credit_setting(&file) {
        Ok(_) => {
            ctx.did(format!(
                "Claude's credit setting taken out of {}",
                ctx.tilde(&file)
            ));
            Outcome::Done
        }
        Err(e) => {
            ctx.warn(e);
            Outcome::Failed("couldn't change Claude Code's settings".into())
        }
    }
}

/// 3. ~/.gitconfig was a link that included your name and email from
///    ~/.config/git/user.gitconfig. They're kept, so your commits still have a name.
fn keep_git_identity(ctx: &Ctx) -> Outcome {
    let f = ctx.paths.home.join(".config/git/user.gitconfig");
    if !f.is_file() {
        return Outcome::Skipped("no saved git name and email".into());
    }
    let file = f.to_string_lossy();
    let saved = |k: &str| output("git", &["config", "--file", &file, k]).unwrap_or_default();
    let (name, email) = (saved("user.name"), saved("user.email"));
    let global = output("git", &["config", "--global", "user.name"]).unwrap_or_default();
    if global.is_empty() && !name.is_empty() {
        ctx.run(cmd("git", &["config", "--global", "user.name", &name]));
        ctx.run(cmd("git", &["config", "--global", "user.email", &email]));
        ctx.did(format!(
            "git name and email kept in ~/.gitconfig: {name} <{email}>"
        ));
    } else {
        ctx.line(format!("git name and email already set: {global}"));
    }
    Outcome::Done
}

/// The dconf keys in the saved desktop settings (setup/*.dconf), as full paths: what dot
/// install loaded. Not Backups' (automatic backups keep running).
pub fn saved_keys(setup: &Path) -> Vec<String> {
    let section = regex::Regex::new(r"^\[(.*)\]$").expect("a regex");
    let key = regex::Regex::new(r"^([A-Za-z0-9-]+)=").expect("a regex");
    let mut out = Vec::new();
    for (file, prefix) in DCONF_FILES {
        let Ok(text) = std::fs::read_to_string(setup.join(file)) else {
            continue;
        };
        let mut current: Option<String> = None;
        for line in text.lines() {
            if let Some(m) = section.captures(line.trim()) {
                current = Some(m[1].trim_matches('/').to_owned());
            } else if let (Some(s), Some(m)) = (&current, key.captures(line)) {
                let path = format!("{prefix}{s}/{}", &m[1]).replace("//", "/");
                if !path.contains("deja-dup") {
                    out.push(path);
                }
            }
        }
    }
    out
}

/// 4. Every setting dot install loaded goes back to Ubuntu's default, and the dock,
///    extensions and wallpaper too. Backups' settings stay, so automatic backups keep
///    running.
fn reset_desktop(ctx: &Ctx) -> Outcome {
    if !have("dconf") {
        return Outcome::Skipped("dconf isn't installed (no desktop)".into());
    }
    let keys = saved_keys(&ctx.paths.setup());
    if ctx.dry_run {
        // (the count, not each key)
        ctx.line(format!(
            "would reset {} settings from setup/*.dconf to Ubuntu's defaults",
            keys.len()
        ));
    } else {
        for k in &keys {
            let _ = works("dconf", &["reset", k]);
        }
    }
    if have("gsettings") {
        for (schema, key) in [
            ("org.gnome.shell", "favorite-apps"),
            ("org.gnome.shell", "enabled-extensions"),
            ("org.gnome.shell", "disabled-extensions"),
            ("org.gnome.desktop.background", "picture-uri"),
            ("org.gnome.desktop.background", "picture-uri-dark"),
            ("org.gnome.desktop.screensaver", "picture-uri"),
        ] {
            ctx.run(cmd("gsettings", &["reset", schema, key]));
        }
    }
    ctx.did(format!(
        "{} settings back to Ubuntu's defaults, plus the dock, extensions and wallpaper",
        keys.len()
    ));
    Outcome::Done
}

/// 5. The extensions dot install downloaded (Ubuntu's own ones, and ones you had before,
///    stay).
fn remove_extensions(ctx: &Ctx) -> Outcome {
    if !have("gnome-extensions") {
        return Outcome::Skipped("gnome-extensions isn't installed".into());
    }
    let home = &ctx.paths.home;
    let list = list_of(
        &std::fs::read_to_string(ctx.paths.setup().join("gnome-extensions.txt"))
            .unwrap_or_default(),
    );
    let (mut removed, mut kept) = (0, Vec::new());
    for uuid in list {
        let dir = home.join(".local/share/gnome-shell/extensions").join(&uuid);
        if !dir.is_dir() {
            continue;
        }
        if !added::was_added(home, &format!("extension:{uuid}")) {
            kept.push(uuid);
            continue;
        }
        if !ctx.run(cmd("gnome-extensions", &["uninstall", &uuid])) {
            ctx.run(path_cmd("rm", &["-rf"], &dir));
        }
        ctx.did(uuid);
        removed += 1;
    }
    if removed == 0 {
        ctx.line("none installed");
    }
    if !kept.is_empty() {
        ctx.note(format!(
            "kept (you had them before the dotfiles): {}",
            kept.join(" ")
        ));
    }
    Outcome::Done
}

/// 6. The fonts and wallpaper dot install downloaded.
fn remove_fonts_wallpaper(ctx: &Ctx) -> Outcome {
    let home = &ctx.paths.home;
    let mut removed = false;
    for d in [fonts::mono_font_dir(home), fonts::nerd_font_dir(home)] {
        if d.is_dir() {
            ctx.run(path_cmd("rm", &["-rf"], &d));
            ctx.did(ctx.tilde(&d));
            removed = true;
        }
    }
    if removed && have("fc-cache") {
        ctx.run_quiet(cmd("fc-cache", &["-f"])); // (a warning here is harmless)
    }
    let wall = install::wallpaper(ctx);
    if wall.is_file() {
        ctx.run(path_cmd("rm", &["-f"], &wall));
        rmdir(ctx, wall.parent().expect("a folder"));
        ctx.did(ctx.tilde(&wall));
    }
    Outcome::Done
}

/// 7. Copies dot install made (put_file): the font settings in each Flatpak app, and apps
///    that start at login. Removed only if unchanged; your earlier file (.orig) comes back.
fn remove_copies(ctx: &Ctx) -> Outcome {
    let home = &ctx.paths.home;
    let fonts_conf = ctx
        .paths
        .config_dir()
        .join("fontconfig/.config/fontconfig/fonts.conf");
    let mut copies: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut apps_dirs: Vec<PathBuf> = std::fs::read_dir(home.join(".var/app"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    apps_dirs.sort();
    for app in apps_dirs {
        copies.push((app.join("config/fontconfig/fonts.conf"), fonts_conf.clone()));
    }
    let mut autostart: Vec<PathBuf> = std::fs::read_dir(home.join(".config/autostart"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "desktop"))
        .collect();
    autostart.sort();
    for f in autostart {
        let saved = ctx
            .paths
            .setup()
            .join("apps/autostart")
            .join(f.file_name().expect("a file"));
        copies.push((f, saved));
    }
    let mut n = 0;
    for (f, saved) in copies {
        let same = match (std::fs::read(&saved), std::fs::read(&f)) {
            (Ok(s), Ok(here)) => step::fill_home_bytes(&s, home) == here,
            _ => false,
        };
        if !same {
            continue;
        }
        ctx.run(path_cmd("rm", &["-f"], &f));
        n += 1;
        let orig = PathBuf::from(format!("{}.orig", f.display()));
        if orig.is_file() {
            let mut c = path_cmd("mv", &[], &orig);
            c.arg(&f);
            ctx.run(c);
        }
    }
    for f in [
        ".config/mimeapps.list",
        ".config/qBittorrent/qBittorrent.conf",
        ".config/monitors.xml",
    ] {
        let f = home.join(f);
        let orig = PathBuf::from(format!("{}.orig", f.display()));
        if orig.is_file() {
            let mut c = path_cmd("mv", &[], &orig);
            c.arg(&f);
            if ctx.run(c) {
                ctx.did(format!("put back your {}", ctx.tilde(&f)));
            }
        }
    }
    ctx.did(format!("{n} copies removed"));
    Outcome::Done
}

/// 8. The secret check (git hooks), and the website's saved choices.
fn safety_off(ctx: &Ctx) -> Outcome {
    let hooks = ctx.paths.dotfiles.join(".githooks");
    for d in [&ctx.paths.dotfiles, &ctx.paths.vault] {
        if !d.join(".git").is_dir() {
            continue;
        }
        let set = output(
            "git",
            &["-C", &d.to_string_lossy(), "config", "core.hooksPath"],
        )
        .unwrap_or_default();
        if Path::new(&set) == hooks {
            let mut c = cmd("git", &["-C"]);
            c.arg(d).args(["config", "--unset", "core.hooksPath"]);
            if ctx.run(c) {
                ctx.did(format!("secret check off: {}", ctx.tilde(d)));
            }
        }
    }
    let choices = ctx.paths.home.join(".config/dotfiles");
    if choices.is_dir() {
        ctx.run(path_cmd("rm", &["-rf"], &choices));
        ctx.did("saved choices deleted (~/.config/dotfiles)");
    }
    Outcome::Done
}

// --- --apps: the apps and system parts too --------------------------------------------

/// What one thing in the checklist removes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    /// Packages, and the update source and key files that came with them.
    Apt {
        packages: Vec<String>,
        files: Vec<String>,
    },
    Flatpak(String),
    /// The weekly and monthly jobs.
    Jobs(Vec<String>),
    /// The login screen's look: these files, then dconf compiles what's left.
    LoginScreen(Vec<String>),
    Firewall,
    SnapFirefox,
}

/// Each app and system part the dotfiles added that's still here, with its label: only
/// what the record says they added (all of it on a computer set up before the record).
pub fn app_items(paths: &Paths) -> Vec<(String, Part)> {
    let home = &paths.home;
    let added = |item: &str| added::was_added(home, item);
    let mut out = Vec::new();
    // Apps from their makers, if one of their packages is installed
    for e in apps::entries() {
        let Some((choice, packages, files)) = APP_PARTS.iter().find(|(c, _, _)| *c == e.choice)
        else {
            continue;
        };
        if added(choice) && packages.iter().any(|p| apps::installed(p)) {
            let name = e.name.split(" (").next().unwrap_or(e.name);
            out.push((
                name.to_owned(),
                Part::Apt {
                    packages: packages.iter().map(|p| (*p).to_owned()).collect(),
                    files: files.iter().map(|f| (*f).to_owned()).collect(),
                },
            ));
        }
    }
    // Ubuntu apps from setup/apt-packages.txt, except ones Ubuntu's own desktop includes
    // (like Backups): those were there before.
    let desktop = output(
        "apt-cache",
        &["depends", "ubuntu-desktop", "ubuntu-desktop-minimal"],
    )
    .unwrap_or_default();
    let in_desktop = |p: &str| {
        desktop.lines().any(|l| {
            let l = l.trim_start();
            (l.starts_with("Depends:") || l.starts_with("Recommends:"))
                && l.split_whitespace().nth(1) == Some(p)
        })
    };
    let list = |name: &str| {
        list_of(&std::fs::read_to_string(paths.setup().join(name)).unwrap_or_default())
    };
    let ubuntu: Vec<String> = list("apt-packages.txt")
        .into_iter()
        .filter(|p| apps::installed(p) && !in_desktop(p) && added(&format!("pkg:{p}")))
        .collect();
    if !ubuntu.is_empty() {
        out.push((
            format!("Ubuntu apps: {}", ubuntu.join(" ")),
            Part::Apt {
                packages: ubuntu,
                files: vec![],
            },
        ));
    }
    // The tools to build the dot app (the "dev" choice)
    let dev: Vec<String> = apps::dev_packages(&paths.setup())
        .into_iter()
        .filter(|p| apps::installed(p) && added(&format!("pkg:{p}")))
        .collect();
    if !dev.is_empty() {
        out.push((
            format!("Development tools: {}", dev.join(" ")),
            Part::Apt {
                packages: dev,
                files: vec![],
            },
        ));
    }
    // Terminal tools, except the general ones other things use
    let tools: Vec<String> = TOOLS
        .iter()
        .filter(|p| !["git", "curl", "gh", "flatpak"].contains(p))
        .filter(|p| apps::installed(p) && added(&format!("pkg:{p}")))
        .map(|p| (*p).to_owned())
        .collect();
    if !tools.is_empty() {
        out.push((
            format!("Terminal tools: {}", tools.join(" ")),
            Part::Apt {
                packages: tools,
                files: vec![],
            },
        ));
    }
    if have("flatpak") {
        let saved = list("flatpaks.txt");
        for line in output("flatpak", &["list", "--app", "--columns=application,name"])
            .unwrap_or_default()
            .lines()
        {
            if let Some((id, name)) = line.split_once('\t')
                && saved.iter().any(|s| s == id)
                && added(&format!("flatpak:{id}"))
            {
                out.push((format!("{name} (Flatpak)"), Part::Flatpak(id.to_owned())));
            }
        }
    }
    let jobs = [
        "/etc/cron.weekly/system-update",
        "/etc/cron.monthly/system-cleanup",
    ];
    if jobs.iter().any(|j| Path::new(j).is_file()) {
        out.push((
            "Weekly updates and monthly clean-up".into(),
            Part::Jobs(jobs.iter().map(|j| (*j).to_owned()).collect()),
        ));
    }
    // The login screen's look (dot apps): its settings, background, and our profile only
    let (settings, profile, background) = LOGIN_FILES;
    if Path::new(settings).is_file() {
        let mut files = vec![settings.to_owned(), background.to_owned()];
        let ours = std::fs::read_to_string(profile)
            .ok()
            .and_then(|t| {
                t.lines()
                    .next()
                    .map(|l| l.starts_with("# Written by ~/dotfiles"))
            })
            .unwrap_or(false);
        if ours {
            files.push(profile.to_owned());
        }
        out.push((
            "The login screen's look (back to Ubuntu's)".into(),
            Part::LoginScreen(files),
        ));
    }
    let firewall_on = std::fs::read_to_string("/etc/ufw/ufw.conf")
        .is_ok_and(|t| t.lines().any(|l| l == "ENABLED=yes"));
    if firewall_on && added("firewall") {
        out.push(("Firewall (switch it off)".into(), Part::Firewall));
    }
    if have("snap") && added("snapfirefox") && !works("snap", &["list", "firefox"]) {
        out.push((
            "Ubuntu's Snap Firefox (put it back)".into(),
            Part::SnapFirefox,
        ));
    }
    out
}

/// The update source files a PPA added (OBS's: one named after each Ubuntu release).
fn ppa_files(ppa: &str) -> Vec<String> {
    let Some(name) = ppa.strip_prefix("ppa:") else {
        return vec![];
    };
    let prefix = format!(
        "{}-ubuntu-{}-",
        name.split('/').next().unwrap_or(""),
        name.split('/').nth(1).unwrap_or("")
    );
    let mut out: Vec<String> = std::fs::read_dir("/etc/apt/sources.list.d")
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().to_string_lossy().into_owned())
        .filter(|p| {
            Path::new(p)
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with(&prefix))
        })
        .collect();
    out.sort();
    out
}

fn root_op(ctx: &Ctx, root: &Root, op: Op) -> bool {
    root.run(ctx.ui, op)
}

fn remove_apt_apps(ctx: &Ctx, root: &Root, chosen: &[Part]) -> Outcome {
    let mut packages = Vec::new();
    let mut files = Vec::new();
    for p in chosen {
        if let Part::Apt {
            packages: ps,
            files: fs,
        } = p
        {
            packages.extend(ps.iter().filter(|p| apps::installed(p)).cloned());
            files.extend(fs.iter().cloned());
        }
    }
    if packages.is_empty() {
        return Outcome::Skipped("none chosen".into());
    }
    ctx.line(packages.join(" "));
    let mut ok = root_op(
        ctx,
        root,
        Op::AptGet {
            action: AptAction::Remove,
            packages,
        },
    );
    // Their update sources and keys, so apt stops checking them
    for f in files {
        let paths = if f.starts_with("ppa:") {
            ppa_files(&f)
        } else {
            vec![f]
        };
        for path in paths {
            if Path::new(&path).exists() {
                ok &= root_op(ctx, root, Op::RemoveFile { path: path.clone() });
                ctx.did(format!("removed {path}"));
            }
        }
    }
    // What only they needed
    ok &= root_op(
        ctx,
        root,
        Op::AptGet {
            action: AptAction::Autoremove,
            packages: vec![],
        },
    );
    if ok {
        Outcome::Done
    } else {
        Outcome::Failed("some of it couldn't be removed".into())
    }
}

fn remove_flatpak_apps(ctx: &Ctx, chosen: &[Part]) -> Outcome {
    let ids: Vec<&str> = chosen
        .iter()
        .filter_map(|p| match p {
            Part::Flatpak(id) => Some(id.as_str()),
            _ => None,
        })
        .collect();
    if ids.is_empty() {
        return Outcome::Skipped("none chosen".into());
    }
    ctx.line(ids.join(" "));
    let mut c = cmd("flatpak", &["uninstall", "-y", "--noninteractive"]);
    c.args(&ids);
    let ok = ctx.quiet(&format!("Removing {} Flatpak apps", ids.len()), c);
    ctx.quiet(
        "Removing runtimes nothing uses",
        cmd(
            "flatpak",
            &["uninstall", "-y", "--noninteractive", "--unused"],
        ),
    );
    if ok {
        Outcome::Done
    } else {
        Outcome::Failed("flatpak couldn't remove them all".into())
    }
}

fn remove_system_parts(ctx: &Ctx, root: &Root, chosen: &[Part]) -> Outcome {
    let (mut any, mut ok) = (false, true);
    for p in chosen {
        match p {
            Part::Jobs(files) | Part::LoginScreen(files) => {
                any = true;
                for f in files {
                    if Path::new(f).exists() {
                        ok &= root_op(ctx, root, Op::RemoveFile { path: f.clone() });
                        ctx.did(format!("removed {f}"));
                    }
                }
                if matches!(p, Part::LoginScreen(_)) && root_op(ctx, root, Op::DconfUpdate {}) {
                    ctx.did("login screen back to Ubuntu's look (from the next login screen)");
                }
            }
            Part::Firewall => {
                any = true;
                if root_op(
                    ctx,
                    root,
                    Op::Ufw {
                        rule: UfwRule::Disable,
                    },
                ) {
                    ctx.did("firewall off");
                } else {
                    ok = false;
                }
            }
            Part::SnapFirefox => {
                any = true;
                ok &= root_op(ctx, root, Op::InstallSnapFirefox {});
            }
            Part::Apt { .. } | Part::Flatpak(_) => {}
        }
    }
    if !any {
        Outcome::Skipped("none chosen".into())
    } else if ok {
        Outcome::Done
    } else {
        Outcome::Failed("some of it couldn't be undone".into())
    }
}

/// Runs dot uninstall. The exit code: 0 worked (or you chose not to), 1 a step failed.
pub fn run(paths: &Paths, ui: &dyn Ui, root: &Root, o: &Options) -> u8 {
    ui.event(Event::Header {
        title: "Undo the dotfiles".into(),
        lines: vec![
            "Removes the config links (your own files from before come back), resets the".into(),
            "desktop look, shortcuts and settings to Ubuntu's, removes the extensions, fonts and"
                .into(),
            "wallpaper it added, and switches off the reminder and the secret check.".into(),
            "With --apps it also removes the apps, Flatpaks and system jobs you pick.".into(),
        ],
    });
    let choices = Choices::load(&paths.choices_file());
    let ctx = Ctx {
        paths,
        choices: &choices,
        ui,
        dry_run: o.dry_run,
    };
    if o.dry_run {
        ctx.note("Dry run: shows what it would do, changes nothing.");
    }
    let user = std::env::var("USER")
        .ok()
        .filter(|u| !u.is_empty())
        .or_else(|| output("id", &["-un"]))
        .unwrap_or_else(|| "you".into());
    let go = o.yes
        || ui.ask(Question::YesNo {
            text: format!("Undo the dotfiles for {user}?"),
            default: true,
        }) == Answer::Yes;
    if !go {
        ui.event(Event::Text("Nothing changed.".into()));
        return 0;
    }
    let mut chosen: Vec<Part> = Vec::new();
    if o.apps {
        let items = app_items(paths);
        if items.is_empty() {
            ctx.note("no apps or system parts from the dotfiles found");
        } else if o.yes {
            chosen = items.into_iter().map(|(_, p)| p).collect();
        } else {
            let answer = ui.ask(Question::Checklist {
                title: "Remove these too? (Their settings and data stay. The NVIDIA driver and Backups stay.)".into(),
                items: items
                    .iter()
                    .enumerate()
                    .map(|(i, (label, _))| (i.to_string(), label.clone()))
                    .collect(),
                done: vec![],
            });
            let Answer::Picked(ids) = answer else {
                ui.event(Event::Text("Nothing changed.".into()));
                return 0;
            };
            chosen = items
                .into_iter()
                .enumerate()
                .filter(|(i, _)| ids.contains(&i.to_string()))
                .map(|(_, (_, p))| p)
                .collect();
        }
    }

    type Step<'a> = Box<dyn Fn(&Ctx) -> Outcome + 'a>;
    let mut steps: Vec<(&str, Step)> = vec![
        ("Weekly reminder off", Box::new(reminder_off)),
        (
            "Config links removed, your own files back",
            Box::new(unlink_configs),
        ),
        ("Git name and email kept", Box::new(keep_git_identity)),
        (
            "Claude Code's credit setting back",
            Box::new(claude_credit_back),
        ),
        (
            "Desktop look, shortcuts and settings back to Ubuntu's",
            Box::new(reset_desktop),
        ),
        ("GNOME extensions it installed", Box::new(remove_extensions)),
        (
            "Fonts and wallpaper it downloaded",
            Box::new(remove_fonts_wallpaper),
        ),
        (
            "Copies in Flatpak apps and login apps",
            Box::new(remove_copies),
        ),
        (
            "Secret check off, saved choices deleted",
            Box::new(safety_off),
        ),
    ];
    if !chosen.is_empty() {
        let chosen = &chosen;
        steps.push((
            "Apps removed",
            Box::new(move |c| remove_apt_apps(c, root, chosen)),
        ));
        steps.push((
            "Flatpak apps removed",
            Box::new(move |c| remove_flatpak_apps(c, chosen)),
        ));
        steps.push((
            "System jobs, login screen, firewall, Snap Firefox",
            Box::new(move |c| remove_system_parts(c, root, chosen)),
        ));
    }
    ui.event(Event::Plan(
        steps.iter().map(|(t, _)| (*t).to_owned()).collect(),
    ));
    let mut results = Vec::new();
    for (i, (title, step)) in steps.iter().enumerate() {
        ui.event(Event::Begin {
            id: i.to_string(),
            label: (*title).to_owned(),
        });
        let t0 = Instant::now();
        let outcome = step(&ctx);
        ui.event(Event::End {
            id: i.to_string(),
            outcome: outcome.clone(),
        });
        results.push(((*title).to_owned(), outcome, t0.elapsed().as_secs()));
    }
    let failed = results
        .iter()
        .any(|(_, o, _)| matches!(o, Outcome::Failed(_)));
    ui.event(Event::Summary(results));
    if o.dry_run {
        return u8::from(failed);
    }
    // Everything the dotfiles added was offered: what you kept is yours now, so a later
    // uninstall doesn't offer it again (and a later install records afresh).
    let record = added::file_in(&paths.home);
    if o.apps && record.is_file() {
        let date = output("date", &["+%F"]).unwrap_or_default();
        let _ = std::fs::write(
            &record,
            format!(
                "# What the dotfiles added to this computer (dot uninstall removes only these).\n# Emptied by dot uninstall --apps on {date}: what you kept is yours.\n"
            ),
        );
    }
    let mut todo = vec![
        "\nStill to do".to_owned(),
        "    • Log out and back in, so GNOME drops the removed extensions and fonts".to_owned(),
    ];
    todo.push(if o.apps {
        "    • Kept on purpose: the NVIDIA driver (removing it can leave you without a screen) and Backups".to_owned()
    } else {
        "    • Apps, Flatpaks and system jobs are still installed. To remove them too: dot uninstall --apps".to_owned()
    });
    todo.push("    • VS Code theme, if VS Code stays: code --uninstall-extension $(cat ~/code/github/dotfiles/setup/vscode-extensions.txt)".to_owned());
    todo.push("    • The dotfiles folder: rm -rf ~/code/github/dotfiles".to_owned());
    ui.event(Event::Text(todo.join("\n")));
    u8::from(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_dot_install_loaded_but_not_backups() {
        let t = tempfile::tempdir().unwrap();
        std::fs::write(
            t.path().join("gnome-desktop.dconf"),
            "# a comment\n[desktop/interface]\ncolor-scheme='prefer-dark'\n\n[mutter]\ndynamic-workspaces=false\n",
        )
        .unwrap();
        std::fs::write(
            t.path().join("desktop-settings.dconf"),
            "[org/gnome/deja-dup]\nperiodic=true\n\n[org/gnome/desktop/sound]\ntheme-name='freedesktop'\n",
        )
        .unwrap();
        assert_eq!(
            saved_keys(t.path()),
            [
                "/org/gnome/desktop/interface/color-scheme",
                "/org/gnome/mutter/dynamic-workspaces",
                "/org/gnome/desktop/sound/theme-name"
            ]
        );
    }
}
