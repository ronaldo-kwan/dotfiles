//! Running setup steps (dot install's and dot ssh's), and the steps both systems share: your
//! name and email for git, VS Code's extensions and Claude Code's settings.

use crate::applied;
use crate::choices::list_of;
use crate::step::{Ctx, cmd, have};
use crate::ui::{Answer, Event, Outcome, Question, StepName};
use std::time::Instant;

pub type Step = fn(&Ctx) -> Outcome;

/// Runs steps in order, each to the end even when one fails, then the summary.
pub fn run_steps(ctx: &Ctx, steps: &[(&str, Step)], plain: fn(&str) -> Option<&'static str>) -> u8 {
    ctx.ui.event(Event::Plan(
        steps
            .iter()
            .map(|(t, _)| StepName::maybe_plain(*t, plain(t)))
            .collect(),
    ));
    let mut results = Vec::new();
    for (i, (title, step)) in steps.iter().enumerate() {
        let id = i.to_string();
        ctx.ui.event(Event::Begin {
            id: id.clone(),
            label: title.to_string(),
            plain: plain(title).map(Into::into),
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
pub fn not_chosen() -> Outcome {
    Outcome::Skipped("not chosen".into())
}

pub fn setup_list(ctx: &Ctx, name: &str) -> Vec<String> {
    list_of(&std::fs::read_to_string(ctx.paths.setup().join(name)).unwrap_or_default())
}

// --- Your name and email for git commits ----------------------------------------------------

/// Asks once per computer (kept in ~/.config/git/user.gitconfig, not in the repo). The
/// website's DOTFILES_GIT_NAME and DOTFILES_GIT_EMAIL answer it without asking.
pub fn git_identity(ctx: &Ctx) {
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

// --- VS Code extensions ----------------------------------------------------------------------

pub fn vscode_extensions(ctx: &Ctx) -> Outcome {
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

// --- Claude Code's settings -----------------------------------------------------------------

/// Claude Code's settings: the saved ones put back (setup/apps/claude-settings.json, the
/// whole ~/.claude/settings.json that dot push saved), then its credit lines turned off in
/// commits and pull requests, if they aren't already (claude.rs says why it's not linked).
pub fn claude_settings(ctx: &Ctx) -> Outcome {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::choices::Choices;
    use crate::paths::Paths;
    use crate::ui::{Answer, Event, Question, Recorder};
    use std::path::{Path, PathBuf};

    fn in_home(home: &Path, ui: &Recorder, check: impl FnOnce(&Ctx)) {
        let paths = Paths {
            home: home.into(),
            dotfiles: home.join("d"),
            vault: home.join("v"),
        };
        check(&Ctx {
            paths: &paths,
            choices: &Choices::default(),
            ui,
            dry_run: false,
        });
    }

    #[test]
    fn a_failed_step_doesnt_stop_the_ones_after_it() {
        let t = tempfile::tempdir().unwrap();
        let ui = Recorder::default();
        let steps: [(&str, Step); 3] = [
            ("One", |_| Outcome::Done),
            ("Two", |_| Outcome::Failed("why".into())),
            ("Three", |_| Outcome::Done),
        ];
        let mut code = 0;
        in_home(t.path(), &ui, |ctx| {
            code = run_steps(ctx, &steps, |_| None);
        });
        assert_eq!(code, 1);
        let (mut begun, mut ended, mut summary) = (Vec::new(), Vec::new(), Vec::new());
        for event in ui.events() {
            match event {
                Event::Begin { id, label, .. } => begun.push((id, label)),
                Event::End { id, .. } => {
                    ended.extend(begun.iter().filter(|b| b.0 == id).map(|b| b.1.clone()));
                }
                Event::Summary(results) => summary = results,
                _ => {}
            }
        }
        assert_eq!(ended, ["One", "Two", "Three"]);
        assert_eq!(summary[1].1, Outcome::Failed("why".into()));
    }

    #[test]
    fn a_name_without_an_email_still_asks() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join(".config/git/user.gitconfig");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "[user]\n\tname = Ada\n").unwrap();
        let ui = Recorder::default();
        ui.answers.lock().unwrap().push(Answer::Cancel);
        in_home(t.path(), &ui, git_identity);
        let asked = ui.asked.lock().unwrap();
        assert!(
            asked.iter().any(|q| matches!(q, Question::Identity { .. })),
            "{asked:?}"
        );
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

    #[test]
    fn the_plain_name_goes_with_the_step() {
        let t = tempfile::tempdir().unwrap();
        let ui = Recorder::default();
        let steps: [(&str, Step); 1] = [("One", |_| Outcome::Done)];
        in_home(t.path(), &ui, |ctx| {
            run_steps(ctx, &steps, |t| (t == "One").then_some("The first"));
        });
        let plain = ui.events().into_iter().find_map(|e| match e {
            Event::Begin { plain, .. } => plain,
            _ => None,
        });
        assert_eq!(plain.as_deref(), Some("The first"));
    }
}
