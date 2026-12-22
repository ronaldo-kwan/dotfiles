//! The window's own pages for the commands that are Rust (push, pull, install, apps,
//! upgrade, the apps' update sources, and the health check's fixes): how it ended at the top once it has, the check's findings by section,
//! a list of steps with spinners and ticks, what a save would commit with its message to
//! change, the questions in the page (each with buttons that say what they do), what
//! happened, and the commands' own output under Details. The command runs on a thread of
//! its own and sends its events here, and a question waits there until a button answers it.

use crate::health::{Check, RowText, quiet_title, row_text_for};
use crate::live_progress::{Cmd, LiveProgress};
use crate::mode::Mode;
use crate::{Ui, fixing, saving, words};
use adw::prelude::*;
use dot_core::git;
use dot_core::pull::{self, Pulled};
use dot_core::root::Root;
use dot_core::style::Style;
use dot_core::ui::{self as core_ui, Answer, CheckItem, Event, Mark, Outcome, Preview, Question};
use dot_core::{apps, check, install, push, upgrade};
use gtk::glib;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc;

#[derive(Clone)]
pub enum Kind {
    Push,
    Pull,
    Install,
    /// dot apps: everything still to do, as a checklist, or, from the Apps page, just this
    /// ("app:steam", "pkg:vlc", "nvidia"), without asking.
    Apps(Option<String>),
    Upgrade,
    /// Only the apps' update sources switched back on (dot upgrade --sources-only): the
    /// Health page's button after an Ubuntu upgrade.
    Sources,
    /// The health check's fixes, asking before each (dot check --fix): Health's "Fix N…".
    Fix,
}

impl Kind {
    /// The command's name: "push", "check".
    fn name(&self) -> &'static str {
        match self {
            Kind::Push => "push",
            Kind::Pull => "pull",
            Kind::Install => "install",
            Kind::Apps(_) => "apps",
            Kind::Upgrade | Kind::Sources => "upgrade",
            Kind::Fix => "check",
        }
    }
}

enum Msg {
    Event(Event),
    Ask(Question, mpsc::Sender<Answer>),
    Finished(Finished),
}

enum Finished {
    Push(u8),
    Pull(Pulled),
    Install(u8),
    Apps(u8),
    Upgrade(u8),
    Check(u8),
}

/// The command's side: sends each event to the window, and waits for answers.
struct Sender(async_channel::Sender<Msg>);

impl core_ui::Ui for Sender {
    fn event(&self, event: Event) {
        let _ = self.0.send_blocking(Msg::Event(event));
    }

    fn ask(&self, question: Question) -> Answer {
        let (tx, rx) = mpsc::channel();
        if self.0.send_blocking(Msg::Ask(question, tx)).is_err() {
            return Answer::Cancel;
        }
        rx.recv().unwrap_or(Answer::Cancel)
    }

    fn captures_output(&self) -> bool {
        true
    }
}

struct Page {
    ui: Rc<Ui>,
    kind: Kind,
    /// The mode it opened with: an open page keeps it (the next one opened has the new one).
    mode: Mode,
    /// How it ended (hidden until it has).
    result: gtk::Box,
    scroll: gtk::ScrolledWindow,
    /// The check's findings that need attention.
    problems: Cell<usize>,
    /// Steps that ended, and how many of them were done (the check's fixes, say).
    ended: Cell<(usize, usize)>,
    /// The short lines Plain has shown for messages whose text went to Details, so the
    /// same line isn't said twice on a page.
    shorts: RefCell<Vec<String>>,
    /// A question's Cancel was pressed: the command stopped without changing anything.
    cancelled: Cell<bool>,
    /// The check's findings: a group for each of its sections, the latest last.
    sections: gtk::Box,
    section: RefCell<Option<adw::PreferencesGroup>>,
    /// The section being listed: its title (its group is made with its first shown row),
    /// and how many problems Plain left out of it.
    section_title: RefCell<String>,
    hidden: Cell<usize>,
    page: adw::NavigationPage,
    spinner: adw::Spinner,
    steps: adw::PreferencesGroup,
    rows: RefCell<HashMap<String, (adw::ActionRow, adw::Spinner)>>,
    messages: adw::PreferencesGroup,
    log: gtk::TextBuffer,
    log_view: gtk::TextView,
    /// Where the preview, the question and the buttons at the end go.
    slot: gtk::Box,
    /// The health check's fixes: one step to a screen.
    fix: Option<Rc<fixing::Steps>>,
    /// Save to GitHub: one summary, the message and buttons in a bar under it.
    saving: Option<Rc<saving::Saving>>,
    /// Get Changes, the setup commands and the upgrade's: live progress.
    first: Option<Rc<LiveProgress>>,
}

impl Ui {
    /// Opens a page for push or pull, and starts it.
    pub(crate) fn start_native(self: &Rc<Self>, kind: Kind) {
        let p = Page::new(self, &kind);
        self.nav.push(&p.page);
        self.split.set_show_content(true);
        self.running.set(true);
        let (tx, rx) = async_channel::unbounded();
        let paths = self.paths.clone();
        std::thread::spawn(move || {
            let ui = Sender(tx.clone());
            let finished = match kind {
                Kind::Push => Finished::Push(push::run(
                    &paths,
                    &ui,
                    &push::Options {
                        snapshot: true,
                        ..push::Options::default()
                    },
                )),
                Kind::Pull => Finished::Pull(pull::run(&paths, &ui)),
                // The window's button was the go-ahead: no "Continue?" here.
                Kind::Install => Finished::Install(install::run(
                    &paths,
                    &ui,
                    &install::Options {
                        yes: true,
                        ..install::Options::default()
                    },
                )),
                // Asks with a checklist first, and root work goes through pkexec (one password).
                Kind::Apps(only) => Finished::Apps(apps::run(
                    &paths,
                    &ui,
                    &Root::new(false),
                    &apps::Options {
                        only,
                        ..apps::Options::default()
                    },
                )),
                Kind::Upgrade => Finished::Upgrade(upgrade::run(
                    &paths,
                    &ui,
                    &Root::new(false),
                    &upgrade::Options::default(),
                )),
                // The button was the go-ahead.
                Kind::Sources => Finished::Upgrade(upgrade::run(
                    &paths,
                    &ui,
                    &Root::new(false),
                    &upgrade::Options {
                        yes: true,
                        sources_only: true,
                        ..upgrade::Options::default()
                    },
                )),
                // Asks before each fix (with buttons).
                Kind::Fix => Finished::Check(check::run(
                    &paths,
                    &ui,
                    &Root::new(false),
                    &check::Options {
                        mode: check::Mode::Fix,
                        can_ask: true,
                    },
                )),
            };
            let _ = tx.send_blocking(Msg::Finished(finished));
        });
        glib::spawn_future_local(async move {
            while let Ok(msg) = rx.recv().await {
                p.handle(msg);
            }
        });
    }
}

impl Page {
    fn new(ui: &Rc<Ui>, kind: &Kind) -> Rc<Page> {
        let title = match kind {
            Kind::Apps(Some(_)) => "Installing".to_owned(),
            Kind::Sources => "Apps' Update Sources".to_owned(),
            Kind::Fix => "Fix".to_owned(),
            _ => dot_core::commands::find(kind.name()).map_or_else(
                || kind.name().to_owned(),
                |c| words::command_title(c.label, ui.mode()),
            ),
        };
        // Hidden until there are steps (dot install asks your name first, on a new computer).
        let steps = adw::PreferencesGroup::builder()
            .title("Steps")
            .visible(false)
            .build();
        let messages = adw::PreferencesGroup::builder()
            .title("What Happened")
            .visible(false)
            .build();
        let slot = gtk::Box::new(gtk::Orientation::Vertical, 18);
        let log_view = gtk::TextView::builder()
            .editable(false)
            .monospace(true)
            .wrap_mode(gtk::WrapMode::WordChar)
            .top_margin(8)
            .bottom_margin(8)
            .left_margin(8)
            .right_margin(8)
            .build();
        let details = gtk::Expander::builder()
            .label("Details")
            .child(
                &gtk::Frame::builder()
                    .child(
                        &gtk::ScrolledWindow::builder()
                            .min_content_height(160)
                            .max_content_height(320)
                            .propagate_natural_height(true)
                            .child(&log_view)
                            .build(),
                    )
                    .build(),
            )
            .build();
        let body = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(24)
            .margin_top(24)
            .margin_bottom(24)
            .margin_start(12)
            .margin_end(12)
            .build();
        let result = gtk::Box::builder()
            .spacing(18)
            .margin_start(12)
            .margin_end(12)
            .visible(false)
            .build();
        let sections = gtk::Box::new(gtk::Orientation::Vertical, 24);
        body.append(&result);
        let fix = matches!(kind, Kind::Fix).then(|| fixing::Steps::new(ui));
        // The mode it opens with, for the page and the save's summary alike.
        let mode = ui.mode();
        let saving = matches!(kind, Kind::Push).then(|| saving::Saving::new(ui, mode));
        let first = Cmd::of(kind).map(|cmd| LiveProgress::new(ui, kind, cmd, mode));
        if let Some(first) = &first {
            // While it runs, the step it's on, big, and at the end, how it ended and every step
            // with what it did (the page's own list of steps isn't shown).
            body.append(&first.top);
            // Only a question that isn't the page's own (your name and email) goes here.
            slot.set_visible(false);
            body.append(&slot);
            body.append(&messages);
        } else if let Some(saving) = &saving {
            // The summary, the progress and how it ended are the save's own. Asking
            // GitHub and the snapshots are a line in it, not steps.
            body.append(&saving.top);
            body.append(&slot);
            body.append(&messages);
        } else if let Some(fix) = &fix {
            // One step to a screen, then what's left and every step. The check's findings
            // are on Health already, so they're folded away here.
            steps.set_title("Every Step");
            fix.end.append(&steps);
            body.append(&fix.top);
            body.append(&fix.end);
            body.append(&slot);
            body.append(&messages);
            body.append(
                &gtk::Expander::builder()
                    .label("What the Check Found")
                    .child(&sections)
                    .build(),
            );
        } else {
            body.append(&sections);
            body.append(&steps);
            body.append(&slot);
            body.append(&messages);
        }
        body.append(&details);
        let clamp = adw::Clamp::builder().maximum_size(720).child(&body).build();
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&clamp)
            .vexpand(true)
            .build();
        let spinner = adw::Spinner::new();
        let header = adw::HeaderBar::new();
        header.pack_end(&spinner);
        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.set_content(Some(&scroll));
        if let Some(saving) = &saving {
            view.add_bottom_bar(&saving.bar);
            view.set_bottom_bar_style(adw::ToolbarStyle::RaisedBorder);
        }
        if let Some(first) = &first {
            view.add_bottom_bar(&first.bar);
            view.set_bottom_bar_style(adw::ToolbarStyle::RaisedBorder);
        }
        let page = adw::NavigationPage::builder()
            .title(&title)
            .child(&view)
            .can_pop(false)
            .build();
        Rc::new(Page {
            ui: ui.clone(),
            kind: kind.clone(),
            mode,
            result,
            scroll,
            problems: Cell::new(0),
            ended: Cell::new((0, 0)),
            shorts: RefCell::default(),
            cancelled: Cell::new(false),
            sections,
            section: RefCell::default(),
            section_title: RefCell::default(),
            hidden: Cell::new(0),
            page,
            spinner,
            steps,
            rows: RefCell::default(),
            messages,
            log: log_view.buffer(),
            log_view,
            slot,
            fix,
            saving,
            first,
        })
    }

    fn handle(self: &Rc<Self>, msg: Msg) {
        match msg {
            Msg::Event(e) => self.event(e),
            Msg::Ask(q, reply) => self.ask(q, reply),
            Msg::Finished(f) => {
                self.end_section();
                self.finished(f)
            }
        }
    }

    fn event(&self, e: Event) {
        if let Some(s) = &self.saving {
            match &e {
                Event::Begin { id, .. } if s.begin(id) => return,
                Event::End { id, outcome } if s.end(id, outcome) => return,
                Event::Preview(p) => {
                    s.preview(p);
                    return;
                }
                Event::Done(m) if s.done(m) => return,
                // Cancelled: the end says so.
                Event::Text(t) if t == "Nothing was saved." => return,
                _ => {}
            }
        }
        if let Some(f) = &self.first {
            match &e {
                Event::Plan(names) => f.plan(names),
                Event::Begin { id, label, plain } => f.begin(id, label, plain.as_deref()),
                Event::End { id, outcome } => f.end_step(id, outcome),
                // Still under Details too.
                Event::Line(l) => f.line(l),
                Event::Changed(c) => f.changed(c),
                Event::Text(t) if f.text(t) => return,
                Event::Done(_) if f.done_message() => return,
                Event::Header { lines, .. } => f.header(lines),
                Event::Error(m) => f.error(m),
                _ => {}
            }
        }
        if let Some(fix) = &self.fix {
            match &e {
                Event::Plan(titles) => fix.plan(titles),
                Event::Begin { id, label, plain } => fix.begin(id, label, plain.as_deref()),
                Event::End { id, outcome } => fix.end(id, outcome),
                Event::Text(t) if fix.text(t) => return,
                Event::Preview(p) if fix.preview(p) => return,
                _ => {}
            }
        }
        match e {
            Event::Fixing(f) => {
                if let Some(fix) = &self.fix {
                    fix.fixing(f);
                }
            }
            // All the steps, before they run: dimmed until their turn.
            Event::Plan(steps) => {
                self.steps.set_visible(true);
                for (i, name) in steps.iter().enumerate() {
                    let row = adw::ActionRow::builder()
                        .title(glib::markup_escape_text(&said(
                            name.shown(self.mode == Mode::Plain),
                            self.mode,
                        )))
                        .css_classes(["dim-label"])
                        .build();
                    let spinner = adw::Spinner::builder().visible(false).build();
                    row.add_prefix(&spinner);
                    self.steps.add(&row);
                    self.rows.borrow_mut().insert(i.to_string(), (row, spinner));
                }
            }
            Event::Begin { id, label, plain } => {
                self.steps.set_visible(true);
                if let Some((row, spinner)) = self.rows.borrow().get(&id) {
                    row.remove_css_class("dim-label");
                    spinner.set_visible(true);
                    return;
                }
                let shown = match plain {
                    Some(p) if self.mode == Mode::Plain => p,
                    _ => label,
                };
                let row = adw::ActionRow::builder()
                    .title(glib::markup_escape_text(&said(&shown, self.mode)))
                    .build();
                let spinner = adw::Spinner::new();
                row.add_prefix(&spinner);
                self.steps.add(&row);
                self.rows.borrow_mut().insert(id, (row, spinner));
            }
            // The terminal's box and table: the page has its own title and steps.
            Event::Header { .. } | Event::Summary(_) | Event::Waiting(_) => {}
            Event::End { id, outcome } => {
                let (ended, done) = self.ended.get();
                let done = done + usize::from(outcome == Outcome::Done);
                self.ended.set((ended + 1, done));
                if let Some((row, spinner)) = self.rows.borrow().get(&id) {
                    let (icon, class, why) = match outcome {
                        Outcome::Done => ("object-select-symbolic", "success", None),
                        Outcome::Skipped(why) => {
                            ("action-unavailable-symbolic", "dim-label", Some(why))
                        }
                        Outcome::Failed(why) => ("dialog-error-symbolic", "error", Some(why)),
                    };
                    // The spinner goes, and the tick (or cross) takes its place.
                    row.remove(spinner);
                    let image = gtk::Image::from_icon_name(icon);
                    image.add_css_class(class);
                    row.add_prefix(&image);
                    if let Some(why) = why {
                        let kind = if class == "error" {
                            Say::Error
                        } else {
                            Say::Warn
                        };
                        let why = said(&why, self.mode);
                        let (shown, to_log) = plain_or_short(kind, &why, self.mode);
                        row.set_subtitle(&glib::markup_escape_text(&shown));
                        if to_log {
                            self.event(Event::Line(why));
                        }
                    }
                }
            }
            Event::Done(m) => self.say(Say::Done, m),
            Event::Warn(m) => self.say(Say::Warn, m),
            Event::Error(m) => self.say(Say::Error, m),
            Event::Hint(m) => self.say(Say::Hint, m),
            Event::Text(t) => {
                let t = t.trim();
                if t.is_empty() {
                    return;
                }
                // Plain: text with technical words in it (a log of commits, say) goes
                // under Details, with a short line saying so.
                if self.mode == Mode::Plain && !dot_core::plain::is_plain(t) {
                    self.say(Say::Hint, t.to_owned());
                    return;
                }
                let label = gtk::Label::builder()
                    .label(said(t, self.mode))
                    .xalign(0.0)
                    .selectable(true)
                    .wrap(true)
                    .css_classes(["dim-label"])
                    .margin_top(6)
                    .margin_bottom(6)
                    .margin_start(12)
                    .margin_end(12)
                    .build();
                self.messages.add(&label);
                self.messages.set_visible(true);
            }
            // A step's own lines go with the commands' output, under Details.
            Event::Output(line) | Event::Line(line) | Event::Changed(line) => {
                let mut end = self.log.end_iter();
                self.log.insert(&mut end, &format!("{line}\n"));
                let mark = self.log.create_mark(None, &self.log.end_iter(), false);
                self.log_view.scroll_mark_onscreen(&mark);
            }
            Event::Preview(previews) => {
                for p in &previews {
                    self.slot.append(&preview_group(p, self.mode));
                }
            }
            // The check: a group for each section, a row for each thing it looked at (the
            // ones that need attention say what fixes them, and a long list goes under its title).
            Event::Section(title) => {
                self.end_section();
                *self.section_title.borrow_mut() = words::section_title(&title, self.mode);
            }
            Event::Check {
                mark,
                text,
                why,
                plain_why,
                fix,
                plain,
                plain_fix,
                dev,
                rank,
                step,
            } => {
                let (icon, class) = match mark {
                    Mark::Ok => ("object-select-symbolic", "success"),
                    Mark::Bad => ("dialog-warning-symbolic", "warning"),
                    Mark::Info => ("dialog-information-symbolic", "dim-label"),
                };
                if mark == Mark::Bad {
                    self.problems.set(self.problems.get() + 1);
                }
                // Plain leaves out the developer tools (Health says they're there).
                if !shown(self.mode, dev) {
                    if hides_problem(self.mode, dev, mark) {
                        self.hidden.set(self.hidden.get() + 1);
                    }
                    return;
                }
                let check = Check {
                    mark,
                    text,
                    why,
                    plain_why,
                    fix,
                    plain,
                    plain_fix,
                    dev,
                    rank,
                    step,
                };
                let RowText {
                    title,
                    subtitle,
                    details,
                } = row_text_for(&check, None, self.mode, true);
                let (title, subtitle) = (
                    glib::markup_escape_text(&title),
                    glib::markup_escape_text(&subtitle.join("\n")),
                );
                let image = gtk::Image::from_icon_name(icon);
                image.add_css_class(class);
                let row: gtk::Widget = if let Some(details) = details {
                    // Plain: the technical text sits under Details, so the row opens.
                    let row = adw::ExpanderRow::builder()
                        .title(title)
                        .title_lines(0)
                        .subtitle(subtitle)
                        .subtitle_lines(0)
                        .build();
                    row.add_row(
                        &adw::ActionRow::builder()
                            .title("Details")
                            .subtitle(glib::markup_escape_text(&details))
                            .subtitle_lines(0)
                            .subtitle_selectable(true)
                            .build(),
                    );
                    if mark == Mark::Info {
                        row.add_css_class("dim-label");
                    }
                    row.add_prefix(&image);
                    row.upcast()
                } else {
                    let row = adw::ActionRow::builder()
                        .title(title)
                        .title_lines(0)
                        .subtitle(subtitle)
                        .subtitle_lines(0)
                        .build();
                    if mark == Mark::Info {
                        row.add_css_class("dim-label");
                    }
                    row.add_prefix(&image);
                    row.upcast()
                };
                self.group().add(&row);
            }
        }
    }

    /// The section's group, made with its first row (a section with nothing to show has
    /// no title standing alone).
    fn group(&self) -> adw::PreferencesGroup {
        self.section
            .borrow_mut()
            .get_or_insert_with(|| {
                let g = adw::PreferencesGroup::builder()
                    .title(glib::markup_escape_text(&self.section_title.borrow()))
                    .build();
                self.sections.append(&g);
                g
            })
            .clone()
    }

    /// The section is done: Plain says how many developer problems it left out, in a quiet
    /// row at the end.
    fn end_section(&self) {
        let n = self.hidden.replace(0);
        if n > 0 {
            self.group().add(
                &adw::ActionRow::builder()
                    .title(quiet_title(n))
                    .css_classes(["dim-label"])
                    .build(),
            );
        }
        *self.section.borrow_mut() = None;
    }

    /// A done, warning, error or hint line, as the page's mode shows it: in Plain, a text
    /// with technical words in it becomes a short line, and the text goes to Details.
    fn say(&self, kind: Say, text: String) {
        let (row, to_log) = shown_message(kind, &text, self.mode == Mode::Plain);
        if to_log {
            self.event(Event::Line(text));
        }
        // Live progress: the heading already says what went wrong, and Details is under it.
        if to_log && self.first.is_some() {
            return;
        }
        if to_log {
            let short = row.clone().unwrap_or_default();
            if is_repeat(&self.shorts.borrow(), &short) {
                return;
            }
            self.shorts.borrow_mut().push(short);
        }
        if let Some(row) = row {
            let (icon, class) = match kind {
                Say::Done => ("object-select-symbolic", "success"),
                Say::Warn => ("dialog-warning-symbolic", "warning"),
                Say::Error => ("dialog-error-symbolic", "error"),
                Say::Hint => ("dialog-information-symbolic", "dim-label"),
            };
            self.message(icon, class, &row);
        }
    }

    fn message(&self, icon: &str, class: &str, text: &str) {
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&said(text, self.mode)))
            .title_lines(0)
            .build();
        let image = gtk::Image::from_icon_name(icon);
        image.add_css_class(class);
        row.add_prefix(&image);
        self.messages.add(&row);
        self.messages.set_visible(true);
    }

    /// Asks with buttons, and answers the command's thread when one is pressed. The spinner
    /// stops while it waits for you.
    fn ask(self: &Rc<Self>, q: Question, reply: mpsc::Sender<Answer>) {
        let reply = Rc::new(RefCell::new(Some(reply)));
        self.spinner.set_visible(false);
        let before = match &self.fix {
            Some(fix) => fix.question_slot().last_child(),
            None => self.slot.last_child(),
        };
        let page = Rc::downgrade(self);
        let send = move |a: Answer| {
            if let Some(r) = reply.borrow_mut().take() {
                if let Some(page) = page.upgrade() {
                    page.spinner.set_visible(true);
                    if a == Answer::Cancel {
                        page.cancelled.set(true);
                    }
                }
                let _ = r.send(a);
            }
        };
        // Fixing: the step's own question is Skip or its button, under what it's about, and
        // what the command asks after goes under its spinner.
        let slot = match &self.fix {
            Some(fix) => {
                if let Question::YesNo { yes, default, .. } = &q
                    && fix.asks_step()
                {
                    fix.ask_step(yes, *default, send);
                    return;
                }
                fix.question_slot()
            }
            None => self.slot.clone(),
        };
        slot.set_visible(true);
        if let (Some(s), Question::Save { message }) = (&self.saving, &q) {
            s.ask(message, send);
            return;
        }
        // Live progress: the checklist and a yes-or-no fill the page, buttons in the bar.
        if let Some(f) = &self.first
            && matches!(q, Question::Checklist { .. } | Question::YesNo { .. })
        {
            let back = f.clone();
            let send = move |a: Answer| {
                back.answered();
                send(a)
            };
            match &q {
                Question::Checklist { title, items, done } => f.checklist(title, items, done, send),
                Question::YesNo {
                    text,
                    yes,
                    no,
                    default,
                } => f.yes_no(text, yes, no, *default, send),
                _ => unreachable!("matched above"),
            }
            return;
        }
        match q {
            Question::Save { message } => ask_save(&slot, &message, send),
            Question::YesNo {
                text,
                yes,
                no,
                default,
            } => ask_yes_no(&slot, &text, yes, no, default, self.mode, send),
            Question::Checklist { title, items, done } => {
                ask_checklist(&slot, &title, &items, &done, send)
            }
            Question::Identity { name, email } => {
                ask_identity(&slot, &name, &email, self.mode, send)
            }
        }
        // The question can be far down the page (under the check's findings): show it.
        let first = match before {
            Some(w) => w.next_sibling(),
            None => slot.first_child(),
        };
        if let Some(question) = first {
            self.bring_into_view(question);
        }
    }

    /// Scrolls the page to `widget`, once it has its place (after the next layout).
    fn bring_into_view(&self, widget: gtk::Widget) {
        let Some(viewport) = self.scroll.child().and_downcast::<gtk::Viewport>() else {
            return;
        };
        glib::timeout_add_local_once(std::time::Duration::from_millis(100), move || {
            viewport.scroll_to(&widget, None);
        });
    }
}

/// A yes-or-no question in the page, under what it's about (a dialog would hide that),
/// with buttons that say what each does, and the default one has the focus, so Enter
/// answers it. Once answered it goes: the step it was about says what you chose.
pub(crate) fn ask_yes_no(
    slot: &gtk::Box,
    text: &str,
    yes: &str,
    no: &str,
    default: bool,
    mode: Mode,
    send: impl Fn(Answer) + 'static,
) {
    let group = adw::PreferencesGroup::builder()
        .title(glib::markup_escape_text(&said(text, mode)))
        .build();
    let no_button = gtk::Button::builder()
        .label(no)
        .css_classes(["pill"])
        .build();
    let yes_button = gtk::Button::builder()
        .label(yes)
        .css_classes(["pill", "suggested-action"])
        .build();
    let buttons = gtk::Box::builder()
        .spacing(12)
        .halign(gtk::Align::Center)
        .build();
    buttons.append(&no_button);
    buttons.append(&yes_button);
    let question = gtk::Box::new(gtk::Orientation::Vertical, 12);
    question.append(&group);
    question.append(&buttons);
    slot.append(&question);
    // "Cancel" stops the command: nothing changed, and the page says so at the end.
    let stops = no == "Cancel";
    let send = Rc::new(move |yes: bool| {
        send(match (yes, stops) {
            (true, _) => Answer::Yes,
            (false, true) => Answer::Cancel,
            (false, false) => Answer::No,
        })
    });
    for (button, answer) in [(&yes_button, true), (&no_button, false)] {
        button.connect_clicked(glib::clone!(
            #[strong]
            send,
            #[weak]
            question,
            #[weak]
            slot,
            move |_| {
                slot.remove(&question);
                send(answer);
            }
        ));
    }
    if default {
        yes_button.grab_focus();
    } else {
        no_button.grab_focus();
    }
}

/// Save to GitHub, with the message to change. Into `slot`.
pub(crate) fn ask_save(slot: &gtk::Box, message: &str, send: impl Fn(Answer) + 'static) {
    let entry = adw::EntryRow::builder()
        .title("Commit message")
        .text(message)
        .build();
    let group = adw::PreferencesGroup::builder()
        .title("Save to GitHub?")
        .description("Commits what's above and pushes it. The notes get “Update notes”.")
        .build();
    group.add(&entry);
    let cancel = gtk::Button::builder()
        .label("Cancel")
        .css_classes(["pill"])
        .build();
    let save = gtk::Button::builder()
        .label("Save to GitHub")
        .css_classes(["pill", "suggested-action"])
        .build();
    let buttons = gtk::Box::builder()
        .spacing(12)
        .halign(gtk::Align::Center)
        .build();
    buttons.append(&cancel);
    buttons.append(&save);
    slot.append(&group);
    slot.append(&buttons);
    let send = Rc::new(send);
    let done = glib::clone!(
        #[weak]
        group,
        #[weak]
        buttons,
        move || {
            group.set_sensitive(false);
            buttons.set_visible(false);
        }
    );
    let done = Rc::new(done);
    save.connect_clicked(glib::clone!(
        #[strong]
        send,
        #[strong]
        done,
        #[weak]
        entry,
        move |_| {
            done();
            send(Answer::Save(entry.text().to_string()));
        }
    ));
    entry.connect_entry_activated(glib::clone!(
        #[weak]
        save,
        move |_| save.emit_clicked()
    ));
    cancel.connect_clicked(move |_| {
        done();
        send(Answer::Cancel);
    });
    save.grab_focus();
}

/// What to set up: a row with a tick box for each, all ticked. Start sends the ticked ones.
/// Into `slot`.
pub(crate) fn ask_checklist(
    slot: &gtk::Box,
    title: &str,
    items: &[CheckItem],
    done: &[String],
    send: impl Fn(Answer) + 'static,
) {
    let description = if done.is_empty() {
        "Untick what you don't want.".to_owned()
    } else {
        format!(
            "Untick what you don't want. Already done: {}.",
            done.join(", ")
        )
    };
    let group = adw::PreferencesGroup::builder()
        .title(glib::markup_escape_text(&words::title(title)))
        .description(glib::markup_escape_text(&description))
        .build();
    let mut boxes = Vec::new();
    for item in items {
        let check = gtk::CheckButton::builder()
            .active(true)
            .valign(gtk::Align::Center)
            .build();
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&item.label))
            .title_lines(2)
            .activatable_widget(&check)
            .build();
        row.add_prefix(&check);
        group.add(&row);
        boxes.push((item.id.clone(), check));
    }
    let cancel = gtk::Button::builder()
        .label("Cancel")
        .css_classes(["pill"])
        .build();
    let start = gtk::Button::builder()
        .label("Start")
        .css_classes(["pill", "suggested-action"])
        .build();
    let buttons = gtk::Box::builder()
        .spacing(12)
        .halign(gtk::Align::Center)
        .build();
    buttons.append(&cancel);
    buttons.append(&start);
    slot.append(&group);
    slot.append(&buttons);
    let send = Rc::new(send);
    let done_ui = Rc::new(glib::clone!(
        #[weak]
        group,
        #[weak]
        buttons,
        move || {
            group.set_sensitive(false);
            buttons.set_visible(false);
        }
    ));
    start.connect_clicked(glib::clone!(
        #[strong]
        send,
        #[strong]
        done_ui,
        move |_| {
            done_ui();
            let ticked = boxes
                .iter()
                .filter(|(_, c)| c.is_active())
                .map(|(id, _)| id.clone())
                .collect();
            send(Answer::Picked(ticked));
        }
    ));
    cancel.connect_clicked(move |_| {
        done_ui();
        send(Answer::Cancel);
    });
    start.grab_focus();
}

/// The name-and-email group's title and sentence.
pub(crate) fn identity_words(mode: Mode) -> (&'static str, &'static str) {
    match mode {
        Mode::Plain => (
            "Your Name and Email",
            "Asked once on this computer. GitHub shows them next to what you save.",
        ),
        Mode::Developer => (
            "Your Name and Email for Git Commits",
            "Asked once on this computer, then kept in ~/.config/git/user.gitconfig.",
        ),
    }
}

/// Your name and email for git commits: asked once on a computer. Into `slot`.
pub(crate) fn ask_identity(
    slot: &gtk::Box,
    name: &str,
    email: &str,
    mode: Mode,
    send: impl Fn(Answer) + 'static,
) {
    let (title, about) = identity_words(mode);
    let group = adw::PreferencesGroup::builder()
        .title(title)
        .description(about)
        .build();
    let name_row = adw::EntryRow::builder().title("Name").text(name).build();
    let email_row = adw::EntryRow::builder().title("Email").text(email).build();
    group.add(&name_row);
    group.add(&email_row);
    let skip = gtk::Button::builder()
        .label("Skip")
        .css_classes(["pill"])
        .build();
    let save = gtk::Button::builder()
        .label("Use These")
        .css_classes(["pill", "suggested-action"])
        .build();
    let buttons = gtk::Box::builder()
        .spacing(12)
        .halign(gtk::Align::Center)
        .build();
    buttons.append(&skip);
    buttons.append(&save);
    slot.append(&group);
    slot.append(&buttons);
    let send = Rc::new(send);
    let done = Rc::new(glib::clone!(
        #[weak]
        group,
        #[weak]
        buttons,
        move || {
            group.set_sensitive(false);
            buttons.set_visible(false);
        }
    ));
    save.connect_clicked(glib::clone!(
        #[strong]
        send,
        #[strong]
        done,
        #[weak]
        name_row,
        #[weak]
        email_row,
        move |_| {
            done();
            send(Answer::Identity(
                name_row.text().to_string(),
                email_row.text().to_string(),
            ));
        }
    ));
    skip.connect_clicked(move |_| {
        done();
        send(Answer::No);
    });
    save.grab_focus();
}

impl Page {
    fn finished(self: &Rc<Self>, f: Finished) {
        self.ui.running.set(false);
        self.page.set_can_pop(true);
        self.spinner.set_visible(false);
        let ok = match &f {
            Finished::Push(code)
            | Finished::Install(code)
            | Finished::Apps(code)
            | Finished::Upgrade(code)
            | Finished::Check(code) => *code == 0,
            Finished::Pull(p) => p.code == 0,
        };
        if let Some(first) = &self.first {
            let pulled = match &f {
                Finished::Pull(p) => Some(p),
                _ => None,
            };
            first.finish(ok, self.cancelled.get(), pulled);
        } else {
            self.show_result(ok);
        }
        // How it ended is at the top: go there.
        self.scroll.vadjustment().set_value(0.0);
    }

    /// How it ended, at the top of the page: an icon, a title, what it means, and for the
    /// check, a button to check again after fixes.
    fn show_result(self: &Rc<Self>, ok: bool) {
        if let Some(saving) = &self.saving
            && saving.finish(ok, self.cancelled.get())
        {
            return;
        }
        let s = |n: usize| if n == 1 { "" } else { "s" };
        let problems = self.problems.get();
        let (ended, done) = self.ended.get();
        let check = matches!(self.kind, Kind::Fix);
        // Fixing: how many of the problems it fixed, and what's left for you, below.
        let fixed = self
            .fix
            .as_ref()
            .and_then(|f| f.finish(problems, &|t| self.event(Event::Line(t.to_owned()))));
        let (icon, class, title, about): (_, _, String, Option<String>) = if self.cancelled.get() {
            (
                "action-unavailable-symbolic",
                "dim-label",
                "Cancelled".into(),
                None,
            )
        } else if check && ok {
            (
                "object-select-symbolic",
                "success",
                "All Good".into(),
                Some("Nothing on this computer needs attention.".into()),
            )
        } else if let Some((title, about)) = fixed {
            let all = title == "All Fixed";
            (
                if all {
                    "object-select-symbolic"
                } else {
                    "dialog-warning-symbolic"
                },
                if all { "success" } else { "warning" },
                title,
                Some(about),
            )
        } else if check && ended > 0 {
            (
                "dialog-warning-symbolic",
                "warning",
                format!(
                    "{done} of {ended} Fix{} Done",
                    if ended == 1 { "" } else { "es" }
                ),
                Some("Check again to see what's left.".into()),
            )
        } else if check {
            let needs = if problems == 1 { "Needs" } else { "Need" };
            (
                "dialog-warning-symbolic",
                "warning",
                format!("{problems} Thing{} {needs} Attention", s(problems)),
                Some("Each one below says what fixes it.".into()),
            )
        } else if ok {
            ("object-select-symbolic", "success", "Done".into(), None)
        } else {
            (
                "dialog-error-symbolic",
                "error",
                "Didn't Finish".into(),
                Some(
                    "What went wrong is under What Happened, and everything it printed under \
                     Details."
                        .into(),
                ),
            )
        };
        let image = gtk::Image::builder()
            .icon_name(icon)
            .pixel_size(48)
            .valign(gtk::Align::Center)
            .css_classes([class])
            .build();
        let text = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .valign(gtk::Align::Center)
            .hexpand(true)
            .build();
        text.append(
            &gtk::Label::builder()
                .label(&title)
                .xalign(0.0)
                .wrap(true)
                .css_classes(["title-2"])
                .build(),
        );
        if let Some(about) = about {
            text.append(
                &gtk::Label::builder()
                    .label(&about)
                    .xalign(0.0)
                    .wrap(true)
                    .css_classes(["dim-label"])
                    .build(),
            );
        }
        self.result.append(&image);
        self.result.append(&text);
        if check && !ok && !self.cancelled.get() {
            let again = gtk::Button::builder()
                .label("Check Again")
                .valign(gtk::Align::Center)
                .css_classes(["pill", "suggested-action"])
                .build();
            again.connect_clicked(glib::clone!(
                #[weak(rename_to = ui)]
                self.ui,
                // Back on Health, which checks again.
                move |_| {
                    ui.nav.pop();
                }
            ));
            self.result.append(&again);
            again.grab_focus();
        }
        self.result.set_visible(true);
    }
}

/// What a save would commit in one repo: its files, and for the dotfiles the lines that
/// changed (under an expander: they can be long).
pub(crate) fn preview_group(p: &Preview, mode: Mode) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title(glib::markup_escape_text(&p.name))
        .description(glib::markup_escape_text(&format!("“{}”", p.message)))
        .build();
    let mut files: Vec<String> = p.files.iter().take(12).cloned().collect();
    if p.files.len() > 12 {
        files.push(format!("… and {} more", p.files.len() - 12));
    }
    if files.is_empty() {
        files.push(
            match mode {
                Mode::Plain => "(saved here, not sent yet)",
                Mode::Developer => "(commits not on GitHub yet)",
            }
            .into(),
        );
    }
    group.add(&mono(&files.join("\n")));
    if let Some((diff, all)) = &p.diff {
        let lines = git::diff_lines(diff, 40, all, &Style::PLAIN);
        if !lines.is_empty() {
            let expander = gtk::Expander::builder()
                .label("What Changed")
                .child(&mono(&lines.join("\n")))
                .margin_top(6)
                .build();
            group.add(&expander);
        }
    }
    group
}

/// A line from dot as the window says it: a capital to start, and the commands by their
/// names here.
pub(crate) fn said(text: &str, mode: Mode) -> String {
    words::sentence(&words::commands(text, mode))
}

pub(crate) fn mono(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .selectable(true)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .css_classes(["monospace"])
        .margin_top(6)
        .build()
}

/// The kinds of message row on a command page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Say {
    Done,
    Warn,
    Error,
    Hint,
}

/// The text a page shows for what a step said, and whether the full text must also go to
/// the Details log (when Plain shows a short line instead because it isn't plain).
pub(crate) fn plain_or_short(kind: Say, text: &str, mode: Mode) -> (String, bool) {
    let (row, log) = shown_message(kind, text, mode == Mode::Plain);
    (row.unwrap_or_default(), log)
}

/// What a message shows as: the row's text (always one), and whether the full text also
/// goes to the Details log. Developer shows it as it is. Plain does too when it is plain, and
/// otherwise a short line by kind says there is more, and the log keeps the text.
pub(crate) fn shown_message(kind: Say, text: &str, plain: bool) -> (Option<String>, bool) {
    if !plain || dot_core::plain::is_plain(text) {
        return (Some(text.to_owned()), false);
    }
    let line = match kind {
        Say::Error => "Something went wrong. What happened is under Details.",
        Say::Warn => "Something needs a look. It's under Details.",
        Say::Done => "Done",
        Say::Hint => "There's more under Details.",
    };
    (Some(line.to_owned()), true)
}

/// Whether a short line (what a message shows in Plain when its text went to Details) was
/// already said on the page: "Done" for each of two repos is one "Done".
fn is_repeat(said: &[String], short: &str) -> bool {
    said.iter().any(|s| s == short)
}

/// Whether the folded check list shows a row in the mode: Plain leaves out developer ones.
fn shown(mode: Mode, dev: bool) -> bool {
    mode == Mode::Developer || !dev
}

/// Whether a row Plain leaves out is a problem (the section then says so in a quiet row).
fn hides_problem(mode: Mode, dev: bool, mark: Mark) -> bool {
    !shown(mode, dev) && mark == Mark::Bad
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_hints_and_messages_show_plain_lines_for_technical_text_and_keep_the_text_in_details()
    {
        let kinds = [
            (
                Say::Error,
                "Something went wrong. What happened is under Details.",
            ),
            (Say::Warn, "Something needs a look. It's under Details."),
            (Say::Done, "Done"),
            (Say::Hint, "There's more under Details."),
        ];
        for (kind, line) in kinds {
            // Technical text in Plain: the short line, and the text in the log.
            let (row, log) = shown_message(kind, "Get them first: dot pull", true);
            assert_eq!(row.as_deref(), Some(line), "{kind:?}");
            assert!(log, "{kind:?}");
            // Plain text in Plain: as it is.
            let (row, log) = shown_message(kind, "Restart to finish", true);
            assert_eq!(row.as_deref(), Some("Restart to finish"), "{kind:?}");
            assert!(!log, "{kind:?}");
            // Developer: as it is, whatever it says.
            let (row, log) = shown_message(kind, "sudo apt update", false);
            assert_eq!(row.as_deref(), Some("sudo apt update"), "{kind:?}");
            assert!(!log, "{kind:?}");
            // Every short line is plain itself.
            assert!(dot_core::plain::is_plain(line), "{line}");
        }
    }

    #[test]
    fn a_short_line_in_plain_always_logs_the_text() {
        let (row, log) = plain_or_short(Say::Error, "Get them first: dot pull", Mode::Plain);
        assert_eq!(row, "Something went wrong. What happened is under Details.");
        assert!(log, "the text is in Details for the line to point at");
        let (row, log) = plain_or_short(Say::Error, "Get them first: dot pull", Mode::Developer);
        assert_eq!((row.as_str(), log), ("Get them first: dot pull", false));
        let (row, log) = plain_or_short(Say::Warn, "Restart to finish", Mode::Plain);
        assert_eq!((row.as_str(), log), ("Restart to finish", false));
    }

    #[test]
    fn the_same_short_line_twice_is_said_once() {
        let said = vec!["Done".to_owned(), "There's more under Details.".to_owned()];
        assert!(is_repeat(&said, "Done"));
        assert!(is_repeat(&said, "There's more under Details."));
        assert!(!is_repeat(
            &said,
            "Something needs a look. It's under Details."
        ));
        assert!(!is_repeat(&[], "Done"));
    }

    #[test]
    fn plain_leaves_out_developer_rows_and_counts_their_problems() {
        assert!(shown(Mode::Plain, false));
        assert!(!shown(Mode::Plain, true));
        assert!(shown(Mode::Developer, true));
        assert!(hides_problem(Mode::Plain, true, Mark::Bad));
        assert!(!hides_problem(Mode::Plain, true, Mark::Ok));
        assert!(!hides_problem(Mode::Plain, false, Mark::Bad));
        assert!(!hides_problem(Mode::Developer, true, Mark::Bad));
    }
}
