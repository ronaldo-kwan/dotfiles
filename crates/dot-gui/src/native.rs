//! The window's own pages for the commands that are Rust (push, pull, install, apps,
//! upgrade, check): a list of steps with spinners and ticks, what a save would commit with
//! its message to change, the check's findings by section, what happened, and the commands'
//! own output under Details. The command runs on a thread of its own and
//! sends its events here; a question waits there until a button answers it.

use crate::Ui;
use adw::prelude::*;
use dot_core::git;
use dot_core::pull::{self, Pulled};
use dot_core::root::Root;
use dot_core::style::Style;
use dot_core::ui::{self as core_ui, Answer, Event, Mark, Outcome, Preview, Question};
use dot_core::{apps, check, install, push, upgrade};
use gtk::glib;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc;

#[derive(Clone)]
pub enum Kind {
    Push,
    Pull,
    Install,
    /// dot apps: everything still to do, as a checklist; or, from the Apps page, just this
    /// ("app:steam", "pkg:vlc", "nvidia"), without asking.
    Apps(Option<String>),
    Upgrade,
    Check,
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
    /// The check's findings: a group for each of its sections, the latest last.
    sections: gtk::Box,
    section: RefCell<Option<adw::PreferencesGroup>>,
    page: adw::NavigationPage,
    spinner: adw::Spinner,
    banner: adw::Banner,
    steps: adw::PreferencesGroup,
    rows: RefCell<HashMap<String, (adw::ActionRow, adw::Spinner)>>,
    messages: adw::PreferencesGroup,
    log: gtk::TextBuffer,
    log_view: gtk::TextView,
    /// Where the preview, the question and the buttons at the end go.
    slot: gtk::Box,
}

impl Ui {
    /// Opens a page for push or pull, and starts it.
    pub(crate) fn start_native(self: &Rc<Self>, kind: Kind) {
        let p = Page::new(self, &kind);
        self.nav.push(&p.page);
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
                // Asks with a checklist first; root work goes through pkexec (one password).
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
                // Asks whether to fix what it found, then before each fix (with buttons).
                Kind::Check => Finished::Check(check::run(
                    &paths,
                    &ui,
                    &Root::new(false),
                    &check::Options {
                        mode: check::Mode::Full,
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
            Kind::Push => "Save to GitHub",
            Kind::Pull => "Get changes",
            Kind::Install => "Configs and desktop",
            Kind::Apps(None) => "Apps and firewall",
            Kind::Apps(Some(_)) => "Installing",
            Kind::Upgrade => "After an Ubuntu upgrade",
            Kind::Check => "Health check",
        };
        // Hidden until there are steps (dot install asks your name first, on a new computer).
        let steps = adw::PreferencesGroup::builder()
            .title("Steps")
            .visible(false)
            .build();
        let messages = adw::PreferencesGroup::builder()
            .title("What happened")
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
        let sections = gtk::Box::new(gtk::Orientation::Vertical, 24);
        body.append(&sections);
        body.append(&steps);
        body.append(&slot);
        body.append(&messages);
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
        let banner = adw::Banner::builder().revealed(false).build();
        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.add_top_bar(&banner);
        view.set_content(Some(&scroll));
        let page = adw::NavigationPage::builder()
            .title(title)
            .child(&view)
            .can_pop(false)
            .build();
        let p = Rc::new(Page {
            ui: ui.clone(),
            sections,
            section: RefCell::default(),
            page,
            spinner,
            banner,
            steps,
            rows: RefCell::default(),
            messages,
            log: log_view.buffer(),
            log_view,
            slot,
        });
        let nav = ui.nav.clone();
        p.banner.connect_button_clicked(move |_| {
            nav.pop();
        });
        p
    }

    fn handle(self: &Rc<Self>, msg: Msg) {
        match msg {
            Msg::Event(e) => self.event(e),
            Msg::Ask(q, reply) => self.ask(q, reply),
            Msg::Finished(f) => self.finished(f),
        }
    }

    fn event(&self, e: Event) {
        match e {
            // All the steps, before they run: dimmed until their turn.
            Event::Plan(steps) => {
                self.steps.set_visible(true);
                for (i, label) in steps.iter().enumerate() {
                    let row = adw::ActionRow::builder()
                        .title(glib::markup_escape_text(label))
                        .css_classes(["dim-label"])
                        .build();
                    let spinner = adw::Spinner::builder().visible(false).build();
                    row.add_prefix(&spinner);
                    self.steps.add(&row);
                    self.rows.borrow_mut().insert(i.to_string(), (row, spinner));
                }
            }
            Event::Begin { id, label } => {
                self.steps.set_visible(true);
                if let Some((row, spinner)) = self.rows.borrow().get(&id) {
                    row.remove_css_class("dim-label");
                    spinner.set_visible(true);
                    return;
                }
                let row = adw::ActionRow::builder()
                    .title(glib::markup_escape_text(&label))
                    .build();
                let spinner = adw::Spinner::new();
                row.add_prefix(&spinner);
                self.steps.add(&row);
                self.rows.borrow_mut().insert(id, (row, spinner));
            }
            // The terminal's box and table: the page has its own title and steps.
            Event::Header { .. } | Event::Summary(_) => {}
            Event::End { id, outcome } => {
                if let Some((row, spinner)) = self.rows.borrow().get(&id) {
                    let (icon, class, why) = match outcome {
                        Outcome::Done => ("object-select-symbolic", "success", None),
                        Outcome::Skipped(why) => {
                            ("action-unavailable-symbolic", "dim-label", Some(why))
                        }
                        Outcome::Failed(why) => ("dialog-error-symbolic", "error", Some(why)),
                    };
                    // The spinner goes; the tick (or cross) takes its place.
                    row.remove(spinner);
                    let image = gtk::Image::from_icon_name(icon);
                    image.add_css_class(class);
                    row.add_prefix(&image);
                    if let Some(why) = why {
                        row.set_subtitle(&why);
                    }
                }
            }
            Event::Done(m) => self.message("object-select-symbolic", "success", &m),
            Event::Warn(m) => self.message("dialog-warning-symbolic", "warning", &m),
            Event::Error(m) => self.message("dialog-error-symbolic", "error", &m),
            Event::Hint(m) => self.message("dialog-information-symbolic", "dim-label", &m),
            Event::Text(t) => {
                let label = gtk::Label::builder()
                    .label(&t)
                    .xalign(0.0)
                    .selectable(true)
                    .wrap(true)
                    .css_classes(["monospace", "dim-label"])
                    .margin_top(6)
                    .margin_bottom(6)
                    .margin_start(12)
                    .margin_end(12)
                    .build();
                self.messages.add(&label);
                self.messages.set_visible(true);
            }
            // A step's own lines go with the commands' output, under Details.
            Event::Output(line) | Event::Line(line) => {
                let mut end = self.log.end_iter();
                self.log.insert(&mut end, &format!("{line}\n"));
                let mark = self.log.create_mark(None, &self.log.end_iter(), false);
                self.log_view.scroll_mark_onscreen(&mark);
            }
            Event::Preview(previews) => {
                for p in &previews {
                    self.slot.append(&preview_group(p));
                }
            }
            // The check: a group for each section, a row for each thing it looked at (✘ ones
            // say what fixes them).
            Event::Section(title) => {
                let group = adw::PreferencesGroup::builder()
                    .title(glib::markup_escape_text(&title))
                    .build();
                self.sections.append(&group);
                *self.section.borrow_mut() = Some(group);
            }
            Event::Check { mark, text, fix } => {
                let (icon, class) = match mark {
                    Mark::Ok => ("object-select-symbolic", "success"),
                    Mark::Bad => ("dialog-error-symbolic", "error"),
                    Mark::Info => ("dialog-information-symbolic", "dim-label"),
                };
                let row = adw::ActionRow::builder()
                    .title(glib::markup_escape_text(&text))
                    .title_lines(0)
                    .build();
                if let Some(fix) = fix {
                    row.set_subtitle(&glib::markup_escape_text(&format!("Fix: {fix}")));
                    row.set_subtitle_lines(0);
                }
                if mark == Mark::Info {
                    row.add_css_class("dim-label");
                }
                let image = gtk::Image::from_icon_name(icon);
                image.add_css_class(class);
                row.add_prefix(&image);
                let mut section = self.section.borrow_mut();
                let group = section.get_or_insert_with(|| {
                    let g = adw::PreferencesGroup::new();
                    self.sections.append(&g);
                    g
                });
                group.add(&row);
            }
        }
    }

    fn message(&self, icon: &str, class: &str, text: &str) {
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(text))
            .title_lines(0)
            .build();
        let image = gtk::Image::from_icon_name(icon);
        image.add_css_class(class);
        row.add_prefix(&image);
        self.messages.add(&row);
        self.messages.set_visible(true);
    }

    /// Asks with buttons, and answers the command's thread when one is pressed.
    fn ask(self: &Rc<Self>, q: Question, reply: mpsc::Sender<Answer>) {
        let reply = Rc::new(RefCell::new(Some(reply)));
        let send = move |a: Answer| {
            if let Some(r) = reply.borrow_mut().take() {
                let _ = r.send(a);
            }
        };
        match q {
            Question::Save { message } => {
                let entry = adw::EntryRow::builder()
                    .title("Commit message")
                    .text(&message)
                    .build();
                let group = adw::PreferencesGroup::builder()
                    .title("Save to GitHub?")
                    .description(
                        "Commits what's above and pushes it. The notes get “Update notes”.",
                    )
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
                self.slot.append(&group);
                self.slot.append(&buttons);
                self.spinner.set_visible(false);
                let send = Rc::new(send);
                let done = glib::clone!(
                    #[weak]
                    group,
                    #[weak]
                    buttons,
                    #[weak(rename_to = spinner)]
                    self.spinner,
                    move || {
                        group.set_sensitive(false);
                        buttons.set_visible(false);
                        spinner.set_visible(true);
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
            Question::YesNo { text, default } => self.ask_yes_no(&text, default, send),
            Question::Checklist { title, items, done } => {
                self.ask_checklist(&title, &items, &done, send)
            }
            Question::Identity { name, email } => self.ask_identity(&name, &email, send),
        }
    }

    /// A yes-or-no question, in a dialog over the window.
    fn ask_yes_no(&self, text: &str, default: bool, send: impl Fn(Answer) + 'static) {
        let dialog = adw::AlertDialog::new(Some(text), None);
        dialog.add_responses(&[("no", "No"), ("yes", "Yes")]);
        dialog.set_response_appearance("yes", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some(if default { "yes" } else { "no" }));
        dialog.set_close_response(if default { "yes" } else { "no" });
        dialog.connect_response(None, move |_, r| {
            send(if r == "yes" { Answer::Yes } else { Answer::No });
        });
        dialog.present(Some(&self.ui.window));
    }

    /// What to set up: a row with a tick box for each, all ticked; Start sends the ticked ones.
    fn ask_checklist(
        &self,
        title: &str,
        items: &[(String, String)],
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
            .title(glib::markup_escape_text(title))
            .description(glib::markup_escape_text(&description))
            .build();
        let mut boxes = Vec::new();
        for (id, label) in items {
            let check = gtk::CheckButton::builder()
                .active(true)
                .valign(gtk::Align::Center)
                .build();
            let row = adw::ActionRow::builder()
                .title(glib::markup_escape_text(label))
                .title_lines(2)
                .activatable_widget(&check)
                .build();
            row.add_prefix(&check);
            group.add(&row);
            boxes.push((id.clone(), check));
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
        self.slot.append(&group);
        self.slot.append(&buttons);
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

    /// Your name and email for git commits: asked once on a computer.
    fn ask_identity(&self, name: &str, email: &str, send: impl Fn(Answer) + 'static) {
        let group = adw::PreferencesGroup::builder()
            .title("Your name and email for git commits")
            .description("Asked once on this computer; kept in ~/.config/git/user.gitconfig.")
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
            .label("Use these")
            .css_classes(["pill", "suggested-action"])
            .build();
        let buttons = gtk::Box::builder()
            .spacing(12)
            .halign(gtk::Align::Center)
            .build();
        buttons.append(&skip);
        buttons.append(&save);
        self.slot.append(&group);
        self.slot.append(&buttons);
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

    fn finished(self: &Rc<Self>, f: Finished) {
        self.ui.running.set(false);
        self.page.set_can_pop(true);
        self.spinner.set_visible(false);
        let (ok, name) = match &f {
            Finished::Push(code) => (*code == 0, "push"),
            Finished::Pull(p) => (p.code == 0, "pull"),
            Finished::Install(code) => (*code == 0, "install"),
            Finished::Apps(code) => (*code == 0, "apps"),
            Finished::Upgrade(code) => (*code == 0, "upgrade"),
            Finished::Check(code) => (*code == 0, "check"),
        };
        self.banner.set_title(&match (ok, name) {
            (true, "check") => "All good".to_owned(),
            // (1 after fixes too: what's left shows when it runs again.)
            (false, "check") => "Done: run the Health check again to see what's left".to_owned(),
            (true, _) => "Done".to_owned(),
            (false, _) => format!("dot {name} didn't finish (see What happened)"),
        });
        self.banner.set_button_label(Some("Back"));
        self.banner.set_revealed(true);
        if let Finished::Pull(pulled) = f {
            self.offer_to_apply(&pulled);
        }
    }

    /// After a pull that brought changes: buttons for dot install (and dot apps when the app
    /// list changed), which run in a terminal page.
    fn offer_to_apply(self: &Rc<Self>, pulled: &Pulled) {
        if pulled.code != 0 || pulled.changed.is_empty() {
            return;
        }
        let group = adw::PreferencesGroup::builder()
            .title("Apply them to this computer")
            .description(
                "Config files are links, so they're live already. Settings, extensions and \
                 new links need dot install.",
            )
            .build();
        let mut offers = vec![(
            "Apply the changes",
            "dot install: settings, extensions, new links",
            "install",
        )];
        if pulled.apps_changed() {
            offers.push((
                "Install the new apps",
                "dot apps: the app list changed",
                "apps",
            ));
        }
        for (title, subtitle, name) in offers {
            let row = adw::ActionRow::builder()
                .title(title)
                .subtitle(subtitle)
                .activatable(true)
                .build();
            row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
            row.connect_activated(glib::clone!(
                #[weak(rename_to = ui)]
                self.ui,
                move |_| {
                    let args = if name == "install" {
                        vec!["--yes".to_owned()]
                    } else {
                        Vec::new()
                    };
                    ui.start_terminal(name, args);
                }
            ));
            group.add(&row);
        }
        self.slot.append(&group);
    }
}

/// What a save would commit in one repo: its files, and for the dotfiles the lines that
/// changed (under an expander: they can be long).
fn preview_group(p: &Preview) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title(glib::markup_escape_text(&p.name))
        .description(glib::markup_escape_text(&format!("“{}”", p.message)))
        .build();
    let mut files: Vec<String> = p.files.iter().take(12).cloned().collect();
    if p.files.len() > 12 {
        files.push(format!("… and {} more", p.files.len() - 12));
    }
    if files.is_empty() {
        files.push("(commits not on GitHub yet)".into());
    }
    group.add(&mono(&files.join("\n")));
    if let Some((diff, all)) = &p.diff {
        let lines = git::diff_lines(diff, 40, all, &Style::PLAIN);
        if !lines.is_empty() {
            let expander = gtk::Expander::builder()
                .label("What changed")
                .child(&mono(&lines.join("\n")))
                .margin_top(6)
                .build();
            group.add(&expander);
        }
    }
    group
}

fn mono(text: &str) -> gtk::Label {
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
