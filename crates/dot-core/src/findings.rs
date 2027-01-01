//! What a system's check finds, and running its fixes: the same lines, questions and summary
//! for each system. What it looks at, and what fixes it, are the system's own ([`Remedies`]).

use crate::paths::Paths;
use crate::style::Style;
use crate::ui::{
    self, Answer, Event, FixStep, Fixing, Mark, Outcome, Question, Rank, StepName, Ui,
};
use std::collections::BTreeMap;
use std::process::Command;
use std::time::Instant;

/// What a system's check knows that its fixes need: how each is offered and explained.
pub trait Remedies {
    type Fix: Copy + Ord;
    /// The command or words on the ✘ line.
    fn hint(&self, paths: &Paths, fix: Self::Fix) -> String;
    /// What to do for a fix with no button, in plain words.
    fn plain_hint(&self, fix: Self::Fix) -> Option<&'static str>;
    /// Its step on the Fix page, if it has one.
    fn step(&self, fix: Self::Fix) -> Option<FixStep>;
    /// A step's name for the window.
    fn step_name(&self, title: &str) -> StepName;
    /// The step's question, for the window.
    fn fixing(&self, fix: Self::Fix, found: &[(String, String, bool)], hint: String) -> Fixing;
}

// --- What a check finds ------------------------------------------------------------------

/// Why a problem matters: the sentence the terminal prints, and, when that one has
/// developer's words in it, the plain sentence the window's Plain mode shows instead.
/// It also says how much the problem matters: most can wait.
#[derive(Clone, Copy)]
pub struct Why<'a> {
    pub text: &'a str,
    pub plain: Option<&'a str>,
    pub rank: Rank,
}

impl<'a> Why<'a> {
    /// A sentence for the terminal, and its plain twin for Plain mode.
    pub const fn both(text: &'a str, plain: &'a str) -> Why<'a> {
        Why {
            text,
            plain: Some(plain),
            rank: Rank::CanWait,
        }
    }

    /// One sentence for both.
    pub const fn one(text: &'a str) -> Why<'a> {
        Why {
            text,
            plain: None,
            rank: Rank::CanWait,
        }
    }

    /// You could lose work, or can't save, until it's fixed.
    pub const fn important(self) -> Why<'a> {
        Why {
            rank: Rank::Important,
            ..self
        }
    }

    /// An extra: fine to leave.
    pub const fn nice(self) -> Why<'a> {
        Why {
            rank: Rank::Nice,
            ..self
        }
    }
}

impl<'a> From<&'a str> for Why<'a> {
    fn from(text: &'a str) -> Why<'a> {
        Why::one(text)
    }
}

/// What a full check found, for the fixes after it.
pub struct Found<'a, R: Remedies> {
    pub paths: &'a Paths,
    pub ui: &'a dyn Ui,
    pub problems: usize,
    /// Each fix's ✘ lines (text, plain title, whether a developer's), shown before it's
    /// offered.
    pub why: BTreeMap<R::Fix, Vec<(String, String, bool)>>,
    /// True while the rows are a developer's only (the "dev" choice's).
    pub dev: bool,
    /// The system's own part: its fixes, and what it found that they need.
    pub here: R,
}

impl<R: Remedies> Found<'_, R> {
    pub fn section(&self, title: &str) {
        self.ui.event(Event::Section(title.into()));
    }

    pub fn ok(&self, text: impl Into<String>, plain: &str) {
        self.ui.event(Event::Check {
            mark: Mark::Ok,
            text: text.into(),
            why: None,
            plain_why: None,
            fix: None,
            plain: plain.into(),
            plain_fix: None,
            dev: self.dev,
            rank: Rank::default(),
            step: None,
        });
    }

    pub fn info(&self, text: impl Into<String>, plain: &str) {
        self.ui.event(Event::Check {
            mark: Mark::Info,
            text: text.into(),
            why: None,
            plain_why: None,
            fix: None,
            plain: plain.into(),
            plain_fix: None,
            dev: self.dev,
            rank: Rank::default(),
            step: None,
        });
    }

    /// A ✘ line, with why it matters in a plain sentence. The fix is shown and collected
    /// for the fixes.
    pub fn bad<'w>(
        &mut self,
        text: impl Into<String>,
        plain: impl Into<String>,
        why: impl Into<Why<'w>>,
        fix: Option<R::Fix>,
    ) {
        let why = why.into();
        let text = text.into();
        let plain = plain.into();
        let hint = fix.map(|f| self.hint(f));
        let plain_fix = fix.and_then(|f| self.here.plain_hint(f)).map(str::to_owned);
        if let Some(f) = fix {
            self.why
                .entry(f)
                .or_default()
                .push((text.clone(), plain.clone(), self.dev));
        }
        self.problems += 1;
        let step = fix.and_then(|f| self.here.step(f));
        self.ui.event(Event::Check {
            mark: Mark::Bad,
            text,
            why: Some(why.text.into()),
            plain_why: why.plain.map(str::to_owned),
            fix: hint,
            plain,
            plain_fix,
            dev: self.dev,
            rank: why.rank,
            step,
        });
    }

    /// Something you may set up or not: not a problem, and not fixed by the fixes, but it
    /// says what sets it up (the window shows that as a button).
    pub fn optional<'w>(
        &self,
        text: impl Into<String>,
        plain: &str,
        why: impl Into<Why<'w>>,
        fix: R::Fix,
    ) {
        let why = why.into();
        self.ui.event(Event::Check {
            mark: Mark::Info,
            text: text.into(),
            why: Some(why.text.into()),
            plain_why: why.plain.map(str::to_owned),
            fix: Some(self.hint(fix)),
            plain: plain.into(),
            plain_fix: self.here.plain_hint(fix).map(str::to_owned),
            dev: self.dev,
            rank: Rank::default(),
            step: None,
        });
    }

    /// ok if nothing's missing, else one ✘ line, with why it matters.
    pub fn missing<'w>(
        &mut self,
        what: &str,
        plain_ok: &str,
        plain_bad: &str,
        why: impl Into<Why<'w>>,
        fix: R::Fix,
        items: &[String],
    ) {
        if items.is_empty() {
            self.ok(what, plain_ok);
        } else {
            self.bad(
                format!("{what}: missing {}", items.join(" ")),
                plain_bad,
                why,
                Some(fix),
            );
        }
    }

    /// What fixes it, as the ✘ line shows it.
    pub fn hint(&self, fix: R::Fix) -> String {
        self.here.hint(self.paths, fix)
    }

    pub fn has(&self, fix: R::Fix) -> bool {
        self.why.contains_key(&fix)
    }
}

// --- The fixes -------------------------------------------------------------------------

/// The fixes as they're offered, each its own step, and how each one went.
pub struct Fixes<'a, R: Remedies> {
    pub f: &'a Found<'a, R>,
    pub s: &'a Style,
    pub results: Vec<(String, Outcome, u64)>,
    /// The next step's place in the plan (its id: the window lights up that row).
    pub next: usize,
}

impl<R: Remedies> Fixes<'_, R> {
    pub fn text(&self, t: impl Into<String>) {
        self.f.ui.event(Event::Text(t.into()));
    }

    fn next_id(&mut self) -> String {
        self.next += 1;
        (self.next - 1).to_string()
    }

    /// The ✘ lines a fix fixes. The window gets them with the step's question in plain
    /// words, which it asks in their place.
    pub fn why(&self, fix: R::Fix) {
        let found = self.f.why.get(&fix).cloned().unwrap_or_default();
        let lines: Vec<String> = found.iter().map(|(text, _, _)| text.clone()).collect();
        if self.f.ui.captures_output() {
            self.f.ui.event(Event::Fixing(self.f.here.fixing(
                fix,
                &found,
                self.f.hint(fix),
            )));
            return;
        }
        if lines.is_empty() {
            return;
        }
        let s = self.s;
        let mut out = vec![format!("    {}This fixes:{}", s.dim, s.n)];
        out.extend(lines.iter().map(|l| format!("      {}✘{} {l}", s.err, s.n)));
        self.text(out.join("\n"));
    }

    /// One fix as its own step: shows what it would change, then asks (`default`: what
    /// Enter means). No skips it.
    pub fn step(
        &mut self,
        title: &str,
        question: &str,
        yes: &'static str,
        default: bool,
        preview: impl FnOnce(&Self),
        run: impl FnOnce(&Self) -> Result<(), String>,
    ) -> bool {
        let ui = self.f.ui;
        let id = self.next_id();
        ui.event(Event::Begin {
            id: id.clone(),
            label: title.into(),
            plain: self.f.here.step_name(title).plain,
        });
        let start = Instant::now();
        preview(self);
        let yes = ui.ask(Question::YesNo {
            text: question.into(),
            yes,
            no: "Skip",
            default,
        }) == Answer::Yes;
        let outcome = if !yes {
            Outcome::Skipped("you chose not to".into())
        } else {
            match run(self) {
                Ok(()) => Outcome::Done,
                Err(why) => Outcome::Failed(why),
            }
        };
        let done = outcome == Outcome::Done;
        ui.event(Event::End {
            id: id.clone(),
            outcome: outcome.clone(),
        });
        self.results
            .push((title.into(), outcome, start.elapsed().as_secs()));
        done
    }

    /// A fix that needs a terminal (a browser sign-in, or sudo's password), in the window:
    /// skipped, saying where to do it instead. True if it was.
    pub fn terminal_only(&mut self, fix: R::Fix, title: &str, instead: &str) -> bool {
        let ui = self.f.ui;
        if !ui.captures_output() {
            return false;
        }
        let id = self.next_id();
        ui.event(Event::Begin {
            id: id.clone(),
            label: title.into(),
            plain: self.f.here.step_name(title).plain,
        });
        self.why(fix);
        let outcome = Outcome::Skipped(format!("it needs a terminal: {instead}"));
        ui.event(Event::End {
            id: id.clone(),
            outcome: outcome.clone(),
        });
        self.results.push((title.into(), outcome, 0));
        true
    }

    pub fn run_command(&self, c: Command) -> Result<(), String> {
        match ui::run(self.f.ui, c) {
            Ok(st) if st.success() => Ok(()),
            Ok(st) => Err(format!("exit code {}", st.code().unwrap_or(1))),
            Err(e) => Err(e.to_string()),
        }
    }

    pub fn warn(&self, text: impl Into<String>) {
        self.f.ui.event(Event::Warn(text.into()));
    }
}

pub const PUSH_STEP: &str = "Save to GitHub";

/// Saving to GitHub, as a step of the Fix page: after every step a system has of its own.
pub fn push_step() -> FixStep {
    FixStep {
        key: "push",
        order: u8::MAX,
        name: StepName::new(PUSH_STEP),
        yours: false,
    }
}

/// The steps the Fix page runs for these problems' steps, in its order, once each: after the
/// snapshots are refreshed it saves to GitHub too.
pub fn fix_plan<'a>(steps: impl IntoIterator<Item = &'a FixStep>) -> Vec<FixStep> {
    let mut plan: Vec<FixStep> = Vec::new();
    for s in steps {
        if !plan.iter().any(|p| p.key == s.key) {
            plan.push(s.clone());
        }
    }
    if plan.iter().any(|p| p.key == "save") && !plan.iter().any(|p| p.key == "push") {
        plan.push(push_step());
    }
    plan.sort_by_key(|p| p.order);
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::Recorder;
    use std::path::PathBuf;

    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    enum Fix {
        A,
        B,
        Save,
    }

    /// A system of its own, with a step for each fix.
    struct Here;

    impl Remedies for Here {
        type Fix = Fix;

        fn hint(&self, _: &Paths, fix: Fix) -> String {
            format!("fix {fix:?}")
        }

        fn plain_hint(&self, _: Fix) -> Option<&'static str> {
            None
        }

        fn step(&self, fix: Fix) -> Option<FixStep> {
            let (key, order) = match fix {
                Fix::A => ("a", 0),
                Fix::B => ("b", 1),
                Fix::Save => ("save", 2),
            };
            Some(FixStep {
                key,
                order,
                name: self.step_name(key),
                yours: false,
            })
        }

        fn step_name(&self, title: &str) -> StepName {
            StepName::new(title)
        }

        fn fixing(&self, _: Fix, found: &[(String, String, bool)], hint: String) -> Fixing {
            Fixing {
                ask: String::new(),
                does: String::new(),
                busy: String::new(),
                plain_ask: String::new(),
                plain_does: String::new(),
                plain_busy: String::new(),
                fixes: found.iter().map(|(text, _, _)| text.clone()).collect(),
                plain_fixes: Vec::new(),
                dev_fixes: 0,
                yours: None,
                hint,
            }
        }
    }

    #[test]
    fn a_problem_is_counted_and_kept_for_its_fix() {
        let paths = Paths {
            home: PathBuf::from("/h"),
            dotfiles: PathBuf::from("/h/dotfiles"),
            vault: PathBuf::from("/h/vault"),
        };
        let ui = Recorder::default();
        let mut f = Found {
            paths: &paths,
            ui: &ui,
            problems: 0,
            why: BTreeMap::new(),
            dev: false,
            here: Here,
        };
        f.bad("x is off", "X is off", "It matters.", Some(Fix::A));
        f.bad("x is off", "X is off", "It matters.", Some(Fix::A));
        f.ok("y is on", "Y is on");
        assert_eq!(f.problems, 2);
        assert_eq!(f.why[&Fix::A].len(), 2);
        assert!(f.has(Fix::A) && !f.has(Fix::B));
    }

    #[test]
    fn saving_to_github_comes_last_and_once() {
        fn keys(plan: &[FixStep]) -> Vec<&'static str> {
            plan.iter().map(|s| s.key).collect()
        }
        let [a, save] = [Fix::A, Fix::Save].map(|f| Here.step(f).unwrap());
        let push = push_step();
        assert_eq!(keys(&fix_plan([&save, &a])), ["a", "save", "push"]);
        assert_eq!(keys(&fix_plan([&push, &save, &a])), ["a", "save", "push"]);
        assert_eq!(keys(&fix_plan([&a])), ["a"]);
    }
}
