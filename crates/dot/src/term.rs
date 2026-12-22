//! The terminal's side of a command: prints its events the way the bash dot did, and asks
//! with arrow-key prompts (dialoguer, in place of gum). Commands it runs write straight
//! to the terminal.

use dot_core::git;
use dot_core::style::Style;
use dot_core::ui::{Answer, Event, Mark, Outcome, Preview, Question, Ui};
use std::cell::Cell;
use std::io::IsTerminal;
use std::time::Instant;

pub struct Terminal {
    pub s: Style,
    /// YES_ALL=1, or --yes: every question answers yes, and says so.
    pub yes_all: bool,
    /// A setup command's steps (dot install): how many, which one is running, and when it
    /// started. Push and pull have none, and show no steps.
    steps: Cell<usize>,
    step: Cell<usize>,
    step_start: Cell<Option<Instant>>,
    start: Cell<Instant>,
}

impl Terminal {
    pub fn new(yes: bool) -> Terminal {
        Terminal {
            s: Style::for_stdout(),
            yes_all: yes || std::env::var("YES_ALL").is_ok_and(|v| v == "1"),
            steps: Cell::new(0),
            step: Cell::new(0),
            step_start: Cell::new(None),
            start: Cell::new(Instant::now()),
        }
    }

    /// Inside a step, messages are indented under its title.
    fn indent(&self) -> &'static str {
        if self.step_start.get().is_some() {
            "    "
        } else {
            ""
        }
    }

    /// The box at the start of a setup command.
    fn header(&self, title: &str, lines: &[String]) {
        let s = &self.s;
        let w = lines
            .iter()
            .map(|l| l.chars().count())
            .chain([title.chars().count()])
            .max()
            .unwrap_or(0);
        let bar = "─".repeat(w + 4);
        let pad = |text: &str| " ".repeat(w - text.chars().count());
        say!("\n{}╭{bar}╮{}", s.acc, s.n);
        say!(
            "{}│{}  {}{title}{}{}  {}│{}",
            s.acc,
            s.n,
            s.b,
            s.n,
            pad(title),
            s.acc,
            s.n
        );
        for l in lines {
            say!("{}│{}  {l}{}  {}│{}", s.acc, s.n, pad(l), s.acc, s.n);
        }
        say!("{}╰{bar}╯{}", s.acc, s.n);
    }

    /// The table of steps at the end, and how it went.
    fn summary(&self, results: &[(String, Outcome, u64)]) {
        let s = &self.s;
        let w = results
            .iter()
            .map(|(t, ..)| t.chars().count())
            .max()
            .unwrap_or(0)
            .min(46);
        say!("\n{}{}── Summary {}{}", s.acc, s.b, "─".repeat(w + 2), s.n);
        let mut failed = 0;
        for (title, outcome, secs) in results {
            let title: String = if title.chars().count() > w {
                title.chars().take(w - 1).chain(['…']).collect()
            } else {
                title.clone()
            };
            let (icon, col, word) = match outcome {
                Outcome::Done => (
                    "✔",
                    s.ok,
                    if *secs >= 2 {
                        time(*secs)
                    } else {
                        String::new()
                    },
                ),
                Outcome::Skipped(_) => ("↷", s.warn, "skipped".into()),
                Outcome::Failed(_) => {
                    failed += 1;
                    ("✘", s.err, "FAILED".into())
                }
            };
            let pad = " ".repeat(w - title.chars().count());
            say!("  {col}{icon}{} {title}{pad}  {}{word}{}", s.n, s.dim, s.n);
        }
        let took = time(self.start.get().elapsed().as_secs());
        if failed > 0 {
            let steps = if failed == 1 { "step" } else { "steps" };
            say!(
                "\n{}{}✘ {failed} {steps} failed.{} Fix the cause (see its messages above) and run it again.\n  Finished parts are skipped. Took {took}.",
                s.err,
                s.b,
                s.n
            );
        } else {
            say!("\n{}{}✔ All done{} in {took}.", s.ok, s.b, s.n);
        }
    }

    pub fn interactive() -> bool {
        std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
    }

    fn preview(&self, p: &Preview) {
        let s = &self.s;
        say!(
            "\n{}{}{}  {}\"{}\"{}",
            s.b,
            p.name,
            s.n,
            s.dim,
            p.message,
            s.n
        );
        if p.files.is_empty() {
            say!("  {}(commits not on GitHub yet){}", s.dim, s.n);
            return;
        }
        for line in p.files.iter().take(12) {
            say!("  {}", self.status_line(line));
        }
        if p.files.len() > 12 {
            say!("  {}… and {} more{}", s.dim, p.files.len() - 12, s.n);
        }
        if let Some((diff, all)) = &p.diff {
            let lines = git::diff_lines(diff, 40, all, s);
            if !lines.is_empty() {
                say!("  {}What changed:{}\n{}", s.dim, s.n, lines.join("\n"));
            }
        }
    }

    /// A `git status --short` line in git's colours: staged green, not staged red.
    fn status_line(&self, line: &str) -> String {
        if self.s.n.is_empty() || line.len() < 3 {
            return line.to_owned();
        }
        let (code, rest) = line.split_at(2);
        if code == "??" {
            return format!("\x1b[31m??\x1b[0m{rest}");
        }
        let mut chars = code.chars();
        let (x, y) = (chars.next().unwrap_or(' '), chars.next().unwrap_or(' '));
        format!("\x1b[32m{x}\x1b[31m{y}\x1b[0m{rest}")
    }

    fn said(&self, text: &str, yes: bool) {
        let s = &self.s;
        let answer = if yes { "yes" } else { "no" };
        say!("    {}?{} {text} {}› {answer}{}", s.acc, s.n, s.dim, s.n);
    }
}

impl Ui for Terminal {
    fn event(&self, event: Event) {
        let s = &self.s;
        match event {
            // One command can follow another here (dot pull, then dot install and dot apps):
            // each counts its own steps and its own time.
            Event::Plan(steps) => {
                self.steps.set(steps.len());
                self.step.set(0);
                self.start.set(Instant::now());
            }
            Event::Begin { label, .. } if self.steps.get() > 0 => {
                self.step.set(self.step.get() + 1);
                self.step_start.set(Some(Instant::now()));
                say!(
                    "\n{}{}[{}/{}] {}{}{label}{}",
                    s.acc,
                    s.b,
                    self.step.get(),
                    self.steps.get(),
                    s.n,
                    s.b,
                    s.n
                );
            }
            Event::End { outcome, .. } if self.steps.get() > 0 => {
                let secs = self.step_start.take().map_or(0, |t| t.elapsed().as_secs());
                let when = if secs >= 2 {
                    format!(" {}{}{}", s.dim, time(secs), s.n)
                } else {
                    String::new()
                };
                match outcome {
                    Outcome::Done => say!("    {}✔ done{}{when}", s.ok, s.n),
                    Outcome::Skipped(why) => say!("    {}↷ skipped:{} {why}", s.warn, s.n),
                    Outcome::Failed(why) => say!("    {}✘ failed ({why}){}{when}", s.err, s.n),
                }
            }
            Event::Begin { id, label, .. } if id == "snapshot" && Terminal::interactive() => {
                say!("{}{label}…{}", s.dim, s.n);
            }
            Event::Begin { .. } | Event::End { .. } => {}
            Event::Header { title, lines } => self.header(&title, &lines),
            // The window's: the terminal prints the ✘ lines a fix fixes itself.
            Event::Fixing(_) | Event::Waiting(_) => {}
            Event::Summary(results) => self.summary(&results),
            Event::Done(m) => say!("{}{}✔{} {m}", self.indent(), s.ok, s.n),
            Event::Warn(m) => say!("{}{}!{} {m}", self.indent(), s.warn, s.n),
            Event::Error(m) => say_err!("{}✘{} {m}", s.err, s.n),
            Event::Hint(m) => say_err!("  {}{m}{}", s.dim, s.n),
            // A command's own output inside a step (apt's, through the root helper): dimmed
            // and set in, under the step's lines.
            Event::Output(t) if self.step_start.get().is_some() => {
                say!("      {}│ {t}{}", s.dim, s.n);
            }
            Event::Text(t) | Event::Output(t) => say!("{t}"),
            Event::Line(l) | Event::Changed(l) => say!("    {l}"),
            Event::Preview(previews) => {
                for p in &previews {
                    self.preview(p);
                }
                say!();
            }
            Event::Section(title) => say!("\n{}{}{title}{}", s.acc, s.b, s.n),
            Event::Check {
                mark,
                text,
                why,
                fix,
                ..
            } => {
                let fix = fix.map_or_else(String::new, |f| format!(" {}→ {f}{}", s.dim, s.n));
                match mark {
                    Mark::Ok => say!("  {}✔{} {text}", s.ok, s.n),
                    Mark::Bad => say!("  {}✘{} {text}{fix}", s.err, s.n),
                    Mark::Info => say!("  {}–{} {text}", s.dim, s.n),
                }
                // A problem's why, dim under it.
                if mark == Mark::Bad
                    && let Some(why) = why
                {
                    say!("    {}{why}{}", s.dim, s.n);
                }
            }
        }
    }

    fn ask(&self, question: Question) -> Answer {
        let theme = dialoguer::theme::ColorfulTheme::default();
        match question {
            Question::YesNo { text, default, .. } => {
                if self.yes_all {
                    self.said(&text, true);
                    return Answer::Yes;
                }
                let yes = if Terminal::interactive() {
                    dialoguer::Confirm::with_theme(&theme)
                        .with_prompt(&text)
                        .default(default)
                        .interact()
                        .unwrap_or(false)
                } else {
                    default
                };
                if yes { Answer::Yes } else { Answer::No }
            }
            Question::Checklist { title, items, done } => {
                if !Terminal::interactive() {
                    say_err!(
                        "  {}No terminal to ask in: dot apps --yes sets up everything without asking{}",
                        self.s.dim,
                        self.s.n
                    );
                    return Answer::Cancel;
                }
                let s = &self.s;
                say!(
                    "\n{}{title}{}: Space ticks or unticks, Enter starts.",
                    s.b,
                    s.n
                );
                if !done.is_empty() {
                    say!("{}Already done: {}{}", s.dim, done.join(", "), s.n);
                }
                let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
                let ticked = vec![true; labels.len()];
                match dialoguer::MultiSelect::with_theme(&theme)
                    .items(&labels)
                    .defaults(&ticked)
                    .interact_opt()
                {
                    Ok(Some(chosen)) => {
                        Answer::Picked(chosen.into_iter().map(|i| items[i].id.clone()).collect())
                    }
                    _ => Answer::Cancel,
                }
            }
            Question::Identity { name, email } => {
                if !Terminal::interactive() {
                    return Answer::Cancel; // asked again next time, in a terminal
                }
                let s = &self.s;
                say!(
                    "\n  {}Your name and email for git commits{} {}(asked once on this computer, and Enter keeps it){}",
                    s.b,
                    s.n,
                    s.dim,
                    s.n
                );
                let ask = |prompt: &str, initial: &str| {
                    dialoguer::Input::<String>::with_theme(&theme)
                        .with_prompt(prompt)
                        .with_initial_text(initial)
                        .allow_empty(true)
                        .interact_text()
                        .ok()
                };
                match (ask("Name", &name), ask("Email", &email)) {
                    (Some(n), Some(e)) => Answer::Identity(n, e),
                    _ => Answer::Cancel,
                }
            }
            Question::Save { mut message } => {
                if !Terminal::interactive() {
                    say_err!(
                        "  {}No terminal to ask in: dot push --yes saves without asking{}",
                        self.s.dim,
                        self.s.n
                    );
                    return Answer::Cancel;
                }
                loop {
                    let pick = dialoguer::Select::with_theme(&theme)
                        .with_prompt("Save to GitHub?")
                        .items(["Save", "Change the message", "Cancel"])
                        .default(0)
                        .interact_opt()
                        .ok()
                        .flatten();
                    match pick {
                        Some(0) => return Answer::Save(message),
                        Some(1) => {
                            if let Ok(m) = dialoguer::Input::<String>::with_theme(&theme)
                                .with_prompt("Message")
                                .with_initial_text(&message)
                                .allow_empty(true)
                                .interact_text()
                            {
                                // Empty: back to the one that says what changed.
                                if !m.trim().is_empty() {
                                    message = m;
                                }
                            }
                        }
                        _ => return Answer::Cancel,
                    }
                }
            }
        }
    }

    fn captures_output(&self) -> bool {
        false
    }
}

/// A time as the bash scripts say it: 42s, 3m 05s.
fn time(secs: u64) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else {
        format!("{}m {:02}s", secs / 60, secs % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dot_core::ui::StepName;

    /// Bug: after dot pull applied the changes (12 steps), its dot apps counted on from
    /// there: "[13/5]".
    #[test]
    fn each_command_counts_its_own_steps() {
        let ui = Terminal::new(false);
        for steps in [3, 2] {
            ui.event(Event::Plan(vec![StepName::new("x"); steps]));
            for n in 1..=steps {
                ui.event(Event::Begin {
                    id: n.to_string(),
                    label: "x".into(),
                    plain: None,
                });
                assert_eq!((ui.step.get(), ui.steps.get()), (n, steps));
                ui.event(Event::End {
                    id: n.to_string(),
                    outcome: Outcome::Done,
                });
            }
        }
    }
}
