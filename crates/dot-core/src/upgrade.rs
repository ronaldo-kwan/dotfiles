//! dot upgrade: run once after upgrading Ubuntu to a new release (26.04 → 28.04), then
//! restart. The upgrade switches off every app's own update source (Chrome, Brave Origin,
//! VS Code, Claude, Proton VPN, ONLYOFFICE, OBS), so those apps would quietly stop updating.
//! This switches them back on, updates everything, runs dot apps (anything missing comes
//! back, the Snap Firefox goes again, the NVIDIA driver and Steam's library match, the jobs
//! are put back) and dot install (the GNOME extensions again, for the new GNOME), then
//! checks the NVIDIA driver. The same as bin/post-upgrade.sh, which stays until
//! fresh-install.sh moves here too.

use crate::apps;
use crate::choices::Choices;
use crate::install;
use crate::paths::Paths;
use crate::root::Root;
use crate::step::{Ctx, cmd, have};
use crate::ui::{Answer, Event, Outcome, Question, Ui};
use dot_privileged::{AptAction, Op, ops::to_hex};
use std::path::{Path, PathBuf};

pub const SOURCES_DIR: &str = "/etc/apt/sources.list.d";

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub yes: bool,
    pub dry_run: bool,
    /// Only switch the update sources back on.
    pub sources_only: bool,
    /// Where the update sources are (SOURCES_DIR; the tests use their own). Not the system's:
    /// edited here directly, without root.
    pub sources_dir: Option<PathBuf>,
}

/// A .sources file with "Enabled: no" switched back to yes (the upgrade adds it); None if
/// it isn't switched off.
pub fn enable_sources_file(text: &str) -> Option<String> {
    let off = regex::Regex::new(r"(?mi)^Enabled:[[:space:]]*no").expect("a regex");
    if !off.is_match(text) {
        return None;
    }
    let line = regex::Regex::new(r"(?i)^Enabled:[[:space:]]*no[[:space:]]*$").expect("a regex");
    Some(map_lines(text, |l| {
        if line.is_match(l) {
            "Enabled: yes".into()
        } else {
            l.into()
        }
    }))
}

/// A .list file with its lines commented out by the upgrade ("# deb … # disabled on upgrade
/// to …") back on; None if there are none.
pub fn enable_list_file(text: &str) -> Option<String> {
    let off = regex::Regex::new(
        r"^#[[:space:]]*(deb .*[^[:space:]])[[:space:]]*# disabled on upgrade to.*$",
    )
    .expect("a regex");
    if !text.lines().any(|l| off.is_match(l)) {
        return None;
    }
    Some(map_lines(text, |l| match off.captures(l) {
        Some(c) => c[1].to_owned(),
        None => l.to_owned(),
    }))
}

/// Each line changed by `f`, keeping whether the text ended with a newline.
fn map_lines(text: &str, f: impl Fn(&str) -> String) -> String {
    let mut out: Vec<String> = text.lines().map(f).collect();
    if text.ends_with('\n') {
        out.push(String::new());
    }
    out.join("\n")
}

/// The Ubuntu release's codename (resolute), for OBS's PPA: CODENAME, or /etc/os-release.
fn codename() -> String {
    std::env::var("CODENAME")
        .ok()
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| {
            std::fs::read_to_string("/etc/os-release")
                .unwrap_or_default()
                .lines()
                .find_map(|l| {
                    l.strip_prefix("VERSION_CODENAME=")
                        .map(|v| v.trim_matches('"').to_owned())
                })
                .unwrap_or_default()
        })
}

/// Step 1: the apps' update sources back on (OBS's PPA added again for the new release).
pub fn reenable_sources(ctx: &Ctx, root: &Root, dir: &Path) -> Outcome {
    let direct = dir != Path::new(SOURCES_DIR);
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|d| {
            d.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file())
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    let name = |p: &Path| {
        p.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    };
    let mut changed = false;
    let mut failed = false;
    let write = |path: &Path, text: String| -> bool {
        if direct {
            if ctx.dry_run {
                ctx.line(format!("would write {}", path.display()));
                return true;
            }
            std::fs::write(path, text).is_ok()
        } else {
            root.run(
                ctx.ui,
                Op::InstallFile {
                    path: path.to_string_lossy().into_owned(),
                    mode: 0o644,
                    hex: to_hex(text.as_bytes()),
                },
            )
        }
    };
    for f in &files {
        let n = name(f);
        let edited = if n.ends_with(".sources") {
            // Ubuntu's own and the PPAs (OBS's is added again below) aren't the apps'.
            let skip = n == "ubuntu.sources"
                || n.starts_with("ubuntu-esm-")
                || n.contains("ppa")
                || n.starts_with("obsproject-");
            if skip {
                None
            } else {
                std::fs::read_to_string(f)
                    .ok()
                    .and_then(|t| enable_sources_file(&t))
            }
        } else if n.ends_with(".list") {
            std::fs::read_to_string(f)
                .ok()
                .and_then(|t| enable_list_file(&t))
        } else {
            None
        };
        if let Some(text) = edited {
            if write(f, text) {
                ctx.did(format!("switched back on: {n}"));
            } else {
                failed = true;
            }
            changed = true;
        }
    }
    // OBS comes from a PPA, which is made for each Ubuntu release: add it again for this one.
    let codename = codename();
    let obs: Vec<&PathBuf> = files
        .iter()
        .filter(|f| name(f).starts_with("obsproject-"))
        .collect();
    let current = format!("-{codename}.sources");
    if !obs.is_empty() && !obs.iter().any(|f| name(f).ends_with(&current)) {
        let remove_all = || {
            for f in &obs {
                if direct {
                    if !ctx.dry_run {
                        let _ = std::fs::remove_file(f);
                    }
                } else {
                    root.run(
                        ctx.ui,
                        Op::RemoveFile {
                            path: f.to_string_lossy().into_owned(),
                        },
                    );
                }
            }
        };
        remove_all();
        if have("add-apt-repository") && !direct {
            if root.run(ctx.ui, Op::AddObsPpa { refresh: true }) {
                ctx.did(format!("OBS's PPA added again for {codename}"));
            } else {
                remove_all();
                ctx.line(format!(
                    "OBS's PPA doesn't support {codename} yet; OBS stays at Ubuntu's version."
                ));
                ctx.line("Run this again in a few weeks (or dot upgrade --sources-only).");
            }
        } else {
            ctx.did("old OBS PPA removed (add-apt-repository not run here)");
        }
        changed = true;
    }
    if !changed {
        ctx.line("all update sources already on");
    }
    if failed {
        Outcome::Failed("an update source couldn't be switched back on".into())
    } else {
        Outcome::Done
    }
}

/// Step 2: everything to its newest version, apt and Flatpak.
fn update_all(ctx: &Ctx, root: &Root) -> Outcome {
    let apt = |action| {
        root.run(
            ctx.ui,
            Op::AptGet {
                action,
                packages: vec![],
            },
        )
    };
    if !apt(AptAction::Update) || !apt(AptAction::FullUpgrade) {
        return Outcome::Failed("apt couldn't update everything".into());
    }
    if have("flatpak")
        && !ctx.quiet(
            "Updating Flatpak apps",
            cmd("flatpak", &["update", "-y", "--noninteractive"]),
        )
    {
        return Outcome::Failed("flatpak update failed".into());
    }
    Outcome::Done
}

/// Step 5: is the NVIDIA driver running?
fn check_nvidia(ctx: &Ctx) -> Outcome {
    if !apps::has_nvidia() {
        ctx.line("no NVIDIA card visible");
        return Outcome::Done;
    }
    let running = ctx.output_of(cmd(
        "nvidia-smi",
        &["--query-gpu=name,driver_version", "--format=csv,noheader"],
    ));
    match running {
        Some(card) => {
            ctx.line(format!("running: {}", card.lines().next().unwrap_or("")));
            Outcome::Done
        }
        None => {
            ctx.line(
                "the driver isn't running yet. Restart first. If it still isn't running after",
            );
            ctx.line("the restart: with Secure Boot on, enrol the key on the blue MOK screen at startup,");
            ctx.line("or run: sudo ubuntu-drivers install");
            Outcome::Failed("the NVIDIA driver isn't running".into())
        }
    }
}

/// dot apps and dot install, run inside one of dot upgrade's steps: their steps become a
/// line each under it ("✔ Install: Steam"), without a box, plan or table of their own;
/// their questions (the apps' checklist) go through as they are.
struct Inside<'a> {
    ui: &'a dyn Ui,
    labels: std::cell::RefCell<std::collections::HashMap<String, String>>,
}

impl Ui for Inside<'_> {
    fn event(&self, event: Event) {
        match event {
            Event::Header { .. } | Event::Plan(_) | Event::Summary(_) => {}
            Event::Begin { id, label } => {
                self.labels.borrow_mut().insert(id, label);
            }
            Event::End { id, outcome } => {
                let label = self.labels.borrow_mut().remove(&id).unwrap_or_default();
                let line = match outcome {
                    Outcome::Done => format!("✔ {label}"),
                    Outcome::Skipped(why) => format!("↷ {label}: {why}"),
                    Outcome::Failed(why) => format!("✘ {label}: {why}"),
                };
                self.ui.event(Event::Line(line));
            }
            // Their own lines are many: only what goes wrong comes through, and the output.
            Event::Line(_) | Event::Text(_) | Event::Done(_) => {}
            other => self.ui.event(other),
        }
    }

    fn ask(&self, question: Question) -> Answer {
        self.ui.ask(question)
    }

    fn captures_output(&self) -> bool {
        self.ui.captures_output()
    }
}

/// Runs dot upgrade. The exit code: 0 worked, 1 a step failed.
pub fn run(paths: &Paths, ui: &dyn Ui, root: &Root, o: &Options) -> u8 {
    let choices = Choices::load(&paths.choices_file());
    let ctx = Ctx {
        paths,
        choices: &choices,
        ui,
        dry_run: o.dry_run,
    };
    let dir = o.sources_dir.clone().unwrap_or_else(|| SOURCES_DIR.into());
    let steps: Vec<&str> = if o.sources_only {
        vec!["Switch app update sources back on"]
    } else {
        vec![
            "Switch app update sources back on",
            "Update everything (apt and Flatpak)",
            "Apps, Snap Firefox, NVIDIA, weekly jobs (dot apps)",
            "Configs, settings, GNOME extensions (dot install)",
            "NVIDIA driver",
        ]
    };
    if !o.sources_only {
        let mut title = "After an Ubuntu upgrade".to_owned();
        if o.dry_run {
            title += " (dry run: changes nothing)";
        }
        ui.event(Event::Header {
            title,
            lines: vec![
                "Switches app update sources back on, updates everything, puts back apps".into(),
                "and settings, reinstalls GNOME extensions for the new GNOME, and checks".into(),
                "the NVIDIA driver. Needs your password once.".into(),
            ],
        });
        if !o.yes
            && ui.ask(Question::YesNo {
                text: "Continue?".into(),
                default: true,
            }) != Answer::Yes
        {
            ui.event(Event::Text("Nothing changed.".into()));
            return 0;
        }
        // apt rejects updates while the clock is wrong.
        if !apps::clock_ok(&ctx, root) {
            return 1;
        }
    }
    ui.event(Event::Plan(steps.iter().map(|s| s.to_string()).collect()));
    let inside = Inside {
        ui,
        labels: Default::default(),
    };
    let mut results = Vec::new();
    for (i, label) in steps.iter().enumerate() {
        ui.event(Event::Begin {
            id: i.to_string(),
            label: label.to_string(),
        });
        let t0 = std::time::Instant::now();
        let outcome = match i {
            0 => reenable_sources(&ctx, root, &dir),
            1 => update_all(&ctx, root),
            2 => match apps::run(
                paths,
                &inside,
                root,
                &apps::Options {
                    yes: o.yes,
                    dry_run: o.dry_run,
                },
            ) {
                0 => Outcome::Done,
                _ => Outcome::Failed("dot apps didn't finish".into()),
            },
            3 => {
                install::REINSTALL_EXTENSIONS.store(true, std::sync::atomic::Ordering::Relaxed);
                let code = install::run(
                    paths,
                    &inside,
                    &install::Options {
                        yes: true,
                        dry_run: o.dry_run,
                        desktop_only: false,
                    },
                );
                if code == 0 {
                    Outcome::Done
                } else {
                    Outcome::Failed("dot install didn't finish".into())
                }
            }
            _ => check_nvidia(&ctx),
        };
        ui.event(Event::End {
            id: i.to_string(),
            outcome: outcome.clone(),
        });
        results.push((label.to_string(), outcome, t0.elapsed().as_secs()));
    }
    let failed = results
        .iter()
        .any(|(_, o, _)| matches!(o, Outcome::Failed(_)));
    ui.event(Event::Summary(results));
    if !o.sources_only && !o.dry_run {
        ui.event(Event::Text("\nNext".into()));
        ctx.note("Run dot check, then restart. If a GNOME extension is still off afterwards, switch it on in the Extensions app.");
        ctx.note("If the NVIDIA driver wasn't running, run dot upgrade again after the restart.");
    }
    u8::from(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_files_switched_off_by_the_upgrade() {
        let off = "Types: deb\nURIs: https://example.com\nSuites: stable\nComponents: main\nEnabled: no\n";
        assert_eq!(
            enable_sources_file(off).unwrap(),
            "Types: deb\nURIs: https://example.com\nSuites: stable\nComponents: main\nEnabled: yes\n"
        );
        assert_eq!(
            enable_sources_file("Types: deb\nenabled:   NO  \n").unwrap(),
            "Types: deb\nEnabled: yes\n"
        );
        assert_eq!(enable_sources_file("Types: deb\nEnabled: yes\n"), None);
    }

    #[test]
    fn list_files_commented_out_by_the_upgrade() {
        let off = "# deb https://example.com stable main # disabled on upgrade to next\n";
        assert_eq!(
            enable_list_file(off).unwrap(),
            "deb https://example.com stable main\n"
        );
        assert_eq!(
            enable_list_file("deb https://example.com stable main\n"),
            None
        );
        assert_eq!(enable_list_file("# deb https://x y z\n"), None); // commented by you: left
    }
}
