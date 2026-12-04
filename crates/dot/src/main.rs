//! dot: one command for everything in ~/code/github/dotfiles, in a terminal or a window.
//!   dot                 opens the window (in a terminal without a screen: where things
//!                       stand, and the commands)
//!   dot <command>       runs one (dot help lists them)
//!   dot help <command>  what one does, with examples (or: dot <command> --help)
//!   dot --gui           the window (what the app launcher runs)
//! push, pull, install, apps, upgrade and fresh are Rust (dot-core); the other commands still run the bash scripts (the
//! bash dot, bin/*.sh) until each moves here (docs/maintenance.md, "The Rust app").
//! `dot cd` is the dot() function in .bashrc.
//!
//! Exit codes: 0 done, 1 something failed, 2 the command line was wrong.
//!
//! Its arguments are read by hand, not with clap: the help and the errors are dot's own
//! (the same as the bash dot's), and a command's arguments go to its script as they are.

mod term;

use dot_core::commands::{self, Command as DotCommand};
use dot_core::paths::Paths;
use dot_core::style::Style;
use dot_core::ui::{Answer, Question, Ui};
use dot_core::{apps, install, pull, push, repo, upgrade};
use dot_privileged::{Client, Event, HELPER_PATH, Op};
use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode, Stdio};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (cmd, rest) = match args.split_first() {
        Some((cmd, rest)) => (cmd.as_str(), rest),
        None => ("", &[][..]),
    };
    let s = Style::for_stdout();
    match cmd {
        "" => no_command(&s),
        "-h" | "--help" => {
            print!("{}", commands::usage(&s));
            ExitCode::SUCCESS
        }
        "-V" | "--version" => version(),
        "--gui" => gui(),
        // Not in the help: for the build (site/commands.json, the .deb's tab completion).
        "commands" => commands_out(rest),
        "helper-ping" => helper_ping(rest),
        // The snapshots, into setup/ or another folder (for the bash dot push and the tests).
        "snapshot" => {
            let Some(paths) = paths_or_say(&s) else {
                return ExitCode::FAILURE;
            };
            let dir = rest
                .first()
                .map_or_else(|| paths.setup(), std::path::PathBuf::from);
            match dot_core::snapshot::write(&paths, &dir) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("snapshot: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        // The system check alone (tests/fresh.rs compares it with bootstrap.sh's).
        "check-system" => {
            let file = rest.first().map_or("/etc/os-release", String::as_str);
            let ui = term::Terminal::new(false);
            match dot_core::fresh::check_system(&ui, std::path::Path::new(file)) {
                Ok(()) => ExitCode::SUCCESS,
                Err(code) => ExitCode::from(code),
            }
        }
        _ => match commands::find(cmd) {
            Some(c) if rest.iter().any(|a| a == "-h" || a == "--help") => {
                // Before anything runs: the scripts would take --help as an ordinary
                // option and start.
                print!("{}", commands::details(c, &s));
                ExitCode::SUCCESS
            }
            Some(c) => run(c, rest, &s),
            // The old name: what dot push would save.
            None if cmd == "save" => {
                let mut args = vec!["--dry-run".to_owned()];
                args.extend_from_slice(rest);
                push(&args, &s)
            }
            None => unknown(cmd, &s),
        },
    }
}

/// `dot` alone: the window when there's a screen to show it on, else where things stand and
/// the commands (DOT_PLAIN=1 asks for that too).
fn no_command(s: &Style) -> ExitCode {
    let plain = std::env::var_os("DOT_PLAIN").is_some_and(|v| !v.is_empty());
    if has_display() && !plain && cfg!(feature = "gui") {
        // Its own process, so this terminal is free again and Ctrl+C here doesn't close it.
        let opened = std::env::current_exe().and_then(|exe| {
            Command::new(exe)
                .arg("--gui")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .process_group(0)
                .spawn()
        });
        match opened {
            Ok(_) => {
                println!(
                    "{}Opening the dotfiles window… (dot help: the commands for here){}",
                    s.dim, s.n
                );
                return ExitCode::SUCCESS;
            }
            Err(e) => err(s, &format!("couldn't open the window: {e}")),
        }
    }
    println!();
    if let Ok(paths) = Paths::discover() {
        for status in repo::statuses(&paths) {
            println!("{}", status.line(s));
        }
    }
    print!("{}", commands::usage(s));
    ExitCode::SUCCESS
}

fn has_display() -> bool {
    ["WAYLAND_DISPLAY", "DISPLAY"]
        .iter()
        .any(|v| std::env::var_os(v).is_some_and(|s| !s.is_empty()))
}

/// The app's version, and the dotfiles' (git describe, as the bash dot says it).
fn version() -> ExitCode {
    let dotfiles = Paths::discover().ok().and_then(|p| {
        let out = Command::new("git")
            .arg("-C")
            .arg(&p.dotfiles)
            .args(["describe", "--tags", "--always", "--dirty"])
            .stderr(Stdio::null())
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    });
    match dotfiles {
        Some(d) => println!("dot {} (dotfiles {d})", dot_core::VERSION),
        None => println!("dot {}", dot_core::VERSION),
    }
    ExitCode::SUCCESS
}

/// Runs one of dot's commands.
fn run(c: &DotCommand, rest: &[String], s: &Style) -> ExitCode {
    match c.name {
        "help" => match rest.first() {
            None => {
                print!("{}", commands::usage(s));
                ExitCode::SUCCESS
            }
            Some(name) => match commands::find(name) {
                Some(c) => {
                    print!("{}", commands::details(c, s));
                    ExitCode::SUCCESS
                }
                None => usage_error(s, &format!("no command called {name}"), None),
            },
        },
        "cd" => {
            err(
                s,
                "dot cd works from the dot() function in ~/.bashrc, which this terminal doesn't have yet",
            );
            hint(s, "Open a new terminal, or: cd ~/code/github/dotfiles");
            ExitCode::FAILURE
        }
        "push" => push(rest, s),
        "pull" => pull(rest, s),
        "install" => install(rest, s),
        "apps" => apps(rest, s),
        "upgrade" => upgrade(rest, s),
        "fresh" => fresh(rest, s),
        "check" => check(rest, s),
        "uninstall" => uninstall(rest, s),
        "ssh" => {
            if let Some(a) = rest.first() {
                return usage_error(s, &format!("dot ssh: unknown option {a}"), Some("ssh"));
            }
            let Some(paths) = paths_or_say(s) else {
                return ExitCode::FAILURE;
            };
            ExitCode::from(dot_core::ssh::run(&paths, &term::Terminal::new(false)))
        }
        // Everything else is still the bash dot's (it starts bin/*.sh).
        "edit" => edit(rest, s),
        "vm" => vm(rest, s),
        name => unknown(name, s),
    }
}

/// `dot push [message] [--dry-run|-n] [--no-snapshot] [--yes|-y]`.
fn push(rest: &[String], s: &Style) -> ExitCode {
    let mut o = push::Options {
        snapshot: true,
        ..push::Options::default()
    };
    let mut words = Vec::new();
    for a in rest {
        match a.as_str() {
            "-n" | "--dry-run" => o.dry_run = true,
            "--no-snapshot" => o.snapshot = false,
            "-y" | "--yes" => o.yes = true,
            a if a.starts_with('-') => {
                return usage_error(s, &format!("dot push: unknown option {a}"), Some("push"));
            }
            a => words.push(a),
        }
    }
    o.message = words.join(" ");
    let Some(paths) = paths_or_say(s) else {
        return ExitCode::FAILURE;
    };
    let ui = term::Terminal::new(o.yes);
    o.yes = ui.yes_all;
    ExitCode::from(push::run(&paths, &ui, &o))
}

/// `dot pull [--yes|-y]`: gets the changes, then offers to apply them.
fn pull(rest: &[String], s: &Style) -> ExitCode {
    let mut yes = false;
    for a in rest {
        match a.as_str() {
            "-y" | "--yes" => yes = true,
            a => return usage_error(s, &format!("dot pull: unknown option {a}"), Some("pull")),
        }
    }
    let Some(paths) = paths_or_say(s) else {
        return ExitCode::FAILURE;
    };
    let ui = term::Terminal::new(yes);
    let pulled = pull::run(&paths, &ui);
    if pulled.code != 0 || pulled.changed.is_empty() {
        return ExitCode::from(pulled.code);
    }
    // Config files are links, so they're live already; settings, extensions and new links
    // need dot install. New apps need dot apps.
    println!();
    let asked = |text: &str| {
        ui.ask(Question::YesNo {
            text: text.into(),
            default: true,
        }) == Answer::Yes
    };
    if asked("Apply the changes to this computer now (dot install)?") {
        let o = install::Options {
            yes: true,
            ..install::Options::default()
        };
        if install::run(&paths, &ui, &o) != 0 {
            return ExitCode::FAILURE;
        }
    } else {
        hint(s, "Apply them later: dot install");
    }
    if pulled.apps_changed() {
        if asked("The app list changed. Install the new apps too (dot apps)?") {
            let root = dot_core::root::Root::new(false);
            if apps::run(&paths, &ui, &root, &apps::Options::default()) != 0 {
                return ExitCode::FAILURE;
            }
        } else {
            hint(s, "Install them later: dot apps");
        }
    }
    ExitCode::SUCCESS
}

/// `dot install [--yes|-y] [--desktop-only] [--dry-run|-n]` (DRY_RUN=1 works too).
fn install(rest: &[String], s: &Style) -> ExitCode {
    let mut o = install::Options {
        dry_run: std::env::var("DRY_RUN").is_ok_and(|v| v == "1"),
        ..install::Options::default()
    };
    for a in rest {
        match a.as_str() {
            "-y" | "--yes" | "--all" => o.yes = true,
            "--desktop-only" => o.desktop_only = true,
            "-n" | "--dry-run" => o.dry_run = true,
            a => {
                return usage_error(
                    s,
                    &format!("dot install: unknown option {a}"),
                    Some("install"),
                );
            }
        }
    }
    let Some(paths) = paths_or_say(s) else {
        return ExitCode::FAILURE;
    };
    let ui = term::Terminal::new(o.yes);
    o.yes = ui.yes_all;
    ExitCode::from(install::run(&paths, &ui, &o))
}

/// `dot apps [--yes|-y] [--dry-run|-n]` (DRY_RUN=1 works too).
fn apps(rest: &[String], s: &Style) -> ExitCode {
    let mut o = apps::Options {
        dry_run: std::env::var("DRY_RUN").is_ok_and(|v| v == "1"),
        ..apps::Options::default()
    };
    for a in rest {
        match a.as_str() {
            "-y" | "--yes" | "--all" => o.yes = true,
            "-n" | "--dry-run" => o.dry_run = true,
            a => return usage_error(s, &format!("dot apps: unknown option {a}"), Some("apps")),
        }
    }
    let Some(paths) = paths_or_say(s) else {
        return ExitCode::FAILURE;
    };
    let ui = term::Terminal::new(o.yes);
    o.yes = ui.yes_all;
    let root = dot_core::root::Root::new(o.dry_run);
    ExitCode::from(apps::run(&paths, &ui, &root, &o))
}

/// `dot upgrade [--yes|-y] [--sources-only] [--dry-run|-n]` (DRY_RUN=1 works too, and
/// SOURCES_DIR for tests).
fn upgrade(rest: &[String], s: &Style) -> ExitCode {
    let mut o = upgrade::Options {
        dry_run: std::env::var("DRY_RUN").is_ok_and(|v| v == "1"),
        sources_dir: std::env::var_os("SOURCES_DIR")
            .filter(|d| !d.is_empty())
            .map(Into::into),
        ..upgrade::Options::default()
    };
    for a in rest {
        match a.as_str() {
            "-y" | "--yes" | "--all" => o.yes = true,
            "--sources-only" => o.sources_only = true,
            "-n" | "--dry-run" => o.dry_run = true,
            a => {
                return usage_error(
                    s,
                    &format!("dot upgrade: unknown option {a}"),
                    Some("upgrade"),
                );
            }
        }
    }
    let Some(paths) = paths_or_say(s) else {
        return ExitCode::FAILURE;
    };
    let ui = term::Terminal::new(o.yes);
    o.yes = ui.yes_all;
    let root = dot_core::root::Root::new(o.dry_run);
    let code = upgrade::run(&paths, &ui, &root, &o);
    // Then dot check: what to fix after the upgrade, asking as it goes.
    if !o.sources_only && !o.dry_run {
        let c = dot_core::check::Options {
            mode: dot_core::check::Mode::Full,
            can_ask: term::Terminal::interactive() && !ui.yes_all,
        };
        dot_core::check::run(&paths, &ui, &root, &c);
    }
    ExitCode::from(code)
}

/// `dot uninstall [--apps] [--yes|-y] [--dry-run|-n]` (DRY_RUN=1 works too).
fn uninstall(rest: &[String], s: &Style) -> ExitCode {
    let mut o = dot_core::uninstall::Options {
        dry_run: std::env::var("DRY_RUN").is_ok_and(|v| v == "1"),
        ..dot_core::uninstall::Options::default()
    };
    for a in rest {
        match a.as_str() {
            "--apps" => o.apps = true,
            "-y" | "--yes" | "--all" => o.yes = true,
            "-n" | "--dry-run" => o.dry_run = true,
            a => {
                return usage_error(
                    s,
                    &format!("dot uninstall: unknown option {a}"),
                    Some("uninstall"),
                );
            }
        }
    }
    let Some(paths) = paths_or_say(s) else {
        return ExitCode::FAILURE;
    };
    let ui = term::Terminal::new(o.yes);
    o.yes = ui.yes_all;
    // It asks before undoing anything: with no one to ask, only --yes says to go ahead.
    if !o.yes && !term::Terminal::interactive() {
        err(
            s,
            "dot uninstall asks first: run it in a terminal, or with --yes",
        );
        return ExitCode::FAILURE;
    }
    let root = dot_core::root::Root::new(o.dry_run);
    ExitCode::from(dot_core::uninstall::run(&paths, &ui, &root, &o))
}

/// `dot check [--fix] [--notify]`: is this computer still set up as the dotfiles say?
fn check(rest: &[String], s: &Style) -> ExitCode {
    use dot_core::check::{Mode, Options};
    let mut mode = Mode::Full;
    for a in rest {
        match a.as_str() {
            "--fix" => mode = Mode::Fix,
            "--notify" => mode = Mode::Notify,
            a => return usage_error(s, &format!("dot check: unknown option {a}"), Some("check")),
        }
    }
    let Some(paths) = paths_or_say(s) else {
        return ExitCode::FAILURE;
    };
    let ui = term::Terminal::new(false);
    let o = Options {
        mode,
        can_ask: term::Terminal::interactive() && !ui.yes_all,
    };
    let root = dot_core::root::Root::new(false);
    ExitCode::from(dot_core::check::run(&paths, &ui, &root, &o))
}

/// `dot fresh [--yes|-y] [--dry-run|-n]`: a new computer's whole setup (DRY_RUN=1 too).
fn fresh(rest: &[String], s: &Style) -> ExitCode {
    let mut o = dot_core::fresh::Options {
        dry_run: std::env::var("DRY_RUN").is_ok_and(|v| v == "1"),
        ..dot_core::fresh::Options::default()
    };
    for a in rest {
        match a.as_str() {
            "-y" | "--yes" | "--all" => o.yes = true,
            "-n" | "--dry-run" => o.dry_run = true,
            a => return usage_error(s, &format!("dot fresh: unknown option {a}"), Some("fresh")),
        }
    }
    let Some(paths) = paths_or_say(s) else {
        return ExitCode::FAILURE;
    };
    // Ctrl+C during the restart's countdown: stay. (Before it, it stops dot as usual.)
    let _ = ctrlc::set_handler(|| {
        if dot_core::fresh::COUNTING_DOWN.load(std::sync::atomic::Ordering::Relaxed) {
            dot_core::fresh::STAY.store(true, std::sync::atomic::Ordering::Relaxed);
        } else {
            std::process::exit(130);
        }
    });
    let ui = term::Terminal::new(o.yes);
    o.yes = ui.yes_all;
    let root = dot_core::root::Root::new(o.dry_run);
    ExitCode::from(dot_core::fresh::run(&paths, &ui, &root, &o))
}

fn paths_or_say(s: &Style) -> Option<Paths> {
    Paths::discover()
        .inspect_err(|e| err(s, &format!("couldn't find the dotfiles: {e}")))
        .ok()
}

/// Hands the command to the bash dot in the dotfiles folder, in this process's place.
/// `dot edit`: the dotfiles in VS Code, or else in $VISUAL or $EDITOR.
fn edit(rest: &[String], s: &Style) -> ExitCode {
    if let Some(a) = rest.first() {
        return usage_error(s, &format!("dot edit: unknown option {a}"), Some("edit"));
    }
    let Some(paths) = paths_or_say(s) else {
        return ExitCode::FAILURE;
    };
    let editor = if dot_core::step::have("code") {
        "code".to_owned()
    } else {
        ["VISUAL", "EDITOR"]
            .iter()
            .filter_map(|v| std::env::var(v).ok())
            .find(|e| !e.trim().is_empty())
            .unwrap_or_default()
    };
    // $EDITOR may be a command with options: "code --wait".
    let mut words = editor.split_whitespace();
    let Some(program) = words.next() else {
        err(s, "VS Code isn't installed, and $EDITOR isn't set");
        hint(
            s,
            &format!("The files are in {}", paths.tilde(&paths.dotfiles)),
        );
        return ExitCode::FAILURE;
    };
    let e = Command::new(program)
        .args(words)
        .arg(&paths.dotfiles)
        .exec();
    err(s, &format!("couldn't start {program}: {e}"));
    ExitCode::FAILURE
}

/// `dot vm …`: the test in a virtual machine, which stays a script (scripts/test-vm.sh).
fn vm(rest: &[String], s: &Style) -> ExitCode {
    let Some(paths) = paths_or_say(s) else {
        return ExitCode::FAILURE;
    };
    let e = Command::new("bash")
        .arg(paths.dotfiles.join("scripts/test-vm.sh"))
        .args(rest)
        .env("DOTFILES", &paths.dotfiles)
        .exec();
    err(s, &format!("couldn't run dot vm: {e}"));
    ExitCode::FAILURE
}

fn unknown(cmd: &str, s: &Style) -> ExitCode {
    if let Some(now) = commands::moved(cmd) {
        return usage_error(s, &format!("dot {cmd} is now: {now}"), None);
    }
    err(s, &format!("dot has no command called {cmd}"));
    if let Some(guess) = commands::suggest(cmd) {
        hint(s, &format!("Did you mean: {guess}?"));
    }
    hint(s, "See all of them: dot help");
    ExitCode::from(2)
}

fn err(s: &Style, msg: &str) {
    eprintln!("{}✘{} {msg}", s.err, s.n);
}

fn hint(s: &Style, msg: &str) {
    eprintln!("  {}{msg}{}", s.dim, s.n);
}

/// A wrong command line: says so, and where to look; exit code 2.
fn usage_error(s: &Style, msg: &str, command: Option<&str>) -> ExitCode {
    err(s, msg);
    let more = command.map(|c| format!(" {c}")).unwrap_or_default();
    hint(s, &format!("See: dot help{more}"));
    ExitCode::from(2)
}

/// `dot commands --json | --names | --bash-completion`.
fn commands_out(rest: &[String]) -> ExitCode {
    match rest.first().map(String::as_str) {
        Some("--json") => print!("{}", commands::json()),
        Some("--names") => {
            for c in commands::COMMANDS {
                println!("{}", c.name);
            }
        }
        Some("--bash-completion") => print!("{}", commands::bash_completion()),
        // What dot apps sets up, for the website (site/apps.json).
        Some("--apps-json") => {
            let apps: Vec<serde_json::Value> = dot_core::apps::entries()
                .iter()
                .map(|e| serde_json::json!({ "choice": e.choice, "name": e.name }))
                .collect();
            println!("{}", serde_json::to_string_pretty(&apps).expect("JSON"));
        }
        _ => {
            return usage_error(
                &Style::for_stdout(),
                "dot commands takes --json, --names, --bash-completion or --apps-json",
                None,
            );
        }
    }
    ExitCode::SUCCESS
}

#[cfg(feature = "gui")]
fn gui() -> ExitCode {
    dot_gui::run()
}

#[cfg(not(feature = "gui"))]
fn gui() -> ExitCode {
    eprintln!("dot: this build has no window (built without the gui feature)");
    ExitCode::from(2)
}

/// `dot helper-ping [--helper PATH] [--no-pkexec]`: starts the root helper and checks that
/// it answers (GNOME asks for your password).
fn helper_ping(rest: &[String]) -> ExitCode {
    let s = Style::for_stdout();
    let mut helper = HELPER_PATH.to_owned();
    let mut no_pkexec = false;
    let mut apt_update = false;
    let mut args = rest.iter();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--no-pkexec" => no_pkexec = true,
            // Then, as root through the helper: apt-get update (harmless, and what dot apps
            // runs first), to check the whole way works.
            "--apt-update" => apt_update = true,
            "--helper" => match args.next() {
                Some(p) => helper = p.clone(),
                None => return usage_error(&s, "--helper needs a path", None),
            },
            _ => return usage_error(&s, &format!("dot helper-ping: unknown option {a}"), None),
        }
    }
    let mut command = if no_pkexec {
        Command::new(&helper)
    } else {
        let mut c = Command::new("pkexec");
        c.arg(&helper);
        c
    };
    command.arg("--serve");
    let result = Client::spawn(command).and_then(|mut client| {
        let mut pong = None;
        let last = client.request(&Op::Ping {}, |e| {
            if let Event::Pong { version, uid } = e {
                pong = Some((version.clone(), *uid));
            }
        })?;
        Ok((pong, last))
    });
    match result {
        Ok((Some((version, uid)), Event::Exit { code: 0 })) => {
            let who = if uid == 0 { "root" } else { "not root" };
            println!("✔ the helper answered: version {version}, running as {who} (uid {uid})");
            if !apt_update {
                return ExitCode::SUCCESS;
            }
            let ui = term::Terminal::new(false);
            let update = dot_privileged::Op::AptGet {
                action: dot_privileged::AptAction::Update,
                packages: vec![],
            };
            if dot_core::root::Root::new(false).run(&ui, update) {
                println!("✔ apt-get update ran as root, through the helper");
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Ok((_, last)) => {
            err(&s, &format!("the helper answered oddly: {last:?}"));
            ExitCode::FAILURE
        }
        Err(e) => {
            err(&s, &format!("the helper didn't answer: {e}"));
            hint(
                &s,
                &format!("(cancelled the password dialog, or {helper} isn't installed?)"),
            );
            ExitCode::FAILURE
        }
    }
}
