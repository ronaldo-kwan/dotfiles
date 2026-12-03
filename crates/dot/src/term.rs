//! The terminal's side of a command: prints its events the way the bash dot did, and asks
//! with arrow-key prompts (dialoguer, in place of gum). Commands it runs write straight
//! to the terminal.

use dot_core::git;
use dot_core::style::Style;
use dot_core::ui::{Answer, Event, Preview, Question, Ui};
use std::io::IsTerminal;

pub struct Terminal {
    pub s: Style,
    /// YES_ALL=1, or --yes: every question answers yes, and says so.
    pub yes_all: bool,
}

impl Terminal {
    pub fn new(yes: bool) -> Terminal {
        Terminal {
            s: Style::for_stdout(),
            yes_all: yes || std::env::var("YES_ALL").is_ok_and(|v| v == "1"),
        }
    }

    fn interactive() -> bool {
        std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
    }

    fn preview(&self, p: &Preview) {
        let s = &self.s;
        println!(
            "\n{}{}{}  {}\"{}\"{}",
            s.b, p.name, s.n, s.dim, p.message, s.n
        );
        if p.files.is_empty() {
            println!("  {}(commits not on GitHub yet){}", s.dim, s.n);
            return;
        }
        for line in p.files.iter().take(12) {
            println!("  {}", self.status_line(line));
        }
        if p.files.len() > 12 {
            println!("  {}… and {} more{}", s.dim, p.files.len() - 12, s.n);
        }
        if let Some((diff, all)) = &p.diff {
            let lines = git::diff_lines(diff, 40, all, s);
            if !lines.is_empty() {
                println!("  {}What changed:{}\n{}", s.dim, s.n, lines.join("\n"));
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
        println!("    {}?{} {text} {}› {answer}{}", s.acc, s.n, s.dim, s.n);
    }
}

impl Ui for Terminal {
    fn event(&self, event: Event) {
        let s = &self.s;
        match event {
            Event::Begin { id, label } if id == "snapshot" && Terminal::interactive() => {
                println!("{}{label}…{}", s.dim, s.n);
            }
            Event::Begin { .. } | Event::End { .. } => {}
            Event::Done(m) => println!("{}✔{} {m}", s.ok, s.n),
            Event::Warn(m) => println!("{}!{} {m}", s.warn, s.n),
            Event::Error(m) => eprintln!("{}✘{} {m}", s.err, s.n),
            Event::Hint(m) => eprintln!("  {}{m}{}", s.dim, s.n),
            Event::Text(t) | Event::Output(t) => println!("{t}"),
            Event::Line(l) => println!("    {l}"),
            Event::Preview(previews) => {
                for p in &previews {
                    self.preview(p);
                }
                println!();
            }
        }
    }

    fn ask(&self, question: Question) -> Answer {
        let theme = dialoguer::theme::ColorfulTheme::default();
        match question {
            Question::YesNo { text, default } => {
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
            Question::Save { mut message } => {
                if !Terminal::interactive() {
                    eprintln!(
                        "  {}No terminal to ask in: dot push --yes saves without asking{}",
                        self.s.dim, self.s.n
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
