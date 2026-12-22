//! dot install: sets up this computer from the dotfiles, without sudo. Safe to run more than
//! once. If one step fails the others still run, and failures are listed at the end. Step
//! for step (as bin/install.sh did before it): config links, fonts, VS Code extensions, Flatpak apps, Roboto in them, GNOME
//! extensions, the desktop's settings, wallpaper, app settings, Obsidian, and the safety checks.
//!
//! Settings from the environment: DRY_RUN=1 (only say what it would change, though downloads are
//! still made and checked), DEFER_DESKTOP=1 (leave the look to the end, as dot fresh does
//! through [`DEFER_DESKTOP`]), FLATPAKS_WAIT=1, REINSTALL_EXTENSIONS=1, EXTENSIONS_SITE, FLATPAKS_BG,
//! DOTFILES_GIT_NAME and DOTFILES_GIT_EMAIL (from the website).

use crate::applied;
use crate::choices::{Choices, list_of};
use crate::fonts;
use crate::links;
use crate::paths::Paths;
use crate::step::{self, Ctx, cmd, env_on, have};
use crate::ui::{Answer, Event, Outcome, Question, StepName, Ui};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Don't ask before starting (--yes).
    pub yes: bool,
    /// Only say what it would change.
    pub dry_run: bool,
    /// Only the visible part, in one go (dot fresh runs this right before restarting).
    pub desktop_only: bool,
}

type Step = fn(&Ctx) -> Outcome;

/// Download the GNOME extensions again even if installed (dot upgrade sets it: a new Ubuntu
/// release brings a new GNOME). REINSTALL_EXTENSIONS=1 in the environment does the same.
pub static REINSTALL_EXTENSIONS: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
/// Leave the desktop's look to the very end (dot fresh sets it: the screen doesn't change
/// halfway through). DEFER_DESKTOP=1 does the same.
pub static DEFER_DESKTOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Wait for dot fresh's background Flatpak install, then check it. FLATPAKS_WAIT=1 too.
pub static FLATPAKS_WAIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Runs `f` with [`REINSTALL_EXTENSIONS`] on, and only `f`: the window stays open after a dot
/// upgrade, and its later dot installs mustn't download every extension again.
pub fn reinstalling_extensions<T>(f: impl FnOnce() -> T) -> T {
    REINSTALL_EXTENSIONS.store(true, std::sync::atomic::Ordering::Relaxed);
    let out = f();
    REINSTALL_EXTENSIONS.store(false, std::sync::atomic::Ordering::Relaxed);
    out
}

fn set(flag: &std::sync::atomic::AtomicBool, env: &str) -> bool {
    env_on(env) || flag.load(std::sync::atomic::Ordering::Relaxed)
}

/// The steps, in order: (title, step).
pub const STEPS: &[(&str, Step)] = &[
    ("Linking config files", links::link_configs),
    (
        "Claude Code settings, with no AI credit in commits",
        claude_settings,
    ),
    (
        "Fonts (Roboto Mono and RobotoMono Nerd Font)",
        fonts::install_fonts,
    ),
    ("VS Code extensions", vscode_extensions),
    ("Flatpak apps", flatpaks),
    ("Roboto in Flatpak apps", flatpak_fonts),
    ("GNOME extensions", gnome_extensions),
    (
        "Desktop look, shortcuts and settings, extension settings and dock",
        gnome_settings,
    ),
    ("Wallpaper and lock screen", wallpaper_step),
    (
        "App settings (login apps, default apps, qBittorrent)",
        app_settings,
    ),
    ("Obsidian vault and settings", obsidian),
    (
        "Secret check, signed commits and weekly reminder",
        safety_checks,
    ),
];

const DESKTOP_ONLY: &[(&str, Step)] = &[
    (
        "Desktop look, shortcuts and settings, extensions on or off",
        gnome_settings,
    ),
    ("Allow GNOME extensions", allow_extensions),
    ("Wallpaper and lock screen", wallpaper_step),
];

/// Runs dot install. The exit code: 0 everything worked (or skipped), 1 a step failed.
pub fn run(paths: &Paths, ui: &dyn Ui, o: &Options) -> u8 {
    let choices = Choices::load(&paths.choices_file());
    let ctx = Ctx {
        paths,
        choices: &choices,
        ui,
        dry_run: o.dry_run,
    };
    if o.desktop_only {
        return run_steps(&ctx, DESKTOP_ONLY);
    }
    let mut title = "Set up configs and desktop".to_owned();
    if o.dry_run {
        title += " (dry run: changes nothing)";
    }
    ui.event(Event::Header {
        title,
        lines: vec![
            "Config links, Roboto fonts, VS Code extensions, Flatpak apps, GNOME extensions,"
                .into(),
            "desktop look, shortcuts and settings, wallpaper, app settings, Obsidian,".into(),
            "secret check before commits and a weekly reminder. No sudo needed.".into(),
            "Files it replaces are kept as <name>.orig (the first time) or <name>.prev.".into(),
        ],
    });
    if o.dry_run {
        ctx.note("Dry run: shows what it would change. Downloads are made and checked, nothing is installed.");
    }
    if !o.yes
        && ui.ask(Question::YesNo {
            text: "Continue?".into(),
            yes: "Continue",
            no: "Cancel",
            default: true,
        }) != Answer::Yes
    {
        ui.event(Event::Text("Nothing changed.".into()));
        return 0;
    }
    if !o.dry_run {
        git_identity(&ctx);
    }
    let code = run_steps(&ctx, STEPS);
    if !o.dry_run {
        ui.event(Event::Text("\nStill to do yourself".into()));
        for n in [
            "Run dot apps (apps, NVIDIA driver, weekly updates), then dot install again for VS Code's extensions and Obsidian",
            "Log out and back in (starts the GNOME extensions), then open a new terminal",
            "Sign in to your apps (Steam, browsers, Discord, Backups/Google Drive)",
        ] {
            ctx.note(n);
        }
    }
    code
}

/// A step's plain name, when its title has commits, commands or the like in it.
fn plain_step(title: &str) -> Option<&'static str> {
    Some(match title {
        "Claude Code settings, with no AI credit in commits" => {
            "Claude Code settings, with no AI credit in your work"
        }
        "Secret check, signed commits and weekly reminder" => {
            "Safety checks and the weekly reminder"
        }
        _ => return None,
    })
}

/// Runs steps in order, each to the end even when one fails, then the summary.
pub fn run_steps(ctx: &Ctx, steps: &[(&str, Step)]) -> u8 {
    ctx.ui.event(Event::Plan(
        steps
            .iter()
            .map(|(t, _)| StepName::maybe_plain(*t, plain_step(t)))
            .collect(),
    ));
    let mut results = Vec::new();
    for (i, (title, step)) in steps.iter().enumerate() {
        let id = i.to_string();
        ctx.ui.event(Event::Begin {
            id: id.clone(),
            label: title.to_string(),
            plain: plain_step(title).map(Into::into),
        });
        let t0 = Instant::now();
        let outcome = step(ctx);
        ctx.ui.event(Event::End {
            id,
            outcome: outcome.clone(),
        });
        results.push((title.to_string(), outcome, t0.elapsed().as_secs()));
    }
    let failed = results
        .iter()
        .any(|(_, o, _)| matches!(o, Outcome::Failed(_)));
    ctx.ui.event(Event::Summary(results));
    u8::from(failed)
}

/// Not chosen on the website: the step is skipped, saying so.
fn not_chosen() -> Outcome {
    Outcome::Skipped("not chosen".into())
}

fn setup_list(ctx: &Ctx, name: &str) -> Vec<String> {
    list_of(&std::fs::read_to_string(ctx.paths.setup().join(name)).unwrap_or_default())
}

// --- Your name and email for git commits ----------------------------------------------------

/// Asks once per computer (kept in ~/.config/git/user.gitconfig, not in the repo). The
/// website's DOTFILES_GIT_NAME and DOTFILES_GIT_EMAIL answer it without asking.
fn git_identity(ctx: &Ctx) {
    let file = ctx.paths.home.join(".config/git/user.gitconfig");
    // (The file alone doesn't say: it can hold another setting, or have been left empty.)
    let has = |k: &str| {
        let f = file.to_string_lossy();
        ctx.output_of(cmd("git", &["config", "--file", &f, "--get", k]))
            .is_some_and(|v| !v.trim().is_empty())
    };
    if file.exists() && has("user.name") && has("user.email") {
        return;
    }
    let env = |k: &str| std::env::var(k).unwrap_or_default();
    let (mut name, mut email) = (env("DOTFILES_GIT_NAME"), env("DOTFILES_GIT_EMAIL"));
    if name.is_empty() || email.is_empty() {
        let git = |k: &str| {
            ctx.output_of(cmd("git", &["config", "--get", k]))
                .unwrap_or_default()
                .trim()
                .to_owned()
        };
        let (mut def_name, mut def_email) = (git("user.name"), git("user.email"));
        if def_email.is_empty() {
            let saved =
                std::fs::read_to_string(ctx.paths.setup().join("git-identity")).unwrap_or_default();
            let field = |k: &str| {
                saved
                    .lines()
                    .find_map(|l| l.strip_prefix(k))
                    .unwrap_or_default()
                    .to_owned()
            };
            (def_name, def_email) = (field("name="), field("email="));
        }
        match ctx.ui.ask(Question::Identity {
            name: def_name,
            email: def_email,
        }) {
            Answer::Identity(n, e) if !n.trim().is_empty() && !e.trim().is_empty() => {
                (name, email) = (n.trim().to_owned(), e.trim().to_owned());
            }
            Answer::Cancel => return,
            _ => {
                ctx.warn("skipped: git will ask when you first commit");
                return;
            }
        }
    }
    let _ = std::fs::create_dir_all(file.parent().expect("a folder"));
    let f = file.to_string_lossy().into_owned();
    for (k, v) in [("user.name", &name), ("user.email", &email)] {
        let _ = ctx.output_of(cmd("git", &["config", "--file", &f, k, v]));
    }
    ctx.ui
        .event(Event::Done(format!("Commits will be by {name} <{email}>")));
}

// --- 3. VS Code extensions -------------------------------------------------------------------

fn vscode_extensions(ctx: &Ctx) -> Outcome {
    if !ctx.choices.chosen("app:code") {
        return not_chosen();
    }
    if !have("code") {
        return Outcome::Skipped("VS Code isn't installed yet".into());
    }
    let mut failed = Vec::new();
    // The ones already there (VS Code says "installed" for those too): left as they are.
    let there = ctx
        .output_of(cmd("code", &["--list-extensions"]))
        .unwrap_or_default()
        .to_lowercase();
    let there: Vec<&str> = there.lines().map(str::trim).collect();
    for ext in setup_list(ctx, "vscode-extensions.txt") {
        if there.contains(&ext.to_lowercase().as_str()) {
            continue;
        }
        let c = cmd("code", &["--install-extension", &ext]);
        if ctx.dry_run {
            ctx.run(c);
            continue;
        }
        // On a failure, VS Code's own last line says why ("not found", a network error, …).
        let mut c = c;
        match c.output() {
            Ok(o) if o.status.success() => ctx.did(&ext),
            out => {
                let text = out
                    .map(|o| {
                        format!(
                            "{}{}",
                            String::from_utf8_lossy(&o.stdout),
                            String::from_utf8_lossy(&o.stderr)
                        )
                    })
                    .unwrap_or_else(|e| e.to_string());
                let why = text
                    .lines()
                    .rev()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or("");
                ctx.warn(format!("{ext}: {why}"));
                failed.push(ext);
            }
        }
    }
    if failed.is_empty() {
        Outcome::Done
    } else {
        ctx.warn(format!(
            "couldn't install: {} (run dot install again)",
            failed.join(" ")
        ));
        Outcome::Failed(format!("{} not installed", failed.len()))
    }
}

// --- 4. Flatpak apps -----------------------------------------------------------------------

/// Where dot fresh's background Flatpak install keeps its .pid and .log.
pub fn flatpaks_bg() -> PathBuf {
    std::env::var_os("FLATPAKS_BG")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let dir = std::env::var_os("XDG_RUNTIME_DIR")
                .or_else(|| std::env::var_os("TMPDIR"))
                .map(PathBuf::from)
                .unwrap_or_else(|| "/tmp".into());
            dir.join("dotfiles-flatpaks")
        })
}

/// Is dot fresh's background Flatpak install still at it?
pub fn flatpaks_installing() -> bool {
    let pid =
        std::fs::read_to_string(format!("{}.pid", flatpaks_bg().display())).unwrap_or_default();
    let pid = pid.trim();
    !pid.is_empty()
        && pid.chars().all(|c| c.is_ascii_digit())
        && std::fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|c| {
            String::from_utf8_lossy(&c)
                .replace('\0', " ")
                .contains("flatpak install ")
        })
}

fn flatpaks(ctx: &Ctx) -> Outcome {
    if !have("flatpak") {
        return Outcome::Skipped("flatpak isn't installed (sudo apt install flatpak)".into());
    }
    let remotes = ctx
        .output_of(cmd("flatpak", &["remotes", "--columns=name"]))
        .unwrap_or_default();
    if !remotes.lines().any(|l| l.trim() == "flathub") {
        return Outcome::Skipped(
            "Flathub isn't set up. Run: sudo flatpak remote-add --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo".into(),
        );
    }
    let apps = ctx
        .choices
        .chosen_from(&setup_list(ctx, "flatpaks.txt"), "flatpak:");
    if apps.is_empty() {
        return Outcome::Skipped("no Flatpak apps chosen".into());
    }
    // Started in the background by dot fresh: the first run leaves them be, the second
    // (FLATPAKS_WAIT=1) waits for them, then checks below that they're all there.
    if flatpaks_installing() {
        if !set(&FLATPAKS_WAIT, "FLATPAKS_WAIT") {
            ctx.line("installing in the background (since the terminal tools), checked when dot install runs again");
            return Outcome::Done;
        }
        ctx.line("Waiting for the Flatpak apps (installing since the terminal tools)…");
        while flatpaks_installing() {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }
    let installed = || {
        ctx.output_of(cmd(
            "flatpak",
            &["list", "--app", "--columns=application,name"],
        ))
        .unwrap_or_default()
    };
    let install = |label: &str, ids: &[String]| {
        let mut c = cmd("flatpak", &["install", "-y", "--noninteractive", "flathub"]);
        c.args(ids);
        ctx.quiet(label, c)
    };
    install_flatpaks(ctx, &apps, &installed, &install)
}

/// Installs `apps`: all at once, and if that fails, the ones still missing one at a time.
/// (Flatpak installs none of them when Flathub doesn't have one, like an app taken off it.)
/// `installed` lists what's here (as [`new_flatpaks`] reads it). `install` installs some IDs.
fn install_flatpaks(
    ctx: &Ctx,
    apps: &[String],
    installed: &dyn Fn() -> String,
    install: &dyn Fn(&str, &[String]) -> bool,
) -> Outcome {
    let before = installed();
    let label = format!(
        "Installing {} Flatpak apps (already installed ones are skipped)",
        apps.len()
    );
    let mut failed: Vec<&str> = Vec::new();
    if !install(&label, apps) {
        let here = installed();
        let missing: Vec<&String> = apps
            .iter()
            .filter(|a| {
                !here
                    .lines()
                    .any(|l| l.split('\t').next() == Some(a.as_str()))
            })
            .collect();
        if missing.len() > 1 {
            ctx.warn("installing them together failed: now one app at a time, to find which");
        }
        for app in &missing {
            if missing.len() == 1 && apps.len() == 1
                || !install(&format!("Installing {app}"), std::slice::from_ref(app))
            {
                failed.push(app);
            }
        }
    }
    if !ctx.dry_run {
        for name in new_flatpaks(&before, &installed(), apps) {
            ctx.did(name);
        }
    }
    if failed.is_empty() {
        Outcome::Done
    } else {
        Outcome::Failed(format!("couldn't install: {}", failed.join(", ")))
    }
}

/// The apps (of `wanted`, by ID) in `after` and not in `before`, by their names: both are
/// `flatpak list --app --columns=application,name`, a tab between ID and name.
fn new_flatpaks(before: &str, after: &str, wanted: &[String]) -> Vec<String> {
    let ids = |text: &str| -> Vec<(String, String)> {
        text.lines()
            .filter_map(|l| {
                let (id, name) = l.split_once('\t').unwrap_or((l, l));
                let id = id.trim();
                (!id.is_empty()).then(|| (id.to_owned(), name.trim().to_owned()))
            })
            .collect()
    };
    let had = ids(before);
    ids(after)
        .into_iter()
        .filter(|(id, _)| wanted.contains(id) && !had.iter().any(|(h, _)| h == id))
        .map(|(id, name)| if name.is_empty() { id } else { name })
        .collect()
}

/// Flatpak apps read fontconfig from their own folder, not ~/.config/fontconfig, so each
/// gets a copy of the Roboto settings.
fn flatpak_fonts(ctx: &Ctx) -> Outcome {
    if !ctx.choices.chosen("desktop") {
        return not_chosen();
    }
    if !have("flatpak") {
        return Outcome::Skipped("flatpak isn't installed".into());
    }
    let conf = ctx
        .paths
        .config_dir()
        .join("fontconfig/.config/fontconfig/fonts.conf");
    let apps = ctx
        .output_of(cmd("flatpak", &["list", "--app", "--columns=application"]))
        .unwrap_or_default();
    let mut n = 0;
    for app in apps.lines().map(str::trim).filter(|a| !a.is_empty()) {
        let dst = ctx
            .paths
            .home
            .join(format!(".var/app/{app}/config/fontconfig/fonts.conf"));
        match ctx.put_file(&conf, &dst, false) {
            Ok(true) => n += 1,
            Ok(false) => {}
            Err(e) => {
                ctx.warn(e);
                return Outcome::Failed("couldn't write a fonts.conf".into());
            }
        }
    }
    if n > 0 {
        ctx.did(if n == 1 {
            "1 more Flatpak app uses Roboto".to_owned()
        } else {
            format!("{n} more Flatpak apps use Roboto")
        });
    } else {
        ctx.line("every Flatpak app already uses Roboto");
    }
    Outcome::Done
}

// --- 5. GNOME extensions --------------------------------------------------------------------

/// Why extensions.gnome.org gave no extension, from curl's answer: its HTTP code, or None
/// when curl couldn't reach it. None when it worked (200).
fn extension_problem(code: Option<&str>, site: &str, gnome: &str) -> Option<String> {
    match code {
        None => Some(format!("couldn't reach {site} (no internet?)")),
        Some("200") => None,
        Some("404") => Some(format!(
            "{site} has no version of it for GNOME {gnome} (yet)"
        )),
        Some(code) => Some(format!(
            "{site} answered with an error (HTTP {code}), try again later"
        )),
    }
}

/// Downloads the version of an extension made for this GNOME from extensions.gnome.org.
/// If it can't, says why (no internet isn't the same problem as no version for this GNOME,
/// which is common just after an Ubuntu upgrade).
fn download_extension(uuid: &str, gnome: &str, zip: &Path) -> Result<(), String> {
    let site =
        std::env::var("EXTENSIONS_SITE").unwrap_or_else(|_| "https://extensions.gnome.org".into());
    let shown = site.trim_start_matches("https://").to_owned();
    let json = PathBuf::from(format!("{}.json", zip.display()));
    let out = Command::new("curl")
        .arg("-sSG")
        .arg("-o")
        .arg(&json)
        .args(["-w", "%{http_code}"])
        .arg(format!("{site}/extension-info/"))
        .args(["--data-urlencode", &format!("uuid={uuid}")])
        .args(["--data-urlencode", &format!("shell_version={gnome}")])
        .output()
        .map_err(|_| format!("couldn't reach {shown} (no internet?)"))?;
    let code = out
        .status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned());
    if let Some(why) = extension_problem(code.as_deref(), &shown, gnome) {
        return Err(why);
    }
    let url = std::fs::read_to_string(&json)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v["download_url"].as_str().map(str::to_owned))
        .ok_or_else(|| format!("unexpected answer from {shown}"))?;
    let ok = Command::new("curl")
        .args(["-fsSL", "-o"])
        .arg(zip)
        .arg(format!("{site}{url}"))
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if ok {
        Ok(())
    } else {
        Err(format!(
            "found a version for GNOME {gnome}, but its download failed"
        ))
    }
}

/// gsettings' list of strings ("['a', 'b']", or "@as []" when empty) as a list. Each string
/// is in ' or " quotes (gsettings picks " for one with a ' in it), with \ before a quote or
/// a \ inside it, \n, \t, \r, \f, \v, \a and \b for those characters, and \uXXXX (or
/// \UXXXXXXXX) for any other that isn't printable.
pub fn gvariant_strings(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = text.trim().trim_start_matches("@as").chars();
    while let Some(c) = chars.next() {
        if c != '\'' && c != '"' {
            continue;
        }
        let mut s = String::new();
        loop {
            match chars.next() {
                None => return out,
                Some(q) if q == c => break,
                Some('\\') => match chars.next() {
                    None => return out,
                    Some(e) => s.push(match e {
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        'f' => '\u{c}',
                        'v' => '\u{b}',
                        'a' => '\u{7}',
                        'b' => '\u{8}',
                        'u' | 'U' => {
                            let n = if e == 'u' { 4 } else { 8 };
                            let hex: String = chars.by_ref().take(n).collect();
                            match u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                                Some(ch) if hex.len() == n => ch,
                                _ => return out,
                            }
                        }
                        e => e,
                    }),
                },
                Some(ch) => s.push(ch),
            }
        }
        out.push(s);
    }
    out
}

/// A list of strings for gsettings, the way Python prints one: ['a', 'b'] (a ' or \ inside
/// a string with a \ before it, so gsettings reads back the same strings).
pub fn gvariant_list(items: &[String]) -> String {
    let quoted: Vec<String> = items
        .iter()
        .map(|i| format!("'{}'", i.replace('\\', "\\\\").replace('\'', "\\'")))
        .collect();
    format!("[{}]", quoted.join(", "))
}

/// Switches an extension on or off in GNOME's two lists. Both, because its "disabled" list
/// wins over its "enabled" one: one that's in both stays off. Says whether anything changed.
fn switch_in_lists(on: &mut Vec<String>, off: &mut Vec<String>, uuid: &str, want: bool) -> bool {
    let (to, from) = if want { (on, off) } else { (off, on) };
    let mut changed = false;
    if from.iter().any(|u| u == uuid) {
        from.retain(|u| u != uuid);
        changed = true;
    }
    if !to.iter().any(|u| u == uuid) {
        to.push(uuid.to_owned());
        changed = true;
    }
    changed
}

/// gnome-desktop.dconf's text with its extension lists as setup/gnome-extensions.txt says:
/// that list decides. The two differ after a switch on the Add-ons page until Save to GitHub
/// writes this file again, and loading it as it is would undo the switch.
fn with_extensions_as_listed(dconf: &str, list: &str) -> String {
    const ON: &str = "enabled-extensions=";
    const OFF: &str = "disabled-extensions=";
    let value = |key: &str| {
        dconf
            .lines()
            .find_map(|l| l.strip_prefix(key))
            .map(gvariant_strings)
    };
    let (Some(mut on), Some(mut off)) = (value(ON), value(OFF)) else {
        return dconf.to_owned();
    };
    let mut changed = false;
    for l in crate::applist::lines(list) {
        changed |= switch_in_lists(&mut on, &mut off, l.id, !l.off);
    }
    if !changed {
        return dconf.to_owned();
    }
    dconf
        .lines()
        .map(|l| {
            if l.starts_with(ON) {
                format!("{ON}{}\n", gvariant_list(&on))
            } else if l.starts_with(OFF) {
                format!("{OFF}{}\n", gvariant_list(&off))
            } else {
                format!("{l}\n")
            }
        })
        .collect()
}

fn gnome_extensions(ctx: &Ctx) -> Outcome {
    if !ctx.choices.chosen("desktop") {
        return not_chosen();
    }
    let missing: Vec<&str> = ["gnome-extensions", "gnome-shell", "curl"]
        .into_iter()
        .filter(|c| !have(c))
        .collect();
    if !missing.is_empty() {
        return Outcome::Skipped(format!("needs {}", missing.join(" ")));
    }
    let version = ctx
        .output_of(cmd("gnome-shell", &["--version"]))
        .unwrap_or_default();
    let gnome: String = version
        .split(|c: char| !c.is_ascii_digit())
        .find(|w| !w.is_empty())
        .unwrap_or("")
        .to_owned();
    let Ok(tmp) = tempfile::tempdir() else {
        return Outcome::Failed("no temporary folder".into());
    };
    let zip = tmp.path().join("ext.zip");
    let defer = set(&DEFER_DESKTOP, "DEFER_DESKTOP");
    let mut failed = Vec::new();
    // The ones already there, asked once (`gnome-extensions list`: installed, on or off).
    let there = ctx
        .output_of(cmd("gnome-extensions", &["list"]))
        .unwrap_or_default();
    // Each saved one, downloaded. A "-uuid" line (switched off on the Add-ons page, for every
    // computer) is downloaded too, but left off.
    let saved =
        std::fs::read_to_string(ctx.paths.setup().join("gnome-extensions.txt")).unwrap_or_default();
    let saved: Vec<(String, bool)> = crate::applist::lines(&saved)
        .map(|l| (l.id.to_owned(), l.off))
        .collect();
    for (uuid, off) in saved {
        let was_there = there.lines().any(|l| l.trim() == uuid);
        let reinstall = env_on("REINSTALL_EXTENSIONS")
            || REINSTALL_EXTENSIONS.load(std::sync::atomic::Ordering::Relaxed);
        if !reinstall && was_there {
            ctx.line(format!("{uuid}: already installed"));
        } else if let Err(why) = download_extension(&uuid, &gnome, &zip) {
            // Not available for this GNOME (common just after an Ubuntu upgrade) or not
            // downloaded: left out, saying why. The others still go ahead.
            ctx.warn(format!("{uuid}: {why}"));
            failed.push(uuid);
            continue;
        } else if !ctx.run(cmd(
            "gnome-extensions",
            &["install", "--force", &zip.to_string_lossy()],
        )) {
            ctx.warn(format!(
                "{uuid}: downloaded, but gnome-extensions couldn't install it"
            ));
            failed.push(uuid);
            continue;
        } else {
            ctx.did(format!("{uuid}: installed"));
        }
        // Switched on, or off if it's saved as off (every other extension stays as it is).
        // Held back during dot fresh, which switches everything on just before its restart.
        if defer {
            continue;
        }
        let read = |key: &str| {
            gvariant_strings(
                &ctx.output_of(cmd("gsettings", &["get", "org.gnome.shell", key]))
                    .unwrap_or_default(),
            )
        };
        let (was_on, was_off) = (read("enabled-extensions"), read("disabled-extensions"));
        let (mut now_on, mut now_off) = (was_on.clone(), was_off.clone());
        if !switch_in_lists(&mut now_on, &mut now_off, &uuid, !off) {
            continue;
        }
        for (key, was, now) in [
            ("enabled-extensions", &was_on, &now_on),
            ("disabled-extensions", &was_off, &now_off),
        ] {
            if was != now {
                ctx.run(cmd(
                    "gsettings",
                    &["set", "org.gnome.shell", key, &gvariant_list(now)],
                ));
            }
        }
        if off && was_on.contains(&uuid) {
            ctx.did(format!("{uuid}: switched off, as saved"));
        } else if !off && was_there {
            ctx.did(format!("{uuid}: switched on"));
        }
    }
    let missing = |ctx: &Ctx, failed: &[String]| {
        ctx.warn(format!(
            "missing: {}. Try again later with dot install",
            failed.join(" ")
        ));
        Outcome::Failed(format!("{} missing", failed.len()))
    };
    if defer {
        ctx.note("downloaded, switched on at the end, just before the restart");
        return if failed.is_empty() {
            Outcome::Done
        } else {
            missing(ctx, &failed)
        };
    }
    let were_off = ctx
        .output_of(cmd(
            "gsettings",
            &["get", "org.gnome.shell", "disable-user-extensions"],
        ))
        .is_some_and(|o| o.trim() == "true");
    ctx.run(cmd(
        "gsettings",
        &["set", "org.gnome.shell", "disable-user-extensions", "false"],
    ));
    if were_off {
        ctx.did("extensions allowed again (they start after you log out and back in)");
    }
    if failed.is_empty() {
        Outcome::Done
    } else {
        missing(ctx, &failed)
    }
}

fn allow_extensions(ctx: &Ctx) -> Outcome {
    if have("gsettings") {
        ctx.run(cmd(
            "gsettings",
            &["set", "org.gnome.shell", "disable-user-extensions", "false"],
        ));
    }
    Outcome::Done
}

// --- 6. GNOME settings ---------------------------------------------------------------------

/// The desktop settings in setup/ and where in dconf each goes (scripts/test-desktop.sh has
/// its own copy, to test against).
pub const DCONF_FILES: &[(&str, &str)] = &[
    ("gnome-desktop.dconf", "/org/gnome/"),
    (
        "gnome-shortcuts.dconf",
        "/org/gnome/settings-daemon/plugins/media-keys/",
    ),
    (
        "gnome-extension-settings.dconf",
        "/org/gnome/shell/extensions/",
    ),
    ("desktop-settings.dconf", "/"),
];

/// dot fresh sets DEFER_DESKTOP, so the desktop doesn't change look halfway
/// through. It runs dot install --desktop-only right before restarting instead.
fn held_back(ctx: &Ctx) -> Outcome {
    ctx.note("held back: applied at the end, just before the restart");
    Outcome::Done
}

fn gnome_settings(ctx: &Ctx) -> Outcome {
    if !ctx.choices.chosen("desktop") {
        return not_chosen();
    }
    if !have("dconf") || !have("gsettings") {
        return Outcome::Skipped("not a GNOME desktop".into());
    }
    if set(&DEFER_DESKTOP, "DEFER_DESKTOP") {
        return held_back(ctx);
    }
    let setup = ctx.paths.setup();
    let dump = || ctx.output_of(cmd("dconf", &["dump", "/"]));
    let before = dump();
    for (file, path) in DCONF_FILES {
        let f = setup.join(file);
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        if ctx.dry_run {
            ctx.line(format!("would load setup/{file} into dconf {path}"));
            continue;
        }
        let mut text = step::fill_home(&text, &ctx.paths.home);
        if *file == "gnome-desktop.dconf" {
            let list =
                std::fs::read_to_string(setup.join("gnome-extensions.txt")).unwrap_or_default();
            text = with_extensions_as_listed(&text, &list);
        }
        if !dconf_load(path, &text) {
            ctx.warn(format!("couldn't load setup/{file} into dconf"));
            return Outcome::Failed(format!("dconf load {path} failed"));
        }
    }
    // (No saved dock: the one here stays.)
    if let Some(dock) = saved_dock(std::fs::read_to_string(setup.join("dock-favorites.txt")).ok()) {
        ctx.run(cmd(
            "gsettings",
            &["set", "org.gnome.shell", "favorite-apps", &dock],
        ));
    }
    // Ptyxis keeps its colours in a profile with a different ID on each computer, made the
    // first time it opens. On a new computer there's none yet: make one here (32 hex digits,
    // as Ptyxis does), and Ptyxis uses it from its first start.
    let palette = std::fs::read_to_string(setup.join("desktop-settings.dconf"))
        .unwrap_or_default()
        .lines()
        .find_map(|l| l.strip_prefix("# ptyxis-palette=").map(str::to_owned))
        .unwrap_or_default();
    if !palette.is_empty() {
        let read = |key: &str| {
            ctx.output_of(cmd("dconf", &["read", key]))
                .unwrap_or_default()
        };
        let mut uuid = read("/org/gnome/Ptyxis/default-profile-uuid")
            .trim()
            .trim_matches('\'')
            .to_owned();
        if uuid.is_empty() {
            // Profiles but none marked default: Ptyxis uses the first.
            uuid = gvariant_strings(&read("/org/gnome/Ptyxis/profile-uuids"))
                .into_iter()
                .next()
                .filter(|u| u.len() == 32 && u.chars().all(|c| c.is_ascii_hexdigit()))
                .unwrap_or_default();
        }
        if uuid.is_empty() {
            uuid = std::fs::read_to_string("/proc/sys/kernel/random/uuid")
                .unwrap_or_default()
                .trim()
                .replace('-', "");
            ctx.run(cmd(
                "dconf",
                &[
                    "write",
                    "/org/gnome/Ptyxis/profile-uuids",
                    &format!("['{uuid}']"),
                ],
            ));
            ctx.run(cmd(
                "dconf",
                &[
                    "write",
                    "/org/gnome/Ptyxis/default-profile-uuid",
                    &format!("'{uuid}'"),
                ],
            ));
        }
        ctx.run(cmd(
            "dconf",
            &[
                "write",
                &format!("/org/gnome/Ptyxis/Profiles/{uuid}/palette"),
                &palette,
            ],
        ));
    }
    if !ctx.dry_run {
        applied::record(ctx.paths, &applied::DESKTOP);
    }
    if ctx.dry_run || before.is_some() && dump() == before {
        ctx.line("already as saved");
    } else {
        ctx.did("desktop settings put back as saved");
    }
    Outcome::Done
}

fn dconf_load(path: &str, text: &str) -> bool {
    use std::io::Write;
    let Ok(mut child) = Command::new("dconf")
        .args(["load", path])
        .stdin(std::process::Stdio::piped())
        .spawn()
    else {
        return false;
    };
    let wrote = child
        .stdin
        .take()
        .is_some_and(|mut i| i.write_all(text.as_bytes()).is_ok());
    child.wait().is_ok_and(|s| s.success()) && wrote
}

// --- 7. Wallpaper -------------------------------------------------------------------------

/// Where the wallpaper is copied to, so the desktop keeps it even if the dotfiles move.
pub fn wallpaper(ctx: &Ctx) -> PathBuf {
    ctx.paths
        .home
        .join("Pictures/Wallpapers/current/catppuccin-tropic-island-night-16x9.jpg")
}

/// The wallpaper step's plan, from the saved wallpaper's bytes and those of the one in place:
/// None, to skip (neither is there: the desktop's background is never set to a file that
/// isn't there), else whether to copy the saved one in first (only when there is one, and
/// it differs). Without a saved one, the one in place stays and is set.
fn wallpaper_copy(saved: Option<&[u8]>, there: Option<&[u8]>) -> Option<bool> {
    match (saved, there) {
        (None, None) => None,
        (Some(s), t) => Some(t != Some(s)),
        (None, Some(_)) => Some(false),
    }
}

/// The saved dock (setup/dock-favorites.txt, as gsettings printed it), if there's one to set:
/// not when there's no file, or nothing in it.
fn saved_dock(text: Option<String>) -> Option<String> {
    text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
}

fn wallpaper_step(ctx: &Ctx) -> Outcome {
    if !ctx.choices.chosen("desktop") {
        return not_chosen();
    }
    if !have("gsettings") {
        return Outcome::Skipped("not a GNOME desktop".into());
    }
    if set(&DEFER_DESKTOP, "DEFER_DESKTOP") {
        return held_back(ctx);
    }
    let wall = wallpaper(ctx);
    let saved = ctx
        .paths
        .setup()
        .join("wallpaper")
        .join(wall.file_name().expect("a file"));
    let Some(copy) = wallpaper_copy(
        std::fs::read(&saved).ok().as_deref(),
        std::fs::read(&wall).ok().as_deref(),
    ) else {
        return Outcome::Skipped(format!(
            "no saved wallpaper (setup/wallpaper/{})",
            wall.file_name().expect("a file").to_string_lossy()
        ));
    };
    if copy && let Err(e) = ctx.copy_into(wall.parent().expect("a folder"), &[saved]) {
        ctx.warn(e);
        return Outcome::Failed("couldn't copy the wallpaper".into());
    }
    let uri = format!("file://{}", wall.display());
    let mut changed = copy;
    for (schema, key) in [
        ("org.gnome.desktop.background", "picture-uri"),
        ("org.gnome.desktop.background", "picture-uri-dark"),
        ("org.gnome.desktop.screensaver", "picture-uri"), // the lock screen
    ] {
        let now = ctx.output_of(cmd("gsettings", &["get", schema, key]));
        if now.as_deref().map(str::trim) == Some(format!("'{uri}'").as_str()) {
            continue;
        }
        changed = true;
        ctx.run(cmd("gsettings", &["set", schema, key, &uri]));
    }
    if changed {
        ctx.did("wallpaper and lock screen set");
    } else {
        ctx.line("already set");
    }
    Outcome::Done
}

// --- 8. App settings ----------------------------------------------------------------------

/// Is a program running? As `pgrep -x <name>` (`["-x", name]`: the process's name) or
/// `pgrep -f <regex>` (`["-f", regex]`: its whole command line), read from /proc here: pgrep
/// took a tenth of a second each time.
fn running(pattern: &[&str]) -> bool {
    let (whole, pattern) = match pattern {
        ["-x", name] => (false, format!("^{}$", regex::escape(name))),
        ["-f", re] => (true, (*re).to_owned()),
        _ => return false,
    };
    let Ok(re) = regex::Regex::new(&pattern) else {
        return false;
    };
    let me = std::process::id().to_string();
    std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let n = e.file_name();
            let n = n.to_string_lossy();
            n.bytes().all(|b| b.is_ascii_digit()) && n != me
        })
        .any(|e| {
            if whole {
                std::fs::read(e.path().join("cmdline")).is_ok_and(|c| {
                    let c: Vec<u8> = c.strip_suffix(b"\0").unwrap_or(&c).to_vec();
                    !c.is_empty() && re.is_match(&String::from_utf8_lossy(&c).replace('\0', " "))
                })
            } else {
                std::fs::read_to_string(e.path().join("comm"))
                    .is_ok_and(|c| re.is_match(c.trim_end_matches('\n')))
            }
        })
}

fn app_settings(ctx: &Ctx) -> Outcome {
    let saved = ctx.paths.setup().join("apps");
    if !saved.is_dir() {
        return Outcome::Skipped("no saved app settings".into());
    }
    let home = &ctx.paths.home;
    let problems = std::cell::RefCell::new(Vec::new());
    // An app that's open is left for the next run: the step then counts as skipped.
    let mut skipped = None;
    let put = |src: &Path, dst: PathBuf| {
        if let Err(e) = ctx.put_file(src, &dst, true) {
            problems.borrow_mut().push(e);
        }
    };
    // Each kind of setting put back without a problem, since the count of them before it: this
    // computer has the saved ones now. (Also when there was nothing to put back, or not on this
    // computer, like another screen's display settings: nothing's left to apply.)
    let applied = |units: &[&str], before: usize| {
        if !ctx.dry_run && problems.borrow().len() == before {
            applied::record(ctx.paths, units);
        }
    };
    // Apps that start at login, named after the app's Flatpak ID
    let mut autostart: Vec<PathBuf> = std::fs::read_dir(saved.join("autostart"))
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    autostart.sort();
    for f in autostart
        .iter()
        .filter(|f| f.extension().is_some_and(|e| e == "desktop"))
    {
        let stem = f.file_stem().unwrap_or_default().to_string_lossy();
        if ctx.choices.chosen(&format!("flatpak:{stem}")) {
            put(
                f,
                home.join(".config/autostart")
                    .join(f.file_name().expect("a file")),
            );
        }
    }
    applied(&["apps/autostart"], 0);
    let desktop = ctx.choices.chosen("desktop");
    let before = problems.borrow().len();
    if desktop && saved.join("mimeapps.list").is_file() {
        put(
            &saved.join("mimeapps.list"),
            home.join(".config/mimeapps.list"),
        );
    }
    // Display settings (scale, resolution): only when the same screen is connected
    if desktop && saved.join("monitors.xml").is_file() {
        match std::fs::read_to_string(saved.join("monitors.xml"))
            .ok()
            .and_then(|xml| monitors_for_here(&xml))
        {
            Some(xml) => match tempfile::NamedTempFile::new()
                .and_then(|mut f| std::io::Write::write_all(&mut f, xml.as_bytes()).map(|()| f))
            {
                Ok(f) => put(f.path(), home.join(".config/monitors.xml")),
                Err(e) => problems.borrow_mut().push(e.to_string()),
            },
            None => ctx.note("saved display settings are for another screen (or no desktop is running), so left alone"),
        }
    }
    if desktop {
        applied(&["apps/mimeapps.list", "apps/monitors.xml"], before);
    }
    let qbit = saved.join("qBittorrent");
    let before = problems.borrow().len();
    if qbit.join("qBittorrent.conf").is_file() && ctx.choices.chosen("pkg:qbittorrent") {
        if running(&["-x", "qbittorrent"]) {
            skipped = Some(
                "qBittorrent is open. Close it and run dot install again (it saves its settings on exit)",
            );
        } else {
            put(
                &qbit.join("qBittorrent.conf"),
                home.join(".config/qBittorrent/qBittorrent.conf"),
            );
            let mut themes: Vec<PathBuf> = std::fs::read_dir(qbit.join("themes"))
                .map(|d| {
                    d.flatten()
                        .map(|e| e.path())
                        .filter(|p| p.is_file())
                        .collect()
                })
                .unwrap_or_default();
            themes.sort();
            for t in themes {
                let name = t.file_name().expect("a file").to_owned();
                put(&t, home.join(".config/qBittorrent/themes").join(name));
            }
            applied(&["apps/qBittorrent"], before);
        }
    }
    // Brave Origin's own settings (crate::brave: an allowlist, merged into its profile). Brave rewrites its settings file while open and on closing, so only when closed.
    let prefs = home.join(".config/BraveSoftware/Brave-Origin/Default/Preferences");
    let local_state = home.join(".config/BraveSoftware/Brave-Origin/Local State");
    if saved.join("brave-settings.json").is_file() && ctx.choices.chosen("app:brave-origin") {
        if running(&["-f", "^/opt/brave.com/brave-origin/brave"]) {
            skipped = Some(
                "Brave Origin is open. Close it and run dot install again to put back its settings",
            );
        } else if ctx.dry_run {
            ctx.line(format!(
                "would put back Brave Origin's saved settings in {}",
                ctx.tilde(&prefs)
            ));
        } else {
            for f in [&prefs, &local_state] {
                let orig = PathBuf::from(format!("{}.orig", f.display()));
                if f.is_file() && !orig.exists() {
                    let _ = std::fs::copy(f, &orig);
                }
            }
            let wallpapers = ctx.paths.setup().join("wallpaper");
            let was = (std::fs::read(&prefs).ok(), std::fs::read(&local_state).ok());
            match crate::brave::restore(
                &saved.join("brave-settings.json"),
                &prefs,
                Some(&wallpapers),
                home,
            ) {
                Ok(said) => {
                    applied(&["apps/brave-settings.json"], problems.borrow().len());
                    if let Some(said) = said {
                        ctx.line(said);
                    }
                    if (std::fs::read(&prefs).ok(), std::fs::read(&local_state).ok()) != was {
                        ctx.did("Brave Origin's settings put back (from its next start)");
                    } else {
                        ctx.line("Brave Origin's settings already as saved");
                    }
                }
                Err(e) => problems
                    .borrow_mut()
                    .push(format!("Brave Origin's settings couldn't be put back: {e}")),
            }
        }
    }
    ctx.note("apps that start at login, and display settings, apply from your next login");
    let problems = problems.into_inner();
    if problems.is_empty() {
        skipped.map_or(Outcome::Done, |why| Outcome::Skipped(why.into()))
    } else {
        for p in &problems {
            ctx.warn(p);
        }
        Outcome::Failed("some settings weren't put back".into())
    }
}

/// The saved monitors.xml with each screen's serial number filled in from the screens
/// connected now (dot push leaves the serials out): the screen on the same connector with
/// the same maker and model, or else the only connected screen of that maker and model.
/// None if a screen it names isn't connected (or two identical screens can't be told
/// apart), so display settings saved on one computer are never used with another screen.
fn monitors_for_here(saved: &str) -> Option<String> {
    let live = Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            "org.gnome.Mutter.DisplayConfig",
            "--object-path",
            "/org/gnome/Mutter/DisplayConfig",
            "--method",
            "org.gnome.Mutter.DisplayConfig.GetCurrentState",
        ])
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    fill_serials(saved, &String::from_utf8_lossy(&live.stdout))
}

/// [`monitors_for_here`]'s work, given GNOME's answer (for tests).
pub fn fill_serials(saved: &str, live: &str) -> Option<String> {
    // Connected screens, from GNOME: (('eDP-1', 'maker', 'model', 'serial'), [modes…
    let screens_re =
        regex::Regex::new(r"\(\('([^']*)', '([^']*)', '([^']*)', '([^']*)'\), \[").ok()?;
    let screens: Vec<[String; 4]> = screens_re
        .captures_iter(live)
        .map(|c| [1, 2, 3, 4].map(|i| c[i].to_owned()))
        .collect();
    let spec_re = regex::Regex::new(r"(?s)<monitorspec>.*?</monitorspec>").ok()?;
    let tag = |spec: &str, name: &str| {
        regex::Regex::new(&format!("<{name}>([^<]*)</{name}>"))
            .ok()?
            .captures(spec)
            .map(|c| c[1].to_owned())
    };
    let mut missing = false;
    let filled = spec_re.replace_all(saved, |m: &regex::Captures| {
        let spec = &m[0];
        let (conn, vendor, product) = (
            tag(spec, "connector"),
            tag(spec, "vendor"),
            tag(spec, "product"),
        );
        let same_model: Vec<&String> = screens
            .iter()
            .filter(|s| Some(&s[1]) == vendor.as_ref() && Some(&s[2]) == product.as_ref())
            .map(|s| &s[3])
            .collect();
        let on_connector: Vec<&String> = screens
            .iter()
            .filter(|s| {
                Some(&s[0]) == conn.as_ref()
                    && Some(&s[1]) == vendor.as_ref()
                    && Some(&s[2]) == product.as_ref()
            })
            .map(|s| &s[3])
            .collect();
        // Two identical screens: only the connector tells them apart.
        let serial = on_connector
            .first()
            .copied()
            .or_else(|| (same_model.len() == 1).then(|| same_model[0]));
        match serial {
            Some(s) => spec.replace(
                "<serial>@SERIAL@</serial>",
                &format!("<serial>{s}</serial>"),
            ),
            None => {
                missing = true;
                spec.to_owned()
            }
        }
    });
    (!missing).then(|| filled.into_owned())
}

// --- 9. Obsidian --------------------------------------------------------------------------

/// Notes come from your private GitHub repo "obsidian-vault" (not this repo). The vault's
/// settings (theme, which plugins are on) from setup/apps/obsidian/ if the vault has none.
fn obsidian(ctx: &Ctx) -> Outcome {
    if !ctx.choices.chosen("notes") {
        return not_chosen();
    }
    let vault = &ctx.paths.vault;
    let shown = ctx.tilde(vault);
    let on_github =
        || have("gh") && ctx.run_quiet_ok(cmd("gh", &["repo", "view", "obsidian-vault"]));
    let empty = std::fs::read_dir(vault).is_ok_and(|mut d| d.next().is_none());
    // A vault you made in Obsidian first (its own name for one is this folder's): your notes
    // come into it.
    if vault.is_dir() && !empty && !vault.join(".git").exists() && on_github() {
        if ctx.dry_run {
            ctx.line(format!("would bring your notes from GitHub into {shown}"));
        } else {
            let clone = |to: &Path| {
                let mut c = cmd("gh", &["repo", "clone", "obsidian-vault"]);
                c.arg(to).args(["--", "--quiet", "--no-checkout"]);
                ctx.run(c)
            };
            if let Err(why) = git_into(vault, clone) {
                return Outcome::Failed(why);
            }
        }
    }
    if !vault.exists() || empty {
        if !on_github() {
            return Outcome::Skipped(
                "no obsidian-vault repo found on GitHub (or gh isn't signed in), so no notes cloned".into(),
            );
        }
        let mut c = cmd("gh", &["repo", "clone", "obsidian-vault"]);
        c.arg(vault).args(["--", "--quiet"]);
        if !ctx.run(c) {
            return Outcome::Failed("couldn't clone the notes".into());
        }
        ctx.did(format!("notes cloned to {shown}"));
    } else if vault.join(".git").is_dir()
        && !ctx.run_quiet_ok(cmd_in(vault, &["rev-parse", "-q", "--verify", "HEAD"]))
    {
        // The vault was cloned while the notes repo was still empty: fetch the notes now.
        if ctx.dry_run {
            ctx.line(format!(
                "would fetch the notes into {shown}, if the notes repo has any by now"
            ));
        } else if ctx.run_quiet_ok(cmd_in(vault, &["fetch", "-q", "origin"]))
            && ctx.run_quiet_ok(cmd_in(
                vault,
                &["rev-parse", "-q", "--verify", "origin/main"],
            ))
        {
            match first_notes(vault) {
                Ok(kept) => {
                    ctx.did(format!("notes fetched into {shown}"));
                    if !kept.is_empty() {
                        ctx.warn(format!(
                            "these notes were on GitHub too, and different. Yours are kept as: {}",
                            kept.join(", ")
                        ));
                    }
                }
                Err(why) => return Outcome::Failed(why),
            }
        } else {
            ctx.line("vault already there, but the notes repo is still empty");
        }
    } else {
        ctx.line(format!("vault already there: {shown}"));
    }
    // Only into a vault that's there: making the folder here would stop the notes from
    // being cloned on a later run.
    let saved = ctx.paths.setup().join("apps/obsidian");
    if saved.is_dir() && vault.is_dir() && !vault.join(".obsidian/appearance.json").exists() {
        let mut mk = Command::new("mkdir");
        mk.arg("-p").arg(vault.join(".obsidian"));
        let mut cp = Command::new("cp");
        cp.args(["-r", "--update=none"])
            .arg(format!("{}/.", saved.display()))
            .arg(format!("{}/", vault.join(".obsidian").display()));
        if ctx.run(mk) && ctx.run(cp) {
            ctx.did("Obsidian settings and Catppuccin theme added to the vault");
        }
    }
    register_obsidian_vault(ctx);
    Outcome::Done
}

/// Makes a folder of notes a clone of the notes repo, with nothing checked out yet
/// ([`first_notes`] does that): `clone` clones it, without a checkout, to the path it's given.
fn git_into(vault: &Path, clone: impl FnOnce(&Path) -> bool) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("couldn't bring in the notes: {e}");
    let near = vault.parent().expect("in the home folder");
    let tmp = tempfile::Builder::new()
        .prefix(".dotfiles-notes")
        .tempdir_in(near)
        .map_err(fail)?;
    let new = tmp.path().join("notes");
    if !clone(&new) {
        return Err("couldn't clone the notes".into());
    }
    if crate::git::ok(&new, &["rev-parse", "-q", "--verify", "HEAD"]) {
        // Not on any commit yet: git would take every note not in the folder for deleted.
        if !crate::git::ok(&new, &["rev-parse", "-q", "--verify", "origin/main"]) {
            return Err("the notes repo has no main branch".into());
        }
        if !crate::git::ok(&new, &["symbolic-ref", "HEAD", "refs/heads/main"])
            || !crate::git::ok(&new, &["update-ref", "-d", "refs/heads/main"])
        {
            return Err("couldn't bring in the notes".into());
        }
    }
    std::fs::rename(new.join(".git"), vault.join(".git")).map_err(fail)
}

/// The notes repo's first notes, into a vault that has none of its commits: a note of yours
/// with the same name as one of them, but other text, is kept beside it as "Ideas (this
/// computer).md" (their names, returned). If git can't, everything's left as it was.
fn first_notes(vault: &Path) -> Result<Vec<String>, String> {
    let fail = |e: std::io::Error| format!("couldn't bring in the notes: {e}");
    let list = crate::git::output(vault, &["ls-tree", "-r", "-z", "origin/main"])
        .ok_or("couldn't read the notes repo")?;
    // The files in the way, out of it (git refuses even the same ones): inside .git, so
    // they're on the same disk.
    let aside = tempfile::tempdir_in(vault.join(".git")).map_err(fail)?;
    let mut moved: Vec<(PathBuf, PathBuf, bool)> = Vec::new();
    let back = |moved: &[(PathBuf, PathBuf, bool)]| {
        for (at, to, _) in moved {
            let _ = std::fs::rename(to, at);
        }
    };
    for (n, line) in list.split('\0').enumerate() {
        // "100644 blob <ID>\tFolder/Ideas.md"
        let Some((what, path)) = line.split_once('\t') else {
            continue;
        };
        let at = vault.join(path);
        if !std::fs::symlink_metadata(&at).is_ok_and(|m| !m.is_dir()) {
            continue;
        }
        let same = crate::git::output(vault, &["hash-object", "--", path])
            .is_some_and(|id| what.ends_with(id.trim()));
        // (Obsidian's settings: the ones that come with your notes.)
        let keep = !same && !path.starts_with(".obsidian/");
        let to = aside.path().join(n.to_string());
        if let Err(e) = std::fs::rename(&at, &to) {
            back(&moved);
            return Err(fail(e));
        }
        moved.push((at, to, keep));
    }
    let checkout = ["checkout", "-q", "-B", "main", "--track", "origin/main"];
    if !crate::git::ok(vault, &checkout) {
        back(&moved);
        return Err("git couldn't bring in the notes. Yours are as they were".into());
    }
    let mut kept = Vec::new();
    for (at, to, _) in moved.iter().filter(|(.., keep)| *keep) {
        let part =
            |p: Option<&std::ffi::OsStr>| p.unwrap_or_default().to_string_lossy().into_owned();
        let (stem, ext) = (part(at.file_stem()), part(at.extension()));
        let dot = if ext.is_empty() { "" } else { "." };
        let name = (1..)
            .map(|n| match n {
                1 => format!("{stem} (this computer){dot}{ext}"),
                n => format!("{stem} (this computer {n}){dot}{ext}"),
            })
            .find(|name| !at.with_file_name(name).exists())
            .expect("a free name");
        if let Err(e) = std::fs::rename(to, at.with_file_name(&name)) {
            // Don't let the folder they're in be deleted.
            let left = aside.keep();
            return Err(format!("{}. Your notes are in {}", fail(e), left.display()));
        }
        kept.push(name);
    }
    Ok(kept)
}

fn cmd_in(dir: &Path, args: &[&str]) -> Command {
    let mut c = Command::new("git");
    c.arg("-C").arg(dir).args(args);
    c
}

/// Adds the vault to Obsidian's list and makes it the one that opens, so Obsidian opens
/// straight into it. Only while Obsidian is closed: it rewrites this list when it quits.
fn register_obsidian_vault(ctx: &Ctx) {
    let vault = &ctx.paths.vault;
    if !vault.is_dir() {
        return;
    }
    let home = &ctx.paths.home;
    let list =
        if have("flatpak") && ctx.run_quiet_ok(cmd("flatpak", &["info", "md.obsidian.Obsidian"])) {
            home.join(".var/app/md.obsidian.Obsidian/config/obsidian/obsidian.json")
        } else if have("obsidian") {
            home.join(".config/obsidian/obsidian.json")
        } else {
            ctx.line("Obsidian isn't installed yet. Run dot install again after installing it");
            return;
        };
    if running(&["-x", "obsidian"]) {
        ctx.line("Obsidian is open: close it and run dot install again, or choose \"Open folder as vault\"");
        return;
    }
    if ctx.dry_run {
        ctx.line(format!(
            "would make Obsidian open your vault ({})",
            ctx.tilde(&list)
        ));
        return;
    }
    match add_vault(&list, &vault.to_string_lossy()) {
        Ok(true) => ctx.line("Obsidian will open your vault (already in its list)"),
        Ok(false) => ctx.line("vault added to Obsidian. It opens straight into it"),
        Err(e) => ctx.warn(format!("couldn't update Obsidian's list of vaults: {e}")),
    }
}

/// Makes `vault` the one Obsidian opens in its list (obsidian.json), adding it if it isn't
/// there. Ok(true) if it was there already.
pub fn add_vault(list: &Path, vault: &str) -> Result<bool, String> {
    use serde_json::{Value, json};
    let mut data: Value = std::fs::read_to_string(list)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    let vaults = data
        .as_object_mut()
        .expect("an object")
        .entry("vaults")
        .or_insert_with(|| json!({}));
    if !vaults.is_object() {
        *vaults = json!({});
    }
    let vaults = vaults.as_object_mut().expect("an object");
    let mut known = false;
    for v in vaults.values_mut() {
        if let Some(o) = v.as_object_mut() {
            o.remove("open"); // only this vault opens
            if !known && o.get("path").and_then(Value::as_str) == Some(vault) {
                o.insert("open".into(), json!(true));
                known = true;
            }
        }
    }
    if !known {
        let id: String = {
            use std::io::Read;
            let mut b = [0u8; 8];
            std::fs::File::open("/dev/urandom")
                .and_then(|mut f| f.read_exact(&mut b))
                .map(|()| b.iter().map(|x| format!("{x:02x}")).collect())
                .unwrap_or_else(|_| "d07f11e5d07f11e5".into())
        };
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        vaults.insert(id, json!({"path": vault, "ts": ts, "open": true}));
    }
    std::fs::create_dir_all(list.parent().expect("a folder")).map_err(|e| e.to_string())?;
    std::fs::write(list, data.to_string()).map_err(|e| e.to_string())?;
    Ok(known)
}

/// Claude Code's settings: the saved ones put back (setup/apps/claude-settings.json, the
/// whole ~/.claude/settings.json that dot push saved), then its credit lines turned off in
/// commits and pull requests, if they aren't already (claude.rs says why it's not linked).
fn claude_settings(ctx: &Ctx) -> Outcome {
    if !ctx.choices.chosen("claude-md") {
        return not_chosen();
    }
    let file = crate::claude::settings_file(&ctx.paths.home);
    let saved = ctx.paths.setup().join(crate::claude::SAVED);
    if saved.is_file() {
        if !crate::claude::readable(&saved) {
            ctx.warn(format!(
                "{} isn't a JSON object, not put back",
                ctx.tilde(&saved)
            ));
        } else if let Err(e) = ctx.put_file(&saved, &file, true) {
            ctx.warn(e);
            return Outcome::Failed("couldn't put back Claude Code's settings".into());
        }
    }
    if !ctx.dry_run {
        applied::record(ctx.paths, &[crate::claude::SAVED]);
    }
    // A dry run wrote nothing: what the file would be is the saved copy, if it went in.
    let now = if ctx.dry_run && crate::claude::readable(&saved) {
        &saved
    } else {
        &file
    };
    if crate::claude::credit_off(now) {
        ctx.line(format!("Claude's credit lines off in {}", ctx.tilde(&file)));
        return Outcome::Done;
    }
    if ctx.dry_run {
        ctx.line(format!(
            "would turn off Claude's credit lines in {}",
            ctx.tilde(&file)
        ));
        return Outcome::Done;
    }
    match crate::claude::turn_credit_off(&file) {
        Ok(_) => {
            ctx.did(format!("Claude's credit lines off in {}", ctx.tilde(&file)));
            Outcome::Done
        }
        Err(e) => {
            ctx.warn(e);
            Outcome::Failed("couldn't change Claude Code's settings".into())
        }
    }
}

// --- 10. Safety checks ----------------------------------------------------------------------

/// The secret check before commits (in the dotfiles and the vault), signed commits if this
/// computer has an SSH key, and the weekly reminder to save settings.
fn safety_checks(ctx: &Ctx) -> Outcome {
    if !ctx.choices.chosen("safety") {
        return not_chosen();
    }
    let hooks = ctx.paths.dotfiles.join(".githooks");
    for d in [&ctx.paths.dotfiles, &ctx.paths.vault] {
        if !d.join(".git").is_dir() {
            continue;
        }
        let now = ctx.output_of(cmd_in(d, &["config", "core.hooksPath"]));
        if now.as_deref().map(str::trim) == Some(hooks.to_string_lossy().as_ref()) {
            ctx.line(format!("secret check before commits: {}", ctx.tilde(d)));
            continue;
        }
        let mut c = cmd_in(d, &["config", "core.hooksPath"]);
        c.arg(&hooks);
        ctx.run(c);
        ctx.did(format!("secret check before commits: {}", ctx.tilde(d)));
    }
    // Signed commits, if this computer has an SSH key (dot ssh makes one, but this never does).
    if let Outcome::Skipped(why) = crate::ssh::signing_config(ctx) {
        ctx.line(format!("signed commits: {why}"));
    }
    let has_systemd =
        have("systemctl") && ctx.run_quiet_ok(cmd("systemctl", &["--user", "show-environment"]));
    if !has_systemd {
        return Outcome::Skipped(
            "no systemd user session, so the weekly reminder isn't switched on".into(),
        );
    }
    reminder_folder(ctx);
    // A link to the timer from before the repo's folders moved: enable makes a new one.
    let wants = ctx
        .paths
        .home
        .join(".config/systemd/user/timers.target.wants/dotfiles-reminder.timer");
    if wants.is_symlink() && !wants.exists() {
        let mut c = Command::new("rm");
        c.arg(&wants);
        ctx.run(c);
    }
    let on = |what: &str| {
        ctx.run_quiet_ok(cmd(
            "systemctl",
            &["--user", what, "--quiet", "dotfiles-reminder.timer"],
        ))
    };
    let was_on = on("is-enabled") && on("is-active");
    ctx.run(cmd("systemctl", &["--user", "daemon-reload"]));
    let mut enable = cmd(
        "systemctl",
        &["--user", "enable", "--now", "dotfiles-reminder.timer"],
    );
    enable.stderr(std::process::Stdio::null());
    ctx.run(enable);
    if was_on {
        ctx.line("weekly reminder on (see: systemctl --user list-timers dotfiles-reminder.timer)");
    } else {
        ctx.did("weekly reminder on (see: systemctl --user list-timers dotfiles-reminder.timer)");
    }
    Outcome::Done
}

/// The reminder's unit runs dot check --notify on ~/code/github/dotfiles. Dotfiles kept
/// somewhere else get a drop-in next to it that points it at the real folder (DOTFILES).
fn reminder_folder(ctx: &Ctx) {
    let dropin = ctx
        .paths
        .home
        .join(".config/systemd/user/dotfiles-reminder.service.d/dotfiles-folder.conf");
    let dotfiles = &ctx.paths.dotfiles;
    if *dotfiles == ctx.paths.home.join("code/github/dotfiles") {
        if dropin.exists() {
            let mut c = cmd("rm", &["-f"]);
            c.arg(&dropin);
            ctx.run(c);
        }
        return;
    }
    if ctx.dry_run {
        ctx.line(format!(
            "would point the weekly reminder at {}",
            ctx.tilde(dotfiles)
        ));
        return;
    }
    let shown = dotfiles.to_string_lossy();
    // (In unit files % starts a specifier, so a literal one is written %%.)
    let text = format!(
        "# Written by dot install: the dotfiles are in {shown}, not ~/code/github/dotfiles.\n[Service]\nEnvironment=\"DOTFILES={}\"\n",
        shown.replace('%', "%%")
    );
    if std::fs::read_to_string(&dropin).is_ok_and(|now| now == text) {
        return;
    }
    if std::fs::create_dir_all(dropin.parent().expect("a folder")).is_ok()
        && std::fs::write(&dropin, text).is_ok()
    {
        ctx.did(format!("weekly reminder looks in {}", ctx.tilde(dotfiles)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_flatpaks_are_named_by_what_came_in() {
        let before = "com.valvesoftware.Steam\tSteam\n";
        let after =
            "com.valvesoftware.Steam\tSteam\ncom.readest.Readest\tReadest\norg.other.App\tOther\n";
        let wanted = [
            "com.valvesoftware.Steam".to_owned(),
            "com.readest.Readest".to_owned(),
        ];
        // Not one already there, nor one that isn't in the saved list.
        assert_eq!(new_flatpaks(before, after, &wanted), ["Readest"]);
        assert!(new_flatpaks(after, after, &wanted).is_empty());
        // No name column: the ID.
        assert_eq!(
            new_flatpaks("", "com.readest.Readest\n", &wanted),
            ["com.readest.Readest"]
        );
    }

    /// Your notes from GitHub into a vault with notes of its own: every one of both is there
    /// after. (Once, a note with the same name was overwritten.)
    #[test]
    fn notes_come_into_a_vault_without_losing_any() {
        let t = tempfile::tempdir().unwrap();
        let run = |dir: &Path, args: &[&str]| {
            let me = ["-c", "user.name=t", "-c", "user.email=t@t"];
            let unsigned = ["-c", "commit.gpgsign=false"];
            let all = [&me[..], &unsigned, args].concat();
            assert!(crate::git::ok(dir, &all), "{args:?}");
        };
        let (repo, other) = (t.path().join("notes.git"), t.path().join("other"));
        let at = |d: &Path, f: &str| std::fs::read_to_string(d.join(f)).unwrap_or_default();
        let put = |d: &Path, files: &[(&str, &str)]| {
            for (f, text) in files {
                std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
                std::fs::write(d.join(f), text).unwrap();
            }
        };
        run(
            t.path(),
            &["init", "-q", "--bare", "-b", "main", "notes.git"],
        );
        let url = repo.to_str().unwrap();
        // Cloned while the repo was still empty, and a folder made before any clone.
        let early = t.path().join("early");
        run(t.path(), &["clone", "-q", url, "early"]);
        let made = t.path().join("made");
        run(t.path(), &["clone", "-q", url, "other"]);
        put(
            &other,
            &[
                ("Ideas.md", "theirs"),
                ("Same.md", "same"),
                ("In/Été.md", "theirs"),
                (".obsidian/app.json", "{}"),
            ],
        );
        run(&other, &["checkout", "-q", "-B", "main"]);
        run(&other, &["add", "-A"]);
        run(&other, &["commit", "-qm", "x"]);
        run(&other, &["push", "-q", "origin", "main"]);
        for vault in [&early, &made] {
            put(
                vault,
                &[
                    ("Ideas.md", "mine"),
                    ("Ideas (this computer).md", "older"),
                    ("Same.md", "same"),
                    ("In/Été.md", "mine"),
                    ("Welcome.md", "hi"),
                    (".obsidian/app.json", "{ }"),
                ],
            );
        }
        run(&early, &["fetch", "-q"]);
        let clone = |to: &Path| {
            let to = to.to_str().unwrap();
            crate::git::ok(t.path(), &["clone", "-q", "--no-checkout", url, to])
        };
        git_into(&made, clone).unwrap();
        for vault in [&early, &made] {
            let mut kept = first_notes(vault).unwrap();
            kept.sort();
            assert_eq!(
                kept,
                ["Ideas (this computer 2).md", "Été (this computer).md"]
            );
            for (f, text) in [
                ("Ideas.md", "theirs"),
                ("Ideas (this computer).md", "older"),
                ("Ideas (this computer 2).md", "mine"),
                ("Same.md", "same"),
                ("In/Été.md", "theirs"),
                ("In/Été (this computer).md", "mine"),
                ("Welcome.md", "hi"),
                (".obsidian/app.json", "{}"),
            ] {
                assert_eq!(at(vault, f), text, "{f}");
            }
            // Up to date with GitHub, with only what's yours to save.
            let status = crate::git::output(vault, &["status", "--porcelain", "-uall"]).unwrap();
            assert_eq!(
                status.lines().filter(|l| l.starts_with("??")).count(),
                4,
                "{status}"
            );
            assert_eq!(status.lines().count(), 4, "{status}");
            assert_eq!(crate::repo::behind(vault) + crate::repo::ahead(vault), 0);
        }
        // Something git can't work around: nothing changes.
        let blocked = t.path().join("blocked");
        put(&blocked, &[("Ideas.md", "mine"), ("In", "a file")]);
        git_into(&blocked, clone).unwrap();
        assert!(first_notes(&blocked).is_err());
        assert_eq!(
            (at(&blocked, "Ideas.md"), at(&blocked, "In")),
            ("mine".into(), "a file".into())
        );
    }

    /// Settings put back count as applied (a save here can then change them), but a dry run's don't.
    #[test]
    fn settings_put_back_count_as_applied() {
        let t = tempfile::tempdir().unwrap();
        let paths = Paths {
            home: t.path().join("home"),
            dotfiles: t.path().join("d"),
            vault: t.path().join("v"),
        };
        let git = |args: &[&str]| {
            let me = ["-c", "user.name=t", "-c", "user.email=t@t"];
            let unsigned = ["-c", "commit.gpgsign=false"];
            let all = [&me[..], &unsigned, args].concat();
            assert!(crate::git::ok(&paths.dotfiles, &all), "{args:?}");
        };
        let saved = paths.setup().join(crate::claude::SAVED);
        std::fs::create_dir_all(saved.parent().unwrap()).unwrap();
        std::fs::create_dir_all(paths.setup().join("apps/qBittorrent")).unwrap();
        let conf = paths.setup().join("apps/qBittorrent/qBittorrent.conf");
        git(&["init", "-q"]);
        for text in ["{}", "{\"a\": 1}"] {
            std::fs::write(&saved, text).unwrap();
            std::fs::write(&conf, text).unwrap();
            git(&["add", "-A"]);
            git(&["commit", "-qm", "x"]);
            // The first time it looks, what's there counts as applied.
            let waiting = applied::waiting(&paths);
            assert_eq!(waiting.is_empty(), text == "{}", "{waiting:?}");
        }
        let ui = crate::ui::Recorder::default();
        let run = |dry_run| {
            let choices = Choices::from("claude-md", "", None);
            let ctx = Ctx {
                paths: &paths,
                choices: &choices,
                ui: &ui,
                dry_run,
            };
            claude_settings(&ctx);
            app_settings(&ctx);
            applied::waiting(&paths)
        };
        assert_eq!(run(true), ["apps/qBittorrent", crate::claude::SAVED]);
        // (qBittorrent isn't chosen here: nothing was put back.)
        assert_eq!(run(false), ["apps/qBittorrent"]);
    }

    /// A user.gitconfig without your name and email (another setting in it): still asked, and
    /// what's in it stays. Before, Health's fix for the missing name did nothing.
    #[test]
    fn git_is_told_who_you_are_when_its_file_doesnt_say() {
        let t = tempfile::tempdir().unwrap();
        let paths = Paths {
            home: t.path().into(),
            dotfiles: t.path().into(),
            vault: t.path().into(),
        };
        let file = t.path().join(".config/git/user.gitconfig");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "[commit]\n\tgpgsign = false\n").unwrap();
        let ui = crate::ui::Recorder::default();
        let me = Answer::Identity("Me".into(), "me@example.org".into());
        ui.answers.lock().unwrap().push(me);
        let ctx = Ctx {
            paths: &paths,
            choices: &Choices::default(),
            ui: &ui,
            dry_run: false,
        };
        git_identity(&ctx);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("email = me@example.org"), "{text}");
        assert!(text.contains("gpgsign = false"), "{text}");
        git_identity(&ctx);
        assert_eq!(ui.asked.lock().unwrap().len(), 1, "asked once");
    }

    /// Flatpak refuses them all when Flathub doesn't have one: the others still install.
    #[test]
    fn one_flatpak_flathub_doesnt_have_doesnt_stop_the_others() {
        use std::cell::RefCell;
        let t = tempfile::tempdir().unwrap();
        let paths = Paths {
            home: t.path().into(),
            dotfiles: t.path().into(),
            vault: t.path().into(),
        };
        let (choices, ui) = (Choices::default(), crate::ui::Recorder::default());
        let ctx = Ctx {
            paths: &paths,
            choices: &choices,
            ui: &ui,
            dry_run: false,
        };
        let run = |gone: &str, apps: &[&str]| {
            let here = RefCell::new(vec!["a.b.Here".to_owned()]);
            let calls = RefCell::new(0);
            let apps: Vec<String> = apps.iter().map(|a| (*a).to_owned()).collect();
            let out = install_flatpaks(
                &ctx,
                &apps,
                &|| {
                    here.borrow()
                        .iter()
                        .map(|i| format!("{i}\t{i}\n"))
                        .collect()
                },
                &|_, ids| {
                    *calls.borrow_mut() += 1;
                    if ids.iter().any(|i| i == gone) {
                        return false;
                    }
                    here.borrow_mut().extend_from_slice(ids);
                    true
                },
            );
            (out, here.into_inner(), calls.into_inner())
        };
        let (out, here, _) = run("a.b.Gone", &["a.b.Here", "a.b.Gone", "a.b.New"]);
        assert_eq!(out, Outcome::Failed("couldn't install: a.b.Gone".into()));
        assert!(here.contains(&"a.b.New".to_owned()), "{here:?}");
        // All fine: one go. The only one is gone: not tried twice.
        let (out, _, calls) = run("", &["a.b.New", "a.b.Newer"]);
        assert_eq!((out, calls), (Outcome::Done, 1));
        assert_eq!(run("a.b.Gone", &["a.b.Gone"]).2, 1);
    }

    #[test]
    fn extensions_are_only_reinstalled_for_the_upgrade() {
        let on = || REINSTALL_EXTENSIONS.load(std::sync::atomic::Ordering::Relaxed);
        assert!(reinstalling_extensions(on));
        assert!(
            !on(),
            "the window's next dot install would download them all again"
        );
    }

    #[test]
    fn an_extension_is_switched_in_both_of_gnomes_lists() {
        let v = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        // Switched off in GNOME's own Extensions app: in its "disabled" list, which wins.
        let (mut on, mut off) = (v(&["a@x"]), v(&["dock@x", "b@x"]));
        assert!(switch_in_lists(&mut on, &mut off, "b@x", true));
        assert_eq!(
            (on.clone(), off.clone()),
            (v(&["a@x", "b@x"]), v(&["dock@x"]))
        );
        assert!(
            !switch_in_lists(&mut on, &mut off, "b@x", true),
            "already on"
        );
        assert!(switch_in_lists(&mut on, &mut off, "a@x", false));
        assert_eq!((on, off), (v(&["b@x"]), v(&["dock@x", "a@x"])));
    }

    #[test]
    fn the_extension_list_decides_over_the_saved_desktop_settings() {
        let dconf = "[mutter]\ndynamic-workspaces=true\n\n[shell]\nenabled-extensions=['caffeine@p', 'ubuntu@u']\ndisabled-extensions=['dock@u', 'blur@a']\n";
        // Caffeine was switched off, and Blur on, since the last Save to GitHub. Ubuntu's own
        // aren't in the list, and stay as they are.
        assert_eq!(
            with_extensions_as_listed(dconf, "-caffeine@p  # off\nblur@a\n# dock@u\n"),
            "[mutter]\ndynamic-workspaces=true\n\n[shell]\nenabled-extensions=['ubuntu@u', 'blur@a']\ndisabled-extensions=['dock@u', 'caffeine@p']\n"
        );
        // They agree, or there are no lists to change: the file as it is.
        assert_eq!(
            with_extensions_as_listed(dconf, "caffeine@p\n-blur@a\n"),
            dconf
        );
        assert_eq!(
            with_extensions_as_listed("[shell]\n", "caffeine@p\n"),
            "[shell]\n"
        );
    }

    /// Every step the window lists reads in plain words when shown in Plain mode.
    #[test]
    fn step_names_are_plain_when_shown() {
        let t = tempfile::tempdir().unwrap();
        let paths = Paths {
            home: t.path().join("home"),
            dotfiles: t.path().join("d"),
            vault: t.path().join("v"),
        };
        let ui = crate::ui::Recorder::default();
        let all = Choices::default();
        let ctx = Ctx {
            paths: &paths,
            choices: &all,
            ui: &ui,
            dry_run: true,
        };
        // The real titles, with steps that do nothing.
        let nothing: Vec<(&str, Step)> = STEPS
            .iter()
            .chain(DESKTOP_ONLY)
            .map(|(t, _)| (*t, (|_: &Ctx| Outcome::Done) as Step))
            .collect();
        run_steps(&ctx, &nothing);
        let names = ui.step_names();
        assert!(names.len() >= STEPS.len() * 2, "{names:?}");
        for n in names {
            assert!(crate::plain::is_plain(n.shown(true)), "{n:?}");
        }
    }

    #[test]
    fn claude_settings_are_put_back_whole_with_the_credit_off() {
        let t = tempfile::tempdir().unwrap();
        let paths = Paths {
            home: t.path().join("home"),
            dotfiles: t.path().join("d"),
            vault: t.path().join("v"),
        };
        let ui = crate::ui::Recorder::default();
        let all = Choices::default();
        let ctx = |dry_run| Ctx {
            paths: &paths,
            choices: &all,
            ui: &ui,
            dry_run,
        };
        let file = crate::claude::settings_file(&paths.home);
        let saved = paths.setup().join(crate::claude::SAVED);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::create_dir_all(saved.parent().unwrap()).unwrap();
        std::fs::write(&file, r#"{"theme": "light"}"#).unwrap();
        std::fs::write(
            &saved,
            r#"{"theme": "dark", "statusLine": {"command": "@HOME@/bin/line"}}"#,
        )
        .unwrap();
        let read = |f: &Path| -> serde_json::Value {
            serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap()
        };

        assert!(matches!(claude_settings(&ctx(true)), Outcome::Done));
        assert_eq!(
            read(&file),
            serde_json::json!({"theme": "light"}),
            "a dry run"
        );

        assert!(matches!(claude_settings(&ctx(false)), Outcome::Done));
        let home = paths.home.display();
        assert_eq!(
            read(&file),
            serde_json::json!({"theme": "dark", "statusLine": {"command": format!("{home}/bin/line")},
                               "attribution": {"commit": "", "pr": "", "sessionUrl": false}})
        );
        assert_eq!(
            read(&PathBuf::from(format!("{}.orig", file.display()))),
            serde_json::json!({"theme": "light"}),
            "yours from before kept"
        );

        // Saved with the credit already off: put back as it is.
        let fresh = Paths {
            home: t.path().join("fresh"),
            ..paths.clone()
        };
        std::fs::write(
            &saved,
            r#"{"attribution": {"commit": "", "pr": "", "sessionUrl": false}}"#,
        )
        .unwrap();
        let ctx = Ctx {
            paths: &fresh,
            choices: &all,
            ui: &ui,
            dry_run: false,
        };
        assert!(matches!(claude_settings(&ctx), Outcome::Done));
        let file = crate::claude::settings_file(&fresh.home);
        assert_eq!(
            std::fs::read(&file).unwrap(),
            std::fs::read(&saved).unwrap()
        );

        // A saved copy that isn't settings isn't put back.
        std::fs::write(&saved, "[1, 2]").unwrap();
        assert!(matches!(claude_settings(&ctx), Outcome::Done));
        assert!(crate::claude::credit_off(&file));
        assert_ne!(std::fs::read_to_string(&file).unwrap(), "[1, 2]");
    }

    mod wallpaper_and_dock {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #![proptest_config(crate::cases(256))]
            /// Bug (80e98cb): dot install set the wallpaper from a file that wasn't saved.
            /// Invariants: with neither a saved wallpaper nor one in place, nothing is set,
            /// only a saved one is ever copied, and only over a different one. With only the
            /// one in place, it stays. Counterexample (before): with a wallpaper in place but
            /// none saved, it tried to copy the missing saved one, and the step failed.
            #[test]
            fn the_wallpaper_is_only_ever_a_real_file(
                saved in proptest::option::of(proptest::collection::vec(any::<u8>(), 0..3)),
                there in proptest::option::of(proptest::collection::vec(any::<u8>(), 0..3)),
            ) {
                match wallpaper_copy(saved.as_deref(), there.as_deref()) {
                    None => prop_assert!(saved.is_none() && there.is_none()),
                    Some(copy) => {
                        prop_assert!(saved.is_some() || there.is_some());
                        prop_assert_eq!(copy, saved.is_some() && saved != there);
                    }
                }
            }

            /// Invariant: the dock is set only from a saved list with something in it, as it
            /// was saved (no empty value, which gsettings refuses).
            #[test]
            fn the_dock_is_only_set_from_a_saved_list(text in proptest::option::of("[ \n]{0,2}(\\['[a-z.]{1,8}'\\])?[ \n]{0,2}")) {
                let dock = saved_dock(text.clone());
                let has = text.as_deref().is_some_and(|t| !t.trim().is_empty());
                prop_assert_eq!(dock.is_some(), has);
                if let Some(d) = dock {
                    prop_assert_eq!(d.as_str(), text.as_deref().unwrap_or_default().trim());
                }
            }
        }
    }

    mod gsettings_lists {
        use super::*;
        use proptest::prelude::*;

        /// Strings with what's hard to quote: both quotes, \, control characters (no NUL,
        /// which GVariant's strings can't hold), and beyond ASCII.
        fn strings() -> impl Strategy<Value = Vec<String>> {
            proptest::collection::vec("[a-z@.'\"\\\\\n\t\u{1}\u{7f}é☃ ]{0,8}", 0..5)
        }

        /// gsettings, with settings in a keyfile of its own (this desktop's are never read or
        /// changed). None without gsettings or GNOME Shell's settings schema.
        fn gsettings(dir: &Path, args: &[&str]) -> Option<String> {
            let out = Command::new("gsettings")
                .args(args)
                .env("GSETTINGS_BACKEND", "keyfile")
                .env("XDG_CONFIG_HOME", dir)
                .stderr(std::process::Stdio::null())
                .output()
                .ok()?;
            out.status
                .success()
                .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
        }

        proptest! {
            #![proptest_config(crate::cases(256))]
            /// Invariant: a list written for gsettings reads back as the same strings.
            /// Counterexample (before): a ' or \ inside a string wasn't escaped, so the list
            /// either didn't parse or read back as other strings.
            #[test]
            fn a_list_reads_back_the_same(items in strings()) {
                prop_assert_eq!(gvariant_strings(&gvariant_list(&items)), items);
            }
        }

        proptest! {
            #![proptest_config(crate::cases(24))]
            /// Invariant, against gsettings itself: what dot install writes, gsettings stores
            /// as those strings, and what gsettings prints, dot install reads as them.
            /// Counterexample (before): gsettings prints a string with a ' in " quotes and
            /// control characters as \uXXXX, which read back as other strings.
            #[test]
            fn gsettings_agrees(items in strings()) {
                let t = tempfile::tempdir().unwrap();
                let key = ["set", "org.gnome.shell", "enabled-extensions"];
                if gsettings(t.path(), &["list-keys", "org.gnome.shell"]).is_none() {
                    return Ok(()); // no gsettings or schema here: GitHub's desktop job has them
                }
                let list = gvariant_list(&items);
                prop_assert!(gsettings(t.path(), &[key[0], key[1], key[2], &list]).is_some(), "{}", list);
                let got = gsettings(t.path(), &["get", key[1], key[2]]).unwrap();
                prop_assert_eq!(gvariant_strings(&got), items, "{}", got);
            }
        }
    }

    #[test]
    fn gsettings_lists() {
        assert!(gvariant_strings("@as []").is_empty());
        assert_eq!(gvariant_strings("['a@b.c', \"d@e\"]\n"), ["a@b.c", "d@e"]);
        assert_eq!(
            gvariant_list(&["a@b".into(), "c@d".into()]),
            "['a@b', 'c@d']"
        );
        assert_eq!(gvariant_list(&[]), "[]");
    }

    const LIVE: &str = "(uint32 1, [(('eDP-1', 'BOE', '0x0bca', '0x00000000'), [('1920x1080@60', 1920, 1080, 60.0, 1.0, [1.0], {})], {}), (('HDMI-1', 'DEL', 'U2720Q', 'ABC123'), [], {})], [], {})";

    fn saved(conn: &str, vendor: &str, product: &str) -> String {
        format!(
            "<monitors><monitorspec><connector>{conn}</connector><vendor>{vendor}</vendor><product>{product}</product><serial>@SERIAL@</serial></monitorspec></monitors>"
        )
    }

    #[test]
    fn why_an_extension_didnt_download() {
        let why = |code| extension_problem(code, "extensions.gnome.org", "49");
        assert_eq!(why(Some("200")), None);
        assert_eq!(
            why(None).unwrap(),
            "couldn't reach extensions.gnome.org (no internet?)"
        );
        assert_eq!(
            why(Some("404")).unwrap(),
            "extensions.gnome.org has no version of it for GNOME 49 (yet)"
        );
        assert_eq!(
            why(Some("503")).unwrap(),
            "extensions.gnome.org answered with an error (HTTP 503), try again later"
        );
    }

    #[test]
    fn reminder_points_at_dotfiles_kept_elsewhere() {
        let t = tempfile::tempdir().unwrap();
        let ui = crate::ui::Recorder::default();
        let choices = Choices::default();
        let dropin = t
            .path()
            .join(".config/systemd/user/dotfiles-reminder.service.d/dotfiles-folder.conf");
        let at = |dotfiles: PathBuf| {
            let paths = Paths {
                home: t.path().into(),
                dotfiles,
                vault: t.path().join("v"),
            };
            let ctx = Ctx {
                paths: &paths,
                choices: &choices,
                ui: &ui,
                dry_run: false,
            };
            reminder_folder(&ctx);
        };
        let elsewhere = t.path().join("my 100% code/dotfiles");
        at(elsewhere.clone());
        let text = std::fs::read_to_string(&dropin).unwrap();
        assert!(
            text.lines().any(|l| l
                == format!(
                    "Environment=\"DOTFILES={}\"",
                    elsewhere.display().to_string().replace('%', "%%")
                )),
            "{text}"
        );
        at(t.path().join("code/github/dotfiles"));
        assert!(!dropin.exists());
    }

    #[test]
    fn two_screens_of_one_model_each_get_their_own_serial() {
        let live = "(uint32 1, [(('DP-1', 'DEL', 'U2720Q', 'AAA'), [], {}), (('DP-2', 'DEL', 'U2720Q', 'BBB'), [], {})], [], {})";
        let two = format!(
            "{}{}",
            saved("DP-1", "DEL", "U2720Q"),
            saved("DP-2", "DEL", "U2720Q")
        );
        let out = fill_serials(&two, live).unwrap();
        let a = out.find("<serial>AAA</serial>").unwrap();
        let b = out.find("<serial>BBB</serial>").unwrap();
        assert!(a < b, "{out}");
        // On other connectors, they can't be told apart: left alone.
        let moved = live.replace("DP-", "HDMI-");
        assert_eq!(fill_serials(&two, &moved), None);
    }

    mod serials {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #![proptest_config(crate::cases(48))]
            /// Bug (6b2ea3c): screens were matched by maker and model only, so of two identical
            /// screens, both got the first one's serial (and its settings). However many
            /// identical screens are connected, and in whatever order they're saved, each saved
            /// screen gets the serial of the screen on its own connector.
            #[test]
            fn identical_screens_each_get_the_serial_on_their_connector(
                screens in proptest::sample::subsequence(
                    vec!["DP-1", "DP-2", "DP-3", "HDMI-1", "HDMI-2"], 1..=5
                ).prop_shuffle(),
                saved_order in proptest::sample::subsequence(vec![0usize, 1, 2, 3, 4], 1..=5)
                    .prop_shuffle(),
            ) {
                let serial = |c: &str| format!("SN-{c}");
                let live = format!(
                    "(uint32 1, [{}], [], {{}})",
                    screens
                        .iter()
                        .map(|c| format!("(('{c}', 'DEL', 'U2720Q', '{}'), [], {{}})", serial(c)))
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                let conns: Vec<&str> = saved_order
                    .iter()
                    .filter(|i| **i < screens.len())
                    .map(|i| screens[*i])
                    .collect();
                prop_assume!(!conns.is_empty());
                let file: String = conns.iter().map(|c| saved(c, "DEL", "U2720Q")).collect();
                let out = fill_serials(&file, &live).expect("every saved screen is connected");
                let filled: Vec<String> = regex::Regex::new(r"<connector>([^<]*)</connector>.*?<serial>([^<]*)</serial>")
                    .unwrap()
                    .captures_iter(&out)
                    .map(|c| format!("{} {}", &c[1], &c[2]))
                    .collect();
                let expected: Vec<String> = conns.iter().map(|c| format!("{c} {}", serial(c))).collect();
                prop_assert_eq!(filled, expected);
            }
        }
    }

    #[test]
    fn serials_come_from_the_screen_on_the_same_connector() {
        let out = fill_serials(&saved("HDMI-1", "DEL", "U2720Q"), LIVE).unwrap();
        assert!(out.contains("<serial>ABC123</serial>"));
    }

    #[test]
    fn or_the_only_one_of_that_model_on_another_connector() {
        let out = fill_serials(&saved("DP-2", "DEL", "U2720Q"), LIVE).unwrap();
        assert!(out.contains("<serial>ABC123</serial>"));
    }

    #[test]
    fn a_screen_that_isnt_connected_leaves_them_alone() {
        assert_eq!(fill_serials(&saved("HDMI-1", "LG", "27GL"), LIVE), None);
    }

    #[test]
    fn obsidian_opens_the_vault_whether_new_or_known() {
        let t = tempfile::tempdir().unwrap();
        let list = t.path().join("obsidian/obsidian.json");
        assert_eq!(add_vault(&list, "/h/notes"), Ok(false));
        assert_eq!(add_vault(&list, "/h/notes"), Ok(true));
        let other = r#"{"vaults":{"x":{"path":"/other","open":true}},"theme":"dark"}"#;
        std::fs::write(&list, other).unwrap();
        assert_eq!(add_vault(&list, "/h/notes"), Ok(false));
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&list).unwrap()).unwrap();
        assert_eq!(v["theme"], "dark"); // the rest is kept
        assert!(v["vaults"]["x"].get("open").is_none()); // only this vault opens
        let ours: Vec<_> = v["vaults"]
            .as_object()
            .unwrap()
            .values()
            .filter(|v| v["path"] == "/h/notes")
            .collect();
        assert_eq!(ours.len(), 1);
        assert_eq!(ours[0]["open"], true);
    }
}
