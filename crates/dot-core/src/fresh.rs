//! dot fresh: sets up a freshly installed Ubuntu from the dotfiles, in the right order:
//!
//! 1. update the system (apt full-upgrade)
//! 2. firmware (optional, only on charger power)
//! 3. the terminal tools and Flathub, with the Flatpak apps installing in the background
//! 4. dot install (configs, fonts, extensions, settings, with the look held back)
//! 5. dot apps (Chrome, VS Code, Steam, the NVIDIA driver, weekly updates, …)
//! 6. dot install again (VS Code's extensions, the Flatpak apps and Obsidian, now that the
//!    apps are there)
//!
//! then the desktop's look, all at once, and a restart. bootstrap.sh installs the dot app's
//! .deb and starts this on a new computer (bin/fresh-install.sh did it before the app).

use crate::apps;
use crate::choices::{Choices, list_of};
use crate::install;
use crate::paths::Paths;
use crate::root::Root;
use crate::step::{Ctx, cmd, have};
use crate::ui::{Answer, Event, Nested, Outcome, Question, StepName, Ui};
use dot_privileged::{AptAction, Op};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// The terminal tools from apt. (gum and stow were here for the bash scripts' menus and
/// links, before the dot app.) The last four check the dotfiles' own scripts (lint.sh, and
/// so the checks before a push).
pub const TOOLS: &[&str] = &[
    "git",
    "gh",
    "curl",
    "starship",
    "eza",
    "bat",
    "fzf",
    "zoxide",
    "fastfetch",
    "ble.sh",
    "ghostty",
    "btop",
    "lazygit",
    "flatpak",
    "shellcheck",
    "pyflakes3",
    "nodejs",
    "npm",
];

/// Set by Ctrl+C during the restart's countdown: stay, don't restart.
pub static STAY: AtomicBool = AtomicBool::new(false);
/// The restart's countdown is on (so Ctrl+C means "stay", not "stop").
pub static COUNTING_DOWN: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub yes: bool,
    pub dry_run: bool,
}

/// Is this a system the dotfiles are made for? Ubuntu 26.04 with GNOME carries on without a
/// word. Another Ubuntu version, an Ubuntu-based system or another desktop says why and asks
/// first (DOTFILES_ANY_SYSTEM=1 carries on). Anything else stops before changing anything.
/// `yes` (dot fresh --yes) isn't a yes to that: with it, it stops there instead of asking.
/// Err(exit code) to stop. The same as check_system in bootstrap.sh (tests/fresh.rs checks).
pub fn check_system(ui: &dyn Ui, os_release: &Path, yes: bool) -> Result<(), u8> {
    if std::env::var_os("DOTFILES_SYSTEM_CHECKED").is_some_and(|v| !v.is_empty()) {
        return Ok(()); // bootstrap.sh checked already
    }
    let text = std::fs::read_to_string(os_release).unwrap_or_default();
    let field = |k: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(&format!("{k}=")))
            .map(|v| v.trim().trim_matches('"').trim_matches('\'').to_owned())
            .unwrap_or_default()
    };
    let (id, like, ver) = (field("ID"), field("ID_LIKE"), field("VERSION_ID"));
    let name = Some(field("PRETTY_NAME"))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "this system".into());
    let ubuntu_like = format!(" {like} ").contains(" ubuntu ");
    if id != "ubuntu" && !ubuntu_like {
        ui.event(Event::Text(format!(
            "\n✘ These dotfiles are for Ubuntu 26.04 with GNOME. This is {name}.\n  Nothing was changed."
        )));
        return Err(1);
    }
    let mut problems = Vec::new();
    if id != "ubuntu" {
        problems.push(format!(
            "{name} is based on Ubuntu, but these dotfiles are made for Ubuntu 26.04 itself."
        ));
    }
    if id == "ubuntu" && ver != "26.04" {
        problems.push(format!(
            "This is Ubuntu {ver}. These dotfiles are made and tested for 26.04. App sources and GNOME extensions may not work."
        ));
    }
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    if !desktop.is_empty() && !desktop.to_uppercase().contains("GNOME") {
        problems.push(format!(
            "The desktop is {desktop}, not GNOME: the desktop look, extensions and dock won't apply."
        ));
    } else if desktop.is_empty() && !have("gnome-shell") {
        problems.push(
            "GNOME isn't installed: the desktop look, extensions and dock won't apply.".into(),
        );
    }
    if problems.is_empty() {
        return Ok(());
    }
    ui.event(Event::Text(String::new()));
    for p in &problems {
        ui.event(Event::Text(format!("! {p}")));
    }
    if std::env::var_os("DOTFILES_ANY_SYSTEM").is_some_and(|v| !v.is_empty()) {
        ui.event(Event::Text(
            "  Carrying on (DOTFILES_ANY_SYSTEM is set).".into(),
        ));
        return Ok(());
    }
    // --yes answers every question yes, so it can't be asked this one.
    if yes {
        ui.event(Event::Text(
            "--yes doesn't answer this one: run dot fresh without it to be asked, or set DOTFILES_ANY_SYSTEM=1.\nNothing was changed.".into(),
        ));
        return Err(1);
    }
    let go_on = ui.ask(Question::YesNo {
        text: "Carry on anyway?".into(),
        yes: "Carry On",
        no: "Cancel",
        default: false,
    }) == Answer::Yes;
    if go_on {
        Ok(())
    } else {
        ui.event(Event::Text("Nothing was changed.".into()));
        Err(0)
    }
}

/// Plugged in? A computer without a battery (a desktop) always counts as plugged in.
fn on_charger() -> bool {
    on_charger_in(Path::new("/sys/class/power_supply"))
}

/// [`on_charger`], with the power supplies in `dir`: on charger if there's no battery, or
/// any supply says it's online (in any order: once, a laptop whose charger wasn't the last
/// supply listed looked unplugged).
fn on_charger_in(dir: &Path) -> bool {
    let mut supplies: Vec<_> = std::fs::read_dir(dir)
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    supplies.sort();
    let has_battery = supplies.iter().any(|p| {
        p.file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("BAT"))
    });
    !has_battery
        || supplies
            .iter()
            .any(|p| std::fs::read_to_string(p.join("online")).is_ok_and(|o| o.trim() == "1"))
}

struct Fresh<'a> {
    ctx: &'a Ctx<'a>,
    root: &'a Root,
    yes: bool,
}

impl Fresh<'_> {
    fn ask(&self, text: &str, yes: &'static str, no: &'static str) -> bool {
        self.yes
            || self.ctx.ui.ask(Question::YesNo {
                text: text.into(),
                yes,
                no,
                default: true,
            }) == Answer::Yes
    }

    fn update_system(&self) -> Outcome {
        for action in [AptAction::Update, AptAction::FullUpgrade] {
            if !self.root.run(
                self.ctx.ui,
                Op::AptGet {
                    action,
                    packages: vec![],
                },
            ) {
                return Outcome::Failed("apt couldn't update the system".into());
            }
        }
        Outcome::Done
    }

    fn firmware(&self) -> Outcome {
        if !self.ctx.choices.chosen("firmware") {
            return Outcome::Skipped("not chosen".into());
        }
        if !have("fwupdmgr") {
            return Outcome::Skipped("fwupdmgr isn't installed".into());
        }
        if !on_charger() {
            self.ctx
                .note("later: fwupdmgr refresh --force && fwupdmgr update");
            return Outcome::Skipped(
                "plug in the charger first (a firmware update must not lose power)".into(),
            );
        }
        if !self.ask(
            "Check for and install firmware updates (BIOS, SSD, devices)? Keep the charger in.",
            "Update Firmware",
            "Skip",
        ) {
            return Outcome::Skipped("you chose not to".into());
        }
        self.ctx.note("checking for firmware updates (shown in full: don't turn the computer off while it installs)");
        self.root.run(self.ctx.ui, Op::FirmwareRefresh {}); // (a failed refresh: the update says)
        if self.root.run(self.ctx.ui, Op::FirmwareUpdate {}) {
            Outcome::Done
        } else {
            Outcome::Failed("fwupdmgr update failed".into())
        }
    }

    fn tools(&self) -> Outcome {
        self.ctx
            .line(format!("Installing {} terminal tools…", TOOLS.len()));
        let ok = self.root.run(
            self.ctx.ui,
            Op::AptGet {
                action: AptAction::Install,
                packages: TOOLS.iter().map(|t| t.to_string()).collect(),
            },
        );
        if !ok {
            return Outcome::Failed("the terminal tools couldn't be installed".into());
        }
        if !self.root.run(self.ctx.ui, Op::AddFlathub {}) {
            return Outcome::Failed("Flathub couldn't be added".into());
        }
        // The Flatpak apps: now, in the background, while apt does the rest.
        if !have("flatpak") && !self.ctx.dry_run {
            return Outcome::Done;
        }
        let list = list_of(
            &std::fs::read_to_string(self.ctx.paths.setup().join("flatpaks.txt"))
                .unwrap_or_default(),
        );
        let apps = self.ctx.choices.chosen_from(&list, "flatpak:");
        if apps.is_empty() {
            return Outcome::Done;
        }
        self.flatpaks_in_background(&apps)
    }

    /// Starts the Flatpak apps installing in the background, alongside the next steps (apt
    /// and Flatpak don't share a lock). dot install's first run leaves them be, and its second
    /// waits for them, then installs whatever didn't make it, with its errors shown.
    fn flatpaks_in_background(&self, apps: &[String]) -> Outcome {
        if self.ctx.dry_run {
            self.ctx.line(format!(
                "would install in the background: {}",
                apps.join(" ")
            ));
            return Outcome::Done;
        }
        let bg = install::flatpaks_bg();
        let log = std::fs::File::create(format!("{}.log", bg.display()));
        let started = log.and_then(|log| {
            use std::os::unix::process::CommandExt;
            let err = log.try_clone()?;
            cmd("flatpak", &["install", "-y", "--noninteractive", "flathub"])
                .args(apps)
                .stdin(std::process::Stdio::null())
                .stdout(log)
                .stderr(err)
                .process_group(0)
                .spawn()
        });
        match started {
            Ok(child) => {
                let _ =
                    std::fs::write(format!("{}.pid", bg.display()), format!("{}\n", child.id()));
                self.ctx.line(format!(
                    "installing {} Flatpak apps in the background, alongside the next steps",
                    apps.len()
                ));
                Outcome::Done
            }
            Err(e) => Outcome::Failed(format!("couldn't start the Flatpak apps: {e}")),
        }
    }

    /// dot install, with the look held back until the very end.
    fn install(&self, wait_for_flatpaks: bool) -> Outcome {
        install::DEFER_DESKTOP.store(true, Ordering::Relaxed);
        install::FLATPAKS_WAIT.store(wait_for_flatpaks, Ordering::Relaxed);
        let o = install::Options {
            yes: true,
            dry_run: self.ctx.dry_run,
            desktop_only: false,
        };
        match install::run(self.ctx.paths, &Nested::new(self.ctx.ui), &o) {
            0 => Outcome::Done,
            _ => Outcome::Failed("dot install didn't finish".into()),
        }
    }

    fn apps(&self) -> Outcome {
        let o = apps::Options {
            yes: self.yes,
            dry_run: self.ctx.dry_run,
            only: None,
        };
        match apps::run(self.ctx.paths, &Nested::new(self.ctx.ui), self.root, &o) {
            0 => Outcome::Done,
            _ => Outcome::Failed("dot apps didn't finish".into()),
        }
    }

    /// Your desktop look, all at once: right before the restart, so the screen doesn't change
    /// halfway through.
    fn apply_look(&self) {
        self.ctx
            .note("Applying your desktop look (theme, fonts, extensions, wallpaper)");
        install::DEFER_DESKTOP.store(false, Ordering::Relaxed);
        let o = install::Options {
            yes: true,
            dry_run: false,
            desktop_only: true,
        };
        if install::run(self.ctx.paths, &Quiet, &o) != 0 {
            self.ctx.warn("some of it didn't apply: run dot install");
        }
    }

    /// Restarts, once no other software update runs: apt refuses a restart while it installs,
    /// and on a new computer the weekly updates first run about 10 minutes after it started,
    /// often right at the end of this. Up to three tries, each after waiting for apt.
    fn restart_now(&self) -> bool {
        for _ in 0..3 {
            if self.root.run(self.ctx.ui, Op::Reboot {}) {
                return true;
            }
            if !cfg!(test) {
                std::thread::sleep(std::time::Duration::from_secs(5));
            }
        }
        self.ctx.warn(
            "couldn't restart: something is still installing (systemd-inhibit --list shows what)",
        );
        self.ctx
            .note("Restart the computer yourself once it's done.");
        false
    }
}

/// Says nothing, asks nothing (the look applied at the end: one line is enough).
struct Quiet;

impl Ui for Quiet {
    fn event(&self, _: Event) {}
    fn ask(&self, _: Question) -> Answer {
        Answer::Yes
    }
    fn captures_output(&self) -> bool {
        true
    }
}

/// The steps, in order.
const STEP_TITLES: [&str; 6] = [
    "Update the system",
    "Firmware updates",
    "Terminal tools and Flathub",
    "Configs, fonts, Flatpak apps, extensions, settings (dot install)",
    "Apps, NVIDIA driver, weekly updates (dot apps)",
    "VS Code extensions, Flatpak apps and Obsidian (dot install again)",
];

/// A step's name for the window: its plain words when the title has commands in it.
fn step_name(title: &str) -> StepName {
    let plain = [
        (2, "Terminal tools and Flathub apps"),
        (3, "Settings, fonts, apps and extensions"),
        (4, "Apps, NVIDIA driver, weekly updates"),
        (5, "VS Code extensions, Flatpak apps and Obsidian"),
    ]
    .into_iter()
    .find_map(|(i, p)| (STEP_TITLES[i] == title).then_some(p));
    StepName::maybe_plain(title, plain)
}

/// Runs dot fresh. The exit code: 0 worked (or you chose to stop), 1 a step failed.
pub fn run(paths: &Paths, ui: &dyn Ui, root: &Root, o: &Options) -> u8 {
    let choices = Choices::load(&paths.choices_file());
    let ctx = Ctx {
        paths,
        choices: &choices,
        ui,
        dry_run: o.dry_run,
    };
    let mut title = "Fresh install".to_owned();
    if o.dry_run {
        title += " (dry run: changes nothing)";
    }
    ui.event(Event::Header {
        title,
        lines: vec![
            "Sets up this computer from ~/code/github/dotfiles, in six steps:".into(),
            "  1 update the system        2 firmware (on charger only)".into(),
            "  3 terminal tools           4 configs and desktop (dot install)".into(),
            "  5 apps (dot apps)          6 configs again, now the apps exist".into(),
            "Needs your password and takes a while. Yes to everything also accepts".into(),
            "the Microsoft fonts licence (codecs) and restarts at the end.".into(),
        ],
    });
    if o.dry_run {
        ctx.note(
            "Dry run: shows what every step would do. Downloads are checked, nothing changes.",
        );
    }
    let os_release = std::env::var_os("OS_RELEASE_FILE")
        .map(Into::into)
        .unwrap_or_else(|| std::path::PathBuf::from("/etc/os-release"));
    if let Err(code) = check_system(ui, &os_release, o.yes) {
        return code;
    }
    if !o.yes
        && ui.ask(Question::YesNo {
            text: "Start?".into(),
            yes: "Start",
            no: "Cancel",
            default: true,
        }) != Answer::Yes
    {
        ui.event(Event::Text("Nothing changed.".into()));
        return 0;
    }
    // apt rejects updates while the clock is wrong: before the first one.
    if !apps::clock_ok(&ctx, root) {
        return 1;
    }
    let fresh = Fresh {
        ctx: &ctx,
        root,
        yes: o.yes,
    };
    let steps: [(&str, &dyn Fn() -> Outcome); 6] = [
        (STEP_TITLES[0], &|| fresh.update_system()),
        (STEP_TITLES[1], &|| fresh.firmware()),
        (STEP_TITLES[2], &|| fresh.tools()),
        (STEP_TITLES[3], &|| fresh.install(false)),
        (STEP_TITLES[4], &|| fresh.apps()),
        (STEP_TITLES[5], &|| fresh.install(true)),
    ];
    ui.event(Event::Plan(
        steps.iter().map(|(t, _)| step_name(t)).collect(),
    ));
    let mut results = Vec::new();
    for (i, (label, step)) in steps.iter().enumerate() {
        ui.event(Event::Begin {
            id: i.to_string(),
            label: label.to_string(),
            plain: step_name(label).plain,
        });
        let t0 = std::time::Instant::now();
        let outcome = step();
        ui.event(Event::End {
            id: i.to_string(),
            outcome: outcome.clone(),
        });
        results.push((label.to_string(), outcome, t0.elapsed().as_secs()));
    }
    // (If a step was skipped: not restarting halfway through an install.)
    while install::flatpaks_installing() {
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    let failed = results
        .iter()
        .any(|(_, o, _)| matches!(o, Outcome::Failed(_)));
    ui.event(Event::Summary(results));
    if o.dry_run {
        ctx.note("Then it would apply your desktop look (dot install --desktop-only) and offer to restart.");
        return u8::from(failed);
    }
    ui.event(Event::Text("\nAfter the restart".into()));
    for n in [
        "Blue \"MOK management\" screen (NVIDIA with Secure Boot): Enroll MOK, Continue, Yes, your password, Reboot",
        "Check the NVIDIA card works: nvidia-smi",
        "Sign in to your apps (Steam, browsers, Discord)",
        "Open Backups, connect Google Drive, and turn on \"Back Up Automatically\"",
        "Sign in to GitHub (for your notes, pushing and signed commits): gh auth login, then dot install and dot ssh",
        "Then run dot check in a new terminal",
    ] {
        ctx.note(n);
    }
    if fresh.ask("Restart now?", "Restart", "Later") {
        if o.yes {
            // Unattended: a countdown, so whoever is there can still stay (Ctrl+C).
            COUNTING_DOWN.store(true, Ordering::Relaxed);
            for n in (1..=15).rev() {
                if STAY.load(Ordering::Relaxed) {
                    break;
                }
                ui.event(Event::Text(format!(
                    "    Restarting in {n:2}s. Press Ctrl+C to stay."
                )));
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
        }
        COUNTING_DOWN.store(false, Ordering::Relaxed);
        fresh.apply_look();
        if STAY.load(Ordering::Relaxed) {
            ctx.note("Not restarting: log out and back in to see your desktop look.");
        } else {
            fresh.restart_now(); // the setup itself is done either way
        }
    } else {
        fresh.apply_look();
        ctx.note("Log out and back in (or restart) to see it fully, with the extensions running.");
    }
    u8::from(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    mod charger {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #![proptest_config(crate::cases(64))]
            /// Bug (ef74820): `cat */online | grep -qx 1` under pipefail failed when grep
            /// found the 1 before cat had written every line, so a laptop on its charger
            /// looked unplugged and skipped its firmware updates. On charger means: no
            /// battery, or any supply online, wherever it's listed.
            #[test]
            fn any_supply_online_counts(
                supplies in proptest::collection::btree_map(
                    "(BAT[0-2]|AC|ADP[0-2]|ucsi-source-psy-[0-9])",
                    proptest::option::of("(0|1|2)"),
                    0..6,
                ),
            ) {
                let t = tempfile::tempdir().unwrap();
                for (name, online) in &supplies {
                    std::fs::create_dir_all(t.path().join(name)).unwrap();
                    if let Some(o) = online {
                        std::fs::write(t.path().join(name).join("online"), format!("{o}\n")).unwrap();
                    }
                }
                let battery = supplies.keys().any(|n| n.starts_with("BAT"));
                let online = supplies.values().any(|o| o.as_deref() == Some("1"));
                prop_assert_eq!(on_charger_in(t.path()), !battery || online);
            }
        }
    }
    use crate::ui::Recorder;

    /// Every step the window lists reads in plain words when shown in Plain mode. (The
    /// steps themselves need a real system and root, so this checks their names.)
    #[test]
    fn step_names_are_plain_when_shown() {
        for label in STEP_TITLES {
            let n = step_name(label);
            assert!(crate::plain::is_plain(n.shown(true)), "{n:?}");
        }
    }

    /// restart_now with the restart refused this many times: (restarted, tries, what it said).
    fn restarts(refused: usize) -> (bool, usize, Vec<String>) {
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
        let root = Root::scripted(&vec![false; refused]);
        let f = Fresh {
            ctx: &ctx,
            root: &root,
            yes: true,
        };
        let restarted = f.restart_now();
        (restarted, root.ran().len(), ui.messages())
    }

    #[test]
    fn a_restart_refused_while_apt_installs_is_tried_again() {
        let (restarted, tries, _) = restarts(2);
        assert!(restarted);
        assert_eq!(tries, 3);
    }

    #[test]
    fn a_restart_still_refused_says_so() {
        let (restarted, tries, said) = restarts(9);
        assert!(!restarted);
        assert_eq!(tries, 3);
        assert!(
            said.iter()
                .any(|m| m.contains("couldn't restart: something is still installing")),
            "{said:?}"
        );
    }
}
