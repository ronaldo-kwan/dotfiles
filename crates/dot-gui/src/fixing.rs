//! The health check's fixes one step to a screen (Health's "Fix All"): a bar with a
//! segment for each step, then the step's question in plain words, what it does and the
//! problems it fixes, what it would change folded away, and Skip or its own button; a
//! spinner while it runs. At the end: how many problems it fixed, and what's left for you,
//! each with its button.

use crate::native::{mono, preview_group, said};
use crate::{Ui, health, words};
use adw::prelude::*;
use dot_core::check::NEEDS_TERMINAL;
use dot_core::ui::{Answer, Fixing, Outcome, Preview};
use gtk::glib;
use std::cell::RefCell;
use std::rc::Rc;

/// A step that ended, for the end page.
struct Ended {
    title: String,
    fixing: Option<Fixing>,
    outcome: Outcome,
}

/// The step on screen.
struct Current {
    id: String,
    title: String,
    fixing: Option<Fixing>,
    /// A step the window can't do: it ends straight away, saying where to do it.
    terminal: bool,
    /// What it would change (the check's preview), under "Show What It Does".
    shows: gtk::Box,
    more: gtk::Expander,
    /// Its own question was answered: what's asked now is the command's own (dot apps'
    /// checklist, say).
    answered: bool,
}

pub(crate) struct Steps {
    ui: Rc<Ui>,
    /// The bar, "Step 2 of 5" and the step: while it runs.
    pub(crate) top: gtk::Box,
    bar: gtk::Box,
    segments: RefCell<Vec<(String, gtk::Box)>>,
    count: gtk::Label,
    stage: gtk::Box,
    /// The command's own questions, under the spinner.
    asks: gtk::Box,
    current: RefCell<Option<Current>>,
    ended: RefCell<Vec<Ended>>,
    /// What's left for you, and every step: at the end.
    pub(crate) end: gtk::Box,
    left: adw::PreferencesGroup,
}

impl Steps {
    pub(crate) fn new(ui: &Rc<Ui>) -> Rc<Steps> {
        let bar = gtk::Box::builder()
            .spacing(4)
            .homogeneous(true)
            .visible(false)
            .build();
        let count = gtk::Label::builder()
            .css_classes(["caption-heading", "dim-label"])
            .visible(false)
            .build();
        let stage = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(18)
            .build();
        let top = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .build();
        top.append(&bar);
        top.append(&count);
        top.append(&stage);
        let left = adw::PreferencesGroup::builder().visible(false).build();
        let end = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(24)
            .visible(false)
            .build();
        end.append(&left);
        let s = Rc::new(Steps {
            ui: ui.clone(),
            top,
            bar,
            segments: RefCell::default(),
            count,
            stage,
            asks: gtk::Box::new(gtk::Orientation::Vertical, 18),
            current: RefCell::default(),
            ended: RefCell::default(),
            end,
            left,
        });
        s.busy("Checking this computer…");
        s
    }

    /// A segment for each step the window does (not the ones that need a terminal).
    pub(crate) fn plan(&self, titles: &[String]) {
        for title in titles
            .iter()
            .filter(|t| !NEEDS_TERMINAL.contains(&t.as_str()))
        {
            let segment = gtk::Box::builder().css_classes(["fix-segment"]).build();
            self.bar.append(&segment);
            self.segments
                .borrow_mut()
                .push((title.clone(), segment.clone()));
        }
        let any = !self.segments.borrow().is_empty();
        self.bar.set_visible(any);
        self.count.set_visible(any);
        self.busy("");
    }

    pub(crate) fn begin(&self, id: &str, title: &str) {
        let terminal = NEEDS_TERMINAL.contains(&title);
        let shows = gtk::Box::new(gtk::Orientation::Vertical, 12);
        let more = gtk::Expander::builder()
            .label("Show What It Does")
            .child(&shows)
            .visible(false)
            .build();
        *self.current.borrow_mut() = Some(Current {
            id: id.to_owned(),
            title: title.to_owned(),
            fixing: None,
            terminal,
            shows,
            more,
            answered: false,
        });
        if terminal {
            return;
        }
        let segments = self.segments.borrow();
        let done = self.ended.borrow().len();
        if let Some(i) = segments
            .iter()
            .position(|(t, s)| t == title && !s.has_css_class("done") && !s.has_css_class("skip"))
        {
            segments[i].1.add_css_class("now");
            self.count
                .set_label(&format!("Step {} of {}", i + 1, segments.len()));
        } else if done == 0 {
            self.count.set_visible(false);
        }
        clear(&self.stage);
        self.stage.append(
            &gtk::Label::builder()
                .label(said(title))
                .wrap(true)
                .justify(gtk::Justification::Center)
                .css_classes(["heading", "dim-label"])
                .build(),
        );
    }

    /// The step's question in plain words, what it does, and what it fixes.
    pub(crate) fn fixing(&self, f: Fixing) {
        let mut current = self.current.borrow_mut();
        let Some(c) = current.as_mut() else {
            return;
        };
        if !c.terminal {
            self.stage.append(
                &gtk::Label::builder()
                    .label(&f.ask)
                    .wrap(true)
                    .justify(gtk::Justification::Center)
                    .css_classes(["title-1"])
                    .build(),
            );
            self.stage.append(
                &gtk::Label::builder()
                    .label(said(&f.does))
                    .wrap(true)
                    .justify(gtk::Justification::Center)
                    .css_classes(["dim-label"])
                    .build(),
            );
            if !f.fixes.is_empty() {
                let group = adw::PreferencesGroup::builder()
                    .title("What This Fixes")
                    .margin_top(6)
                    .build();
                // A few, and the rest folded: the buttons stay in view.
                for line in f.fixes.iter().take(SHOWN) {
                    group.add(&problem_row(line));
                }
                if f.fixes.len() > SHOWN {
                    let more = adw::ExpanderRow::builder()
                        .title(format!("{} More", f.fixes.len() - SHOWN))
                        .build();
                    for line in &f.fixes[SHOWN..] {
                        more.add_row(&problem_row(line));
                    }
                    group.add(&more);
                }
                self.stage.append(&group);
            }
        }
        c.fixing = Some(f);
    }

    /// The check's preview of what the step would change, folded away. False once the
    /// step is running (its lines go with what happened).
    pub(crate) fn text(&self, text: &str) -> bool {
        self.shows(|| mono(&dedent(text)).upcast())
    }

    pub(crate) fn preview(&self, previews: &[Preview]) -> bool {
        let mut shown = false;
        for p in previews {
            shown |= self.shows(|| preview_group(p).upcast());
        }
        shown
    }

    fn shows(&self, widget: impl FnOnce() -> gtk::Widget) -> bool {
        let current = self.current.borrow();
        let Some(c) = current.as_ref().filter(|c| !c.terminal && !c.answered) else {
            return false;
        };
        c.shows.append(&widget());
        c.more.set_visible(true);
        true
    }

    /// The step's own question is next: Skip, or its button.
    pub(crate) fn asks_step(&self) -> bool {
        self.current
            .borrow()
            .as_ref()
            .is_some_and(|c| !c.terminal && !c.answered)
    }

    /// Skip or the step's button, under its question. Yes shows the spinner with what it's
    /// doing.
    pub(crate) fn ask_step(
        self: &Rc<Self>,
        yes: &str,
        default: bool,
        send: impl Fn(Answer) + 'static,
    ) {
        let skip = gtk::Button::builder()
            .label("Skip")
            .css_classes(["pill"])
            .build();
        let go = gtk::Button::builder()
            .label(yes)
            .css_classes(["pill", "suggested-action"])
            .build();
        let buttons = gtk::Box::builder()
            .spacing(12)
            .halign(gtk::Align::Center)
            .margin_top(6)
            .build();
        buttons.append(&skip);
        buttons.append(&go);
        self.stage.append(&buttons);
        // What it would change, under the buttons: opened, it doesn't push them away.
        if let Some(c) = self.current.borrow().as_ref() {
            self.stage.append(&c.more);
        }
        let send = Rc::new(send);
        for (button, yes) in [(&go, true), (&skip, false)] {
            let steps = Rc::downgrade(self);
            let send = send.clone();
            button.connect_clicked(move |_| {
                let Some(steps) = steps.upgrade() else {
                    return;
                };
                let busy = {
                    let mut current = steps.current.borrow_mut();
                    let Some(c) = current.as_mut() else {
                        return;
                    };
                    c.answered = true;
                    c.fixing
                        .as_ref()
                        .map(|f| f.busy.clone())
                        .unwrap_or_default()
                };
                steps.busy(if yes { &busy } else { "" });
                send(if yes { Answer::Yes } else { Answer::No });
            });
        }
        if default {
            go.grab_focus();
        } else {
            skip.grab_focus();
        }
    }

    /// Where the command's own questions go while a step runs.
    pub(crate) fn question_slot(&self) -> gtk::Box {
        if self.asks.parent().is_none() {
            self.stage.append(&self.asks);
        }
        self.asks.clone()
    }

    pub(crate) fn end(&self, id: &str, outcome: &Outcome) {
        let Some(c) = self.current.borrow_mut().take_if(|c| c.id == id) else {
            return;
        };
        if !c.terminal {
            if let Some((_, segment)) = self
                .segments
                .borrow()
                .iter()
                .find(|(t, s)| *t == c.title && s.has_css_class("now"))
            {
                segment.remove_css_class("now");
                segment.add_css_class(match outcome {
                    Outcome::Done => "done",
                    Outcome::Skipped(_) => "skip",
                    Outcome::Failed(_) => "fail",
                });
            }
            self.busy("");
        }
        self.ended.borrow_mut().push(Ended {
            title: c.title,
            fixing: c.fixing,
            outcome: outcome.clone(),
        });
    }

    /// The page between steps, or while one runs: a spinner, and what it's doing.
    fn busy(&self, what: &str) {
        clear(&self.stage);
        let spinner = adw::Spinner::builder()
            .width_request(48)
            .height_request(48)
            .halign(gtk::Align::Center)
            .margin_top(48)
            .build();
        self.stage.append(&spinner);
        if !what.is_empty() {
            self.stage.append(
                &gtk::Label::builder()
                    .label(what)
                    .wrap(true)
                    .justify(gtk::Justification::Center)
                    .css_classes(["title-3"])
                    .build(),
            );
        }
        clear(&self.asks);
        self.stage.append(&self.asks);
    }

    /// The end: the bar and the step go, what's left for you comes. How it ended, for the
    /// top of the page: None when no step ran.
    pub(crate) fn finish(&self, problems: usize) -> Option<(String, String)> {
        self.top.set_visible(false);
        self.end.set_visible(true);
        let ended = self.ended.borrow();
        if ended.is_empty() {
            return None;
        }
        let fixed: usize = ended
            .iter()
            .filter(|e| e.outcome == Outcome::Done)
            .filter_map(|e| e.fixing.as_ref())
            .filter(|f| f.yours.is_none())
            .map(|f| f.fixes.len())
            .sum();
        let fixed = fixed.min(problems);
        let mut left = 0;
        for e in ended.iter() {
            let yours = e.fixing.as_ref().and_then(|f| f.yours.clone());
            let why = match &e.outcome {
                Outcome::Done => match yours {
                    Some(yours) => yours,
                    None => continue,
                },
                Outcome::Skipped(why) if why == "you chose not to" => "You skipped it.".into(),
                Outcome::Skipped(why) => said(why),
                Outcome::Failed(why) => format!("It didn't work: {why}"),
            };
            self.left.add(&self.left_row(e, &why));
            left += 1;
        }
        if left > 0 {
            let s = if left == 1 { " Is" } else { "s Are" };
            self.left
                .set_title(&format!("{left} Thing{s} Left for You"));
            self.left.set_visible(true);
        }
        Some(if left == 0 && fixed == problems {
            ("All Fixed".into(), "Check again to make sure.".into())
        } else {
            (
                format!("{fixed} of {problems} Fixed"),
                if left > 0 {
                    "What's left is below, each with its button.".into()
                } else {
                    "Check again to see what's left.".into()
                },
            )
        })
    }

    /// A step that's still yours: what it's about, why it's left, and its button.
    fn left_row(&self, e: &Ended, why: &str) -> adw::ActionRow {
        let fixes = e.fixing.as_ref().map(|f| f.fixes.as_slice()).unwrap_or(&[]);
        let title = match fixes {
            [one] => said(&words::split(one).0),
            _ => said(&e.title),
        };
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&title))
            .title_lines(0)
            .subtitle(glib::markup_escape_text(why))
            .subtitle_lines(0)
            .build();
        let icon = gtk::Image::from_icon_name("dialog-warning-symbolic");
        icon.add_css_class("warning");
        row.add_prefix(&icon);
        let button = e.fixing.as_ref().and_then(|f| health::fix_button(&f.hint));
        if let Some((label, command)) = button {
            let b = gtk::Button::builder()
                .label(label)
                .valign(gtk::Align::Center)
                .build();
            b.connect_clicked(glib::clone!(
                #[weak(rename_to = ui)]
                self.ui,
                move |_| ui.start(command)
            ));
            row.add_suffix(&b);
        }
        row
    }
}

/// How many of the problems a step fixes it shows before "N More".
const SHOWN: usize = 4;

/// A problem the step fixes, as the check said it; a long list it names goes under it, in
/// two lines at most (Health has all of it).
fn problem_row(line: &str) -> adw::ActionRow {
    let (title, list) = words::split(line);
    let row = adw::ActionRow::builder()
        .title(glib::markup_escape_text(&said(&title)))
        .title_lines(0)
        .subtitle(glib::markup_escape_text(&list.unwrap_or_default()))
        .subtitle_lines(2)
        .build();
    let icon = gtk::Image::from_icon_name("dialog-warning-symbolic");
    icon.add_css_class("warning");
    row.add_prefix(&icon);
    row
}

/// The terminal's indent taken off: the lines as far left as they go.
fn dedent(text: &str) -> String {
    let text = text.trim_end();
    let indent = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    text.lines()
        .map(|l| l.get(indent..).unwrap_or(l.trim_start()))
        .collect::<Vec<_>>()
        .join("\n")
}

fn clear(b: &gtk::Box) {
    while let Some(child) = b.first_child() {
        b.remove(&child);
    }
}

#[cfg(test)]
mod tests {
    use super::dedent;

    #[test]
    fn previews_lose_the_terminals_indent() {
        assert_eq!(dedent("    a:\n      b\n\n    c\n"), "a:\n  b\n\nc");
        assert_eq!(dedent("x"), "x");
    }
}
