//! Get Changes, Your Settings and Desktop, Apps and Firewall and the upgrade's pages, live
//! progress. While it runs, the step it's on is big: "Step 3 of 12", its name and what it's
//! doing, a bar, a row of dots (done, didn't finish, still to come) and the last step that
//! finished under them, so a long run never looks stuck. When it ends, a big circle and a
//! heading say what happened ("2 Changes Came In") with one sentence under it, then after Get
//! Changes, what came in by name, then every step with what it did. What to do next is the
//! buttons in a bar at the bottom (after Get Changes: Apply the Changes, right here). A
//! question (the apps' checklist, "Continue?") fills the page with its buttons in that bar.

use crate::Ui;
use adw::prelude::*;
use dot_core::pull::Pulled;
use dot_core::ui::{Answer, CheckItem, Outcome, StepName};
use dot_core::window::command::Kind;
use dot_core::window::messages::{Say, plain_or_short, said};
use dot_core::window::mode::Mode;
use dot_core::window::progress::{
    Acts, Cmd, Facts, Step, Tone, checklist_look, done_line, ending, icon, intro, step_line, what,
};
use dot_core::window::words;
use gtk::glib;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub(crate) struct LiveProgress {
    ui: Rc<Ui>,
    kind: Kind,
    cmd: Cmd,
    mode: Mode,
    /// The top of the page: while it runs, a question, the end.
    pub(crate) top: gtk::Box,
    /// The buttons under the page: a question's, then what to do next.
    pub(crate) bar: gtk::Box,
    running: gtk::Box,
    /// "Step 3 of 12", the step's name and what it's doing.
    step_of: gtk::Label,
    step_name: gtk::Label,
    doing: gtk::Label,
    progress: gtk::ProgressBar,
    /// A dot for each step: done, didn't finish, running, still to come.
    dots: gtk::Box,
    /// The last step that finished, and what it did.
    last: gtk::Box,
    last_icon: gtk::Image,
    last_text: gtk::Label,
    /// A question's place.
    pub(crate) ask: gtk::Box,
    end: gtk::Box,
    steps: RefCell<Vec<Step>>,
    planned: Cell<usize>,
    running_now: RefCell<Option<String>>,
    header: RefCell<Vec<String>>,
    /// After the steps: what's still yours to do, under its heading ("Next").
    notes: RefCell<Vec<String>>,
    notes_title: RefCell<Option<String>>,
    error: RefCell<Option<String>>,
}

impl LiveProgress {
    pub(crate) fn new(ui: &Rc<Ui>, kind: &Kind, cmd: Cmd, mode: Mode) -> Rc<LiveProgress> {
        let label = |classes: &[&str]| {
            gtk::Label::builder()
                .wrap(true)
                .justify(gtk::Justification::Center)
                .css_classes(classes)
                .build()
        };
        let circle = gtk::Box::builder()
            .halign(gtk::Align::Center)
            .css_classes(["run-circle", "now"])
            .build();
        circle.append(
            &gtk::Image::builder()
                .icon_name(icon(cmd))
                .pixel_size(44)
                .hexpand(true)
                .build(),
        );
        let step_of = label(&["caption-heading", "dim-label"]);
        step_of.set_margin_top(8);
        let step_name = label(&["title-1"]);
        step_name.set_label(&cmd.running(mode));
        let doing = label(&["dim-label"]);
        let progress = gtk::ProgressBar::builder()
            .width_request(440)
            .margin_top(12)
            .build();
        let dots = gtk::Box::builder()
            .spacing(7)
            .halign(gtk::Align::Center)
            .build();
        let last_icon = gtk::Image::from_icon_name("object-select-symbolic");
        let last_text = label(&["dim-label", "caption"]);
        let last = gtk::Box::builder()
            .spacing(8)
            .halign(gtk::Align::Center)
            .margin_top(20)
            .visible(false)
            .build();
        last.append(&last_icon);
        last.append(&last_text);
        let running = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(10)
            .halign(gtk::Align::Center)
            .margin_top(48)
            .margin_bottom(48)
            .build();
        for w in [
            circle.upcast_ref::<gtk::Widget>(),
            step_of.upcast_ref(),
            step_name.upcast_ref(),
            doing.upcast_ref(),
            progress.upcast_ref(),
            dots.upcast_ref(),
            last.upcast_ref(),
        ] {
            running.append(w);
        }
        let ask = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(18)
            .visible(false)
            .build();
        let end = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(18)
            .visible(false)
            .build();
        let top = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(18)
            .build();
        top.append(&running);
        top.append(&ask);
        top.append(&end);
        let bar = gtk::Box::builder()
            .spacing(12)
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(24)
            .margin_end(24)
            .visible(false)
            .build();
        Rc::new(LiveProgress {
            ui: ui.clone(),
            kind: kind.clone(),
            cmd,
            mode,
            top,
            bar,
            running,
            step_of,
            step_name,
            doing,
            progress,
            dots,
            last,
            last_icon,
            last_text,
            ask,
            end,
            steps: RefCell::default(),
            planned: Cell::new(0),
            running_now: RefCell::default(),
            header: RefCell::default(),
            notes: RefCell::default(),
            notes_title: RefCell::default(),
            error: RefCell::default(),
        })
    }

    /// The steps it will run (the plan): they count towards the bar.
    pub(crate) fn plan(&self, names: &[StepName]) {
        self.planned.set(names.len());
        let mut steps = self.steps.borrow_mut();
        for (i, n) in names.iter().enumerate() {
            steps.push(Step {
                id: i.to_string(),
                label: n.label.clone(),
                name: said(n.shown(self.mode == Mode::Plain), self.mode),
                outcome: None,
                already: false,
                last: None,
                changed: Vec::new(),
            });
        }
        drop(steps);
        self.show_progress();
    }

    pub(crate) fn begin(&self, id: &str, label: &str, plain: Option<&str>) {
        *self.running_now.borrow_mut() = Some(id.to_owned());
        let mut steps = self.steps.borrow_mut();
        if !steps.iter().any(|s| s.id == id) {
            let name = StepName::maybe_plain(label, plain);
            steps.push(Step {
                id: id.to_owned(),
                label: label.to_owned(),
                name: said(name.shown(self.mode == Mode::Plain), self.mode),
                outcome: None,
                already: false,
                last: None,
                changed: Vec::new(),
            });
        }
        drop(steps);
        self.show_running();
        self.show_progress();
    }

    pub(crate) fn end_step(&self, id: &str, outcome: &Outcome) {
        if let Some(s) = self.steps.borrow_mut().iter_mut().find(|s| s.id == id) {
            s.outcome = Some(outcome.clone());
            // Under the dots: the step that just finished, and what it did.
            let ok = !matches!(outcome, Outcome::Failed(_));
            self.last_icon.set_icon_name(Some(if ok {
                "object-select-symbolic"
            } else {
                "dialog-warning-symbolic"
            }));
            self.last_icon
                .set_css_classes(&[if ok { "success" } else { "warning" }]);
            self.last_text
                .set_label(&format!("{}: {}", s.name, what(s, self.mode)));
            self.last.set_visible(true);
        }
        *self.running_now.borrow_mut() = None;
        self.show_progress();
    }

    /// A line from the command. In a step: "already done" marks it. After the steps, a
    /// note ("• …") is what's still yours to do. True: shown here (it still goes to Details).
    pub(crate) fn line(&self, line: &str) {
        let now = self.running_now.borrow().clone();
        match now {
            Some(id) => {
                if let Some(s) = self.steps.borrow_mut().iter_mut().find(|s| s.id == id) {
                    if line == "already done" {
                        s.already = true;
                    } else if let Some(shown) = step_line(line, self.mode) {
                        self.doing.set_label(&shown);
                        s.last = Some(shown);
                    }
                }
            }
            None => {
                let ended = self.steps.borrow().iter().any(|s| s.outcome.is_some());
                if let Some(note) = line.strip_prefix("• ")
                    && ended
                {
                    self.notes.borrow_mut().push(note.to_owned());
                }
            }
        }
    }

    /// What the running step changed: kept for the end, and shown like any of its lines.
    pub(crate) fn changed(&self, line: &str) {
        let now = self.running_now.borrow().clone();
        if let Some(id) = now
            && let Some(s) = self.steps.borrow_mut().iter_mut().find(|s| s.id == id)
        {
            s.changed.push(line.to_owned());
        }
        self.line(line);
    }

    /// A text line: true when the page says it in its own way (so What Happened doesn't).
    pub(crate) fn text(&self, text: &str) -> bool {
        let t = text.trim();
        if t == "Nothing changed." || t == "Stopped. Nothing was installed." {
            return true;
        }
        // The heading of the notes after the steps.
        if matches!(t, "Still to do yourself" | "Next") {
            *self.notes_title.borrow_mut() = Some(words::title(t));
            return true;
        }
        // Get Changes lists its commits by name.
        self.cmd == Cmd::Pull
    }

    /// Done messages: Get Changes says it all in its ending.
    pub(crate) fn done_message(&self) -> bool {
        self.cmd == Cmd::Pull
    }

    pub(crate) fn header(&self, lines: &[String]) {
        *self.header.borrow_mut() = lines.to_vec();
    }

    pub(crate) fn error(&self, text: &str) {
        self.error
            .borrow_mut()
            .get_or_insert_with(|| plain_or_short(Say::Error, &said(text, self.mode), self.mode).0);
    }

    fn show_running(&self) {
        self.ask.set_visible(false);
        self.running.set_visible(true);
        self.clear_bar();
    }

    fn show_progress(&self) {
        let steps = self.steps.borrow();
        let ended = steps.iter().filter(|s| s.outcome.is_some()).count();
        let n = self.planned.get().max(steps.len());
        let now = self.running_now.borrow();
        let current = now
            .as_ref()
            .and_then(|id| steps.iter().position(|s| &s.id == id));
        // A dot for each step, as it stands.
        while let Some(c) = self.dots.first_child() {
            self.dots.remove(&c);
        }
        for (i, s) in steps.iter().enumerate() {
            let class = match &s.outcome {
                Some(Outcome::Failed(_)) => "fail",
                Some(_) => "done",
                None if Some(i) == current => "now",
                None => "",
            };
            let dot = gtk::Box::builder().css_classes(["step-dot"]).build();
            if !class.is_empty() {
                dot.add_css_class(class);
            }
            self.dots.append(&dot);
        }
        // Get Changes has no plan: its bar fills as each step ends.
        let total = if self.planned.get() > 0 { n } else { ended + 1 };
        self.progress
            .set_fraction(ended as f64 / total.max(1) as f64);
        let Some(i) = current else {
            return;
        };
        self.step_of.set_label(&if self.planned.get() > 0 {
            format!("STEP {} OF {n}", i + 1)
        } else {
            format!("STEP {}", i + 1)
        });
        self.step_name.set_label(&steps[i].name);
        self.doing.set_label("");
    }

    fn clear_bar(&self) {
        while let Some(c) = self.bar.first_child() {
            self.bar.remove(&c);
        }
        self.bar.set_visible(false);
    }

    /// The bar: a grey note on the left, then the buttons.
    fn fill_bar(&self, note: Option<&str>, buttons: &[&gtk::Button]) {
        self.clear_bar();
        self.bar.append(
            &gtk::Label::builder()
                .label(note.unwrap_or_default())
                .xalign(0.0)
                .hexpand(true)
                .wrap(true)
                .css_classes(["dim-label", "caption"])
                .build(),
        );
        for b in buttons {
            self.bar.append(*b);
        }
        self.bar.set_visible(true);
    }

    fn question_page(&self, head: &str, intro: &str) {
        while let Some(c) = self.ask.first_child() {
            self.ask.remove(&c);
        }
        let text = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .build();
        text.append(
            &gtk::Label::builder()
                .label(head)
                .xalign(0.0)
                .wrap(true)
                .css_classes(["title-1"])
                .build(),
        );
        if !intro.is_empty() {
            text.append(
                &gtk::Label::builder()
                    .label(intro)
                    .xalign(0.0)
                    .wrap(true)
                    .css_classes(["dim-label"])
                    .build(),
            );
        }
        self.ask.append(&text);
        self.running.set_visible(false);
        self.ask.set_visible(true);
    }

    /// The apps' checklist: the list fills the page, Cancel and Start in the bar.
    pub(crate) fn checklist(
        &self,
        title: &str,
        items: &[CheckItem],
        done: &[String],
        send: impl Fn(Answer) + 'static,
    ) {
        let (intro, note) = intro(self.cmd, self.mode, &self.header.borrow());
        self.question_page(&words::title(title), &intro);
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build();
        let mut boxes = Vec::new();
        for item in items {
            let check = gtk::CheckButton::builder()
                .active(true)
                .valign(gtk::Align::Center)
                .build();
            // Plain: its plain name and what it is. Developer: its name as dot apps says it.
            let (title, about) = match self.mode {
                Mode::Plain => (&item.plain, &item.about),
                Mode::Developer => (&item.label, &item.about),
            };
            let row = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&words::sentence(title)))
                .subtitle(glib::markup_escape_text(about))
                .title_lines(2)
                .subtitle_lines(2)
                .activatable_widget(&check)
                .build();
            // (Each prefix goes before the last: the box first, then the icon.)
            row.add_prefix(&crate::apps_page::tile(checklist_look(&item.kind)));
            row.add_prefix(&check);
            list.append(&row);
            boxes.push((item.id.clone(), check));
        }
        self.ask.append(&list);
        if !done.is_empty() {
            self.ask.append(&done_list(done));
        }
        let cancel = gtk::Button::builder()
            .label("Cancel")
            .css_classes(["pill"])
            .build();
        let start = gtk::Button::builder()
            .label("Start")
            .css_classes(["pill", "suggested-action"])
            .build();
        self.fill_bar(note, &[&cancel, &start]);
        let send = Rc::new(send);
        // Nothing ticked: Start has nothing to do.
        let update = {
            let boxes: Vec<gtk::CheckButton> = boxes.iter().map(|(_, c)| c.clone()).collect();
            let start = start.clone();
            Rc::new(move || start.set_sensitive(boxes.iter().any(|c| c.is_active())))
        };
        for (_, c) in &boxes {
            let update = update.clone();
            c.connect_toggled(move |_| update());
        }
        start.connect_clicked(glib::clone!(
            #[strong]
            send,
            move |_| {
                let ticked = boxes
                    .iter()
                    .filter(|(_, c)| c.is_active())
                    .map(|(id, _)| id.clone())
                    .collect();
                send(Answer::Picked(ticked));
            }
        ));
        cancel.connect_clicked(move |_| send(Answer::Cancel));
        start.grab_focus();
    }

    /// A yes-or-no question: its words fill the page, its buttons are in the bar.
    pub(crate) fn yes_no(
        &self,
        text: &str,
        yes: &str,
        no: &str,
        default: bool,
        send: impl Fn(Answer) + 'static,
    ) {
        // "Continue?" before the upgrade's steps: the page says what it's about.
        let (head, intro, note) = if text == "Continue?" && self.cmd == Cmd::Upgrade {
            let (intro, note) = intro(self.cmd, self.mode, &self.header.borrow());
            ("Finish the Ubuntu Upgrade?".to_owned(), intro, note)
        } else {
            (said(text, self.mode), String::new(), None)
        };
        self.question_page(&head, &intro);
        let no_button = gtk::Button::builder()
            .label(no)
            .css_classes(["pill"])
            .build();
        let yes_button = gtk::Button::builder()
            .label(yes)
            .css_classes(["pill", "suggested-action"])
            .build();
        self.fill_bar(note, &[&no_button, &yes_button]);
        let stops = no == "Cancel" || no == "Stop";
        let send = Rc::new(send);
        yes_button.connect_clicked(glib::clone!(
            #[strong]
            send,
            move |_| send(Answer::Yes)
        ));
        no_button.connect_clicked(move |_| send(if stops { Answer::Cancel } else { Answer::No }));
        if default {
            yes_button.grab_focus();
        } else {
            no_button.grab_focus();
        }
    }

    /// An answer was given: back to the spinner.
    pub(crate) fn answered(&self) {
        self.show_running();
    }

    /// How it ended: a big circle, the heading and its sentence, the note, what came in
    /// (Get Changes), every step with what it did, the notes, and the buttons in the bar.
    pub(crate) fn finish(self: &Rc<Self>, ok: bool, cancelled: bool, pulled: Option<&Pulled>) {
        self.running.set_visible(false);
        self.ask.set_visible(false);
        let steps = self.steps.borrow().clone();
        let error = self.error.borrow().clone();
        let e = ending(&Facts {
            cmd: self.cmd,
            mode: self.mode,
            ok,
            cancelled,
            steps: &steps,
            pulled,
            error: error.as_deref(),
        });
        let tone = match e.tone {
            Tone::Ok => "ok",
            Tone::Warn => "warn",
            Tone::Dim => "dim",
        };
        let circle = gtk::Box::builder()
            .halign(gtk::Align::Center)
            .margin_top(12)
            .css_classes(["run-circle", tone])
            .build();
        circle.append(
            &gtk::Image::builder()
                .icon_name(e.icon)
                .pixel_size(44)
                .hexpand(true)
                .build(),
        );
        self.end.append(&circle);
        // The heading and its sentence close together, under the circle.
        let heading = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .build();
        heading.append(
            &gtk::Label::builder()
                .label(&e.head)
                .wrap(true)
                .justify(gtk::Justification::Center)
                .css_classes(["title-1"])
                .build(),
        );
        if !e.sentence.is_empty() {
            heading.append(
                &gtk::Label::builder()
                    .label(&e.sentence)
                    .wrap(true)
                    .justify(gtk::Justification::Center)
                    .css_classes(["dim-label"])
                    .build(),
            );
        }
        self.end.append(&heading);
        if let Some(note) = &e.note {
            self.end.append(&note_box(note));
        }
        // What came in, by name, and the other commands' steps say what they did.
        if self.cmd == Cmd::Pull && !e.rows.is_empty() {
            let group = adw::PreferencesGroup::builder().title(e.rows_title).build();
            for r in &e.rows {
                group.add(
                    &adw::ActionRow::builder()
                        .title(glib::markup_escape_text(&r.title))
                        .subtitle(glib::markup_escape_text(&r.sub))
                        .build(),
                );
            }
            self.end.append(&group);
        }
        if !cancelled && !steps.is_empty() {
            let group = adw::PreferencesGroup::builder().title("Every Step").build();
            for s in &steps {
                let (icon, class) = match &s.outcome {
                    Some(Outcome::Done) => ("object-select-symbolic", "success"),
                    Some(Outcome::Failed(_)) => ("dialog-warning-symbolic", "warning"),
                    Some(Outcome::Skipped(_)) | None => {
                        ("action-unavailable-symbolic", "dim-label")
                    }
                };
                let image = gtk::Image::from_icon_name(icon);
                image.add_css_class(class);
                let row = adw::ActionRow::builder()
                    .title(glib::markup_escape_text(&s.name))
                    .title_lines(0)
                    .subtitle(glib::markup_escape_text(&what(s, self.mode)))
                    .subtitle_lines(0)
                    .build();
                row.add_prefix(&image);
                group.add(&row);
            }
            self.end.append(&group);
        }
        // What's still yours to do, as the command said it.
        let notes = self.notes.borrow();
        if !notes.is_empty() && !cancelled {
            let title = self
                .notes_title
                .borrow()
                .clone()
                .unwrap_or_else(|| "Next".into());
            let group = adw::PreferencesGroup::builder()
                .title(glib::markup_escape_text(&title))
                .build();
            for n in notes.iter() {
                let (shown, _) = plain_or_short(Say::Hint, &said(n, self.mode), self.mode);
                let row = adw::ActionRow::builder()
                    .title(glib::markup_escape_text(&shown))
                    .title_lines(0)
                    .build();
                row.add_prefix(&gtk::Image::from_icon_name("dialog-information-symbolic"));
                group.add(&row);
            }
            self.end.append(&group);
        }
        self.end.set_visible(true);
        self.actions(e.acts);
    }

    fn actions(self: &Rc<Self>, acts: Acts) {
        let button = |label: &str, suggested: bool| {
            let b = gtk::Button::builder().label(label).build();
            b.add_css_class("pill");
            if suggested {
                b.add_css_class("suggested-action");
            }
            b
        };
        // Back to the page it came from, then (maybe) the next command's page.
        let go = |b: &gtk::Button, next: Option<Kind>| {
            let ui = self.ui.clone();
            b.connect_clicked(move |_| {
                ui.nav.pop();
                if let Some(k) = next.clone() {
                    ui.start_native(k);
                }
            });
        };
        let mut buttons = Vec::new();
        match acts {
            Acts::Apply { apps } => {
                if apps {
                    let b = button("Install the New Apps", false);
                    go(&b, Some(Kind::Apps(None)));
                    buttons.push(b);
                }
                let b = button("Apply the Changes", true);
                go(&b, Some(Kind::Install));
                buttons.push(b);
            }
            Acts::Retry | Acts::Again => {
                let close = button("Close", false);
                go(&close, None);
                let again = button(
                    if acts == Acts::Retry {
                        "Try Again"
                    } else {
                        "Start Again"
                    },
                    true,
                );
                go(&again, Some(self.kind.clone()));
                buttons.push(close);
                buttons.push(again);
            }
            Acts::Done => {
                let b = button("Done", true);
                go(&b, None);
                buttons.push(b);
            }
        }
        let refs: Vec<&gtk::Button> = buttons.iter().collect();
        self.fill_bar(None, &refs);
        if let Some(last) = buttons.last() {
            last.grab_focus();
        }
    }
}

/// A tinted box with an information icon: what to know before going on.
fn note_box(text: &str) -> gtk::Box {
    let b = gtk::Box::builder()
        .spacing(10)
        .css_classes(["note-box"])
        .build();
    let icon = gtk::Image::from_icon_name("dialog-information-symbolic");
    icon.set_valign(gtk::Align::Start);
    icon.add_css_class("accent");
    b.append(&icon);
    b.append(
        &gtk::Label::builder()
            .label(text)
            .xalign(0.0)
            .wrap(true)
            .hexpand(true)
            .build(),
    );
    b
}

fn done_list(done: &[String]) -> gtk::Box {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let tick = gtk::Image::from_icon_name("object-select-symbolic");
    tick.add_css_class("success");
    line.append(&tick);
    line.append(
        &gtk::Label::builder()
            .label(done_line(done.len()))
            .xalign(0.0)
            .css_classes(["dim-label"])
            .build(),
    );
    let show = gtk::Button::builder()
        .label("Show Them")
        .css_classes(["flat"])
        .valign(gtk::Align::Center)
        .build();
    line.append(&show);
    let chips = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .column_spacing(6)
        .row_spacing(6)
        .max_children_per_line(30)
        .build();
    for d in done {
        chips.append(
            &gtk::Label::builder()
                .label(words::sentence(d))
                .css_classes(["done-chip"])
                .build(),
        );
    }
    let revealer = gtk::Revealer::builder().child(&chips).build();
    show.connect_clicked(glib::clone!(
        #[weak]
        revealer,
        move |b| {
            let open = !revealer.reveals_child();
            revealer.set_reveal_child(open);
            b.set_label(if open { "Hide Them" } else { "Show Them" });
        }
    ));
    let out = gtk::Box::new(gtk::Orientation::Vertical, 8);
    out.append(&line);
    out.append(&revealer);
    out
}
