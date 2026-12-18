//! The Health page: the health check (dot check), run in the background when the window
//! opens and after each command, without fixing anything. First "Needs You": every problem
//! from every section in one list, each with its section, why it matters and the button
//! that fixes it (the command it names), so nothing that needs you is out of sight. Under
//! it, "All Checks": a small tile for each section, with how many of its checks are fine
//! and whether any need you; picking one shows all its checks under the tiles (picking it
//! again hides them). Optional things (signed commits) say so, with a button to set them
//! up, and don't count. "Fix All N…" runs the fixes, asking before each, on a page of
//! their own; when one of them only opens an app for you to finish in (Backups), it says so.
//! In Plain mode the words are plain (each section and check has a plain name; the technical
//! text sits under Details) and the developer tools' checks are left out of the lists, with a
//! quiet row saying how many problems that hides; every count still includes them.

use crate::mode::Mode;
use crate::{Ui, words};
use adw::prelude::*;
use dot_core::check;
use dot_core::root::Root;
use dot_core::ui::{self as core_ui, Answer, Event, Mark, Question};
use gtk::glib;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The check's side: sends each event to the page. It never asks (nothing is fixed here).
struct Collect(async_channel::Sender<Event>);

impl core_ui::Ui for Collect {
    fn event(&self, event: Event) {
        let _ = self.0.send_blocking(event);
    }

    fn ask(&self, _: Question) -> Answer {
        Answer::Cancel
    }

    fn captures_output(&self) -> bool {
        true
    }
}

/// One thing the check looked at.
pub(crate) struct Check {
    pub(crate) mark: Mark,
    pub(crate) text: String,
    /// For a problem, why it matters.
    pub(crate) why: Option<String>,
    /// The same, in plain words, when the sentence has developer's words in it.
    pub(crate) plain_why: Option<String>,
    pub(crate) fix: Option<String>,
    /// Plain mode's title for it ("" when the check gave none).
    pub(crate) plain: String,
    /// For a fix with no button: what to do, in plain words.
    pub(crate) plain_fix: Option<String>,
    /// One of the developer tools: Plain mode hides it.
    pub(crate) dev: bool,
}

/// One of the check's sections and what it found.
struct Section {
    title: String,
    checks: Vec<Check>,
}

impl Section {
    fn count(&self, mark: Mark) -> usize {
        self.checks.iter().filter(|c| c.mark == mark).count()
    }

    /// Its checks that count: fine or needing you (notes don't).
    fn counted(&self) -> usize {
        self.count(Mark::Ok) + self.count(Mark::Bad)
    }
}

/// The sentence under "Checking This Computer…".
pub(crate) fn loading_about(mode: Mode) -> &'static str {
    match mode {
        Mode::Plain => "Is it still set up the way your settings say?",
        Mode::Developer => "Is it still set up the way the dotfiles say?",
    }
}

/// The check's events as sections. A check before any section gets one without a title.
fn sections(events: &[Event]) -> Vec<Section> {
    let mut out: Vec<Section> = Vec::new();
    for e in events {
        match e {
            Event::Section(title) => {
                let title = match title.rsplit_once(" (dot ") {
                    Some((what, _)) if title.ends_with(')') => what,
                    _ => title,
                };
                out.push(Section {
                    title: words::title(title),
                    checks: Vec::new(),
                });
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
            } => {
                if out.is_empty() {
                    out.push(Section {
                        title: "Checks".into(),
                        checks: Vec::new(),
                    });
                }
                if let Some(s) = out.last_mut() {
                    s.checks.push(Check {
                        mark: *mark,
                        text: text.clone(),
                        why: why.clone(),
                        plain_why: plain_why.clone(),
                        fix: fix.clone(),
                        plain: plain.clone(),
                        plain_fix: plain_fix.clone(),
                        dev: *dev,
                    });
                }
            }
            _ => {}
        }
    }
    out.retain(|s| !s.checks.is_empty());
    out
}

/// What a row says: its title, its subtitle's lines and, in Plain, what goes under Details.
#[derive(Debug, PartialEq)]
pub(crate) struct RowText {
    pub(crate) title: String,
    pub(crate) subtitle: Vec<String>,
    pub(crate) details: Option<String>,
}

/// A check's row words for the mode. Developer is as the row has always been. Plain: the
/// title is the check's plain one, the subtitle its section and why (a fix with no button
/// says what to do in plain words), and the technical text goes under Details.
/// `section`: the section it's in, said first (in Needs You).
pub(crate) fn row_text(c: &Check, section: Option<&str>, mode: Mode) -> RowText {
    row_text_for(c, section, mode, false)
}

/// `row_text`, for a command's page when `all_fixes`: Developer says "Fix: …" for every row
/// with a fix, optional notes included, as the page always has.
pub(crate) fn row_text_for(
    c: &Check,
    section: Option<&str>,
    mode: Mode,
    all_fixes: bool,
) -> RowText {
    let section = section.map(|s| words::section_title(s, mode));
    let (title, list) = words::split(&c.text);
    let button = c.fix.as_deref().and_then(fix_button);
    let how = match (c.mark, c.fix.as_deref(), button) {
        (Mark::Bad, Some(f), None) => Some(f),
        _ => None,
    };
    // Its section and why it matters first, then what the check listed, then how to fix
    // it by hand.
    let why = match mode {
        Mode::Plain => c.plain_why.as_deref().or(c.why.as_deref()),
        Mode::Developer => c.why.as_deref(),
    };
    let first = match (section, why) {
        (Some(s), Some(w)) => Some(format!("{s} · {w}")),
        (Some(s), None) => Some(s),
        (None, w) => w.map(str::to_owned),
    };
    if mode == Mode::Plain && !c.plain.is_empty() {
        let hand = how.and(c.plain_fix.clone());
        let details = match (how, &hand) {
            (Some(f), Some(_)) => format!("{}\nFix: {}", c.text, words::commands(f, mode)),
            _ => c.text.clone(),
        };
        return RowText {
            title: c.plain.clone(),
            subtitle: first.into_iter().chain(hand).collect(),
            details: Some(details),
        };
    }
    RowText {
        title,
        subtitle: first
            .into_iter()
            .chain(list)
            .chain(
                how.or(c.fix.as_deref().filter(|_| all_fixes))
                    .map(|f| format!("Fix: {}", words::commands(f, mode))),
            )
            .collect(),
        details: None,
    }
}

/// How many problems Plain mode hides (the developer tools'); none in Developer mode.
fn hidden_problems(sections: &[Section], mode: Mode) -> usize {
    if mode == Mode::Developer {
        return 0;
    }
    sections
        .iter()
        .flat_map(|s| &s.checks)
        .filter(|c| c.dev && c.mark == Mark::Bad)
        .count()
}

/// The quiet row's title for the problems Plain mode hides.
pub(crate) fn quiet_title(n: usize) -> String {
    match n {
        1 => "1 developer item needs you".into(),
        n => format!("{n} developer items need you"),
    }
}

/// Whether a check shows in the mode: Plain leaves out the developer tools.
fn shown(c: &Check, mode: Mode) -> bool {
    mode == Mode::Developer || !c.dev
}

/// The section whose checks show under the tiles: the one picked, if it's still there.
/// None until a tile is picked: what needs you is already listed above them.
fn pick(sections: &[Section], before: Option<&str>) -> Option<usize> {
    before.and_then(|t| sections.iter().position(|s| s.title == t))
}

/// Fix All's note when one of its fixes only opens an app for you to finish in.
fn fix_note(sections: &[Section]) -> Option<&'static str> {
    sections
        .iter()
        .flat_map(|s| &s.checks)
        .any(|c| {
            c.mark == Mark::Bad
                && c.fix
                    .as_deref()
                    .is_some_and(|f| f.starts_with("open Backups"))
        })
        .then_some("Backups you turn on yourself")
}

/// A section's icon, from what it is about.
fn icon(title: &str) -> &'static str {
    let t = title.to_lowercase();
    if t.contains("dot app") {
        "package-x-generic-symbolic"
    } else if t.contains("link") {
        "insert-link-symbolic"
    } else if t.contains("terminal") {
        "utilities-terminal-symbolic"
    } else if t.starts_with("apps") {
        "dot-apps-symbolic"
    } else if t.contains("flatpak") || t.contains("extension") {
        "dot-addons-symbolic"
    } else if t.contains("safety") || t.contains("backup") {
        "security-high-symbolic"
    } else if t.contains("typography") {
        "font-x-generic-symbolic"
    } else if t.contains("saved") {
        "dot-cloud-up-symbolic"
    } else {
        "emblem-system-symbolic"
    }
}

/// "1 needs you", "3 need you", "All fine".
fn status(bad: usize) -> String {
    match bad {
        0 => "All fine".into(),
        1 => "1 needs you".into(),
        n => format!("{n} need you"),
    }
}

/// The page's heading for how many things need you. None when nothing does: then the
/// page has no heading, and starts with the tiles.
fn headline(bad: usize) -> Option<String> {
    match bad {
        0 => None,
        1 => Some("1 Thing Needs You".into()),
        n => Some(format!("{n} Things Need You")),
    }
}

pub(crate) struct Health {
    ui: Rc<Ui>,
    pub(crate) page: adw::NavigationPage,
    stack: gtk::Stack,
    spinner: adw::Spinner,
    /// The heading, how many checks are fine, and Fix All: only when something needs you.
    top: gtk::Box,
    headline: gtk::Label,
    summary: gtk::Label,
    fix_all: gtk::Button,
    /// Under Fix All: what it leaves for you to finish.
    fix_note: gtk::Label,
    /// Every problem, from every section, with its button.
    needs_box: gtk::Box,
    needs: gtk::ListBox,
    tiles: gtk::FlowBox,
    list_title: gtk::Label,
    list: gtk::ListBox,
    /// The picked section's title and checks, under the tiles.
    picked_box: gtk::Box,
    viewport: gtk::Viewport,
    sections: RefCell<Vec<Section>>,
    /// The section shown under the tiles, by title.
    picked: RefCell<Option<String>>,
    loading: Cell<bool>,
    /// The page shown while it checks: its sentence follows the mode.
    loading_page: adw::StatusPage,
    /// Asked again while it was checking: check once more after.
    again: Cell<bool>,
}

impl Health {
    pub(crate) fn new(ui: &Rc<Ui>) -> Rc<Health> {
        let headline = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .css_classes(["title-1"])
            .build();
        let summary = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .css_classes(["dim-label"])
            .build();
        let words_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(4)
            .hexpand(true)
            .valign(gtk::Align::Center)
            .build();
        words_box.append(&headline);
        words_box.append(&summary);
        let fix_all = gtk::Button::builder()
            .css_classes(["suggested-action", "pill"])
            .tooltip_text("Fixes everything that needs you, asking before each")
            .halign(gtk::Align::Center)
            .build();
        let fix_note = gtk::Label::builder()
            .css_classes(["caption", "dim-label"])
            .justify(gtk::Justification::Center)
            .build();
        let fix_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(4)
            .valign(gtk::Align::Center)
            .visible(false)
            .build();
        fix_box.append(&fix_all);
        fix_box.append(&fix_note);
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 16);
        top.append(&words_box);
        top.append(&fix_box);
        let needs = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build();
        let needs_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
        needs_box.append(
            &gtk::Label::builder()
                .label("Needs You")
                .xalign(0.0)
                .css_classes(["heading"])
                .build(),
        );
        needs_box.append(&needs);
        let tiles = gtk::FlowBox::builder()
            .homogeneous(true)
            .min_children_per_line(2)
            .max_children_per_line(4)
            .column_spacing(10)
            .row_spacing(10)
            .selection_mode(gtk::SelectionMode::None)
            .build();
        let all_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
        let all_words = gtk::Box::new(gtk::Orientation::Vertical, 2);
        all_words.append(
            &gtk::Label::builder()
                .label("All Checks")
                .xalign(0.0)
                .css_classes(["heading"])
                .build(),
        );
        all_words.append(
            &gtk::Label::builder()
                .label("Pick a section to see every check in it.")
                .xalign(0.0)
                .wrap(true)
                .css_classes(["dim-label"])
                .build(),
        );
        all_box.append(&all_words);
        all_box.append(&tiles);
        let list_title = gtk::Label::builder()
            .xalign(0.0)
            .css_classes(["title-4"])
            .build();
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build();
        let picked_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
        picked_box.append(&list_title);
        picked_box.append(&list);
        let body = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(24)
            .margin_top(24)
            .margin_bottom(32)
            .margin_start(12)
            .margin_end(12)
            .build();
        body.append(&top);
        body.append(&needs_box);
        body.append(&all_box);
        body.append(&picked_box);
        let viewport = gtk::Viewport::builder()
            .scroll_to_focus(true)
            .child(&adw::Clamp::builder().maximum_size(900).child(&body).build())
            .build();
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&viewport)
            .vexpand(true)
            .build();
        let loading = adw::StatusPage::builder()
            .title("Checking This Computer…")
            .description(loading_about(ui.mode()))
            .child(
                &adw::Spinner::builder()
                    .width_request(32)
                    .height_request(32)
                    .build(),
            )
            .build();
        let stack = gtk::Stack::new();
        stack.add_named(&loading, Some("loading"));
        stack.add_named(&scroll, Some("list"));
        let again = gtk::Button::builder()
            .icon_name("view-refresh-symbolic")
            .tooltip_text("Check Again")
            .build();
        let spinner = adw::Spinner::builder().visible(false).build();
        let header = adw::HeaderBar::new();
        header.pack_start(&again);
        header.pack_end(&spinner);
        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.set_content(Some(&stack));
        let page = adw::NavigationPage::builder()
            .title("Health")
            .tag("health")
            .child(&view)
            .build();
        let h = Rc::new(Health {
            ui: ui.clone(),
            page,
            stack,
            spinner,
            top: top.clone(),
            headline,
            summary,
            fix_all,
            fix_note,
            needs_box,
            needs,
            tiles,
            list_title,
            list,
            picked_box,
            viewport,
            sections: RefCell::default(),
            picked: RefCell::default(),
            loading: Cell::new(false),
            loading_page: loading,
            again: Cell::new(false),
        });
        again.connect_clicked(glib::clone!(
            #[weak]
            h,
            move |_| h.load()
        ));
        h.fix_all.connect_clicked(glib::clone!(
            #[weak]
            h,
            move |_| h.ui.start("fix")
        ));
        h
    }

    /// The checks' titles, for the sidebar's search.
    pub(crate) fn titles(&self) -> Vec<String> {
        let mode = self.ui.mode();
        self.sections
            .borrow()
            .iter()
            .flat_map(|s| s.checks.iter().filter(|c| shown(c, mode)))
            .map(|c| row_text(c, None, mode).title)
            .collect()
    }

    /// Shows the section that holds the check with this title (from the sidebar's search).
    pub(crate) fn reveal(self: &Rc<Self>, title: &str) {
        let mode = self.ui.mode();
        let found = self
            .sections
            .borrow()
            .iter()
            .find(|s| {
                s.checks
                    .iter()
                    .any(|c| shown(c, mode) && row_text(c, None, mode).title == title)
            })
            .map(|s| s.title.clone());
        if let Some(t) = found {
            *self.picked.borrow_mut() = Some(t);
            self.draw();
            self.show_list();
        }
    }

    /// Runs the check again (in the background), then shows what it found.
    pub(crate) fn load(self: &Rc<Self>) {
        if self.loading.replace(true) {
            self.again.set(true);
            return;
        }
        self.spinner.set_visible(true);
        self.loading_page
            .set_description(Some(loading_about(self.ui.mode())));
        let (tx, rx) = async_channel::unbounded();
        let paths = self.ui.paths.clone();
        std::thread::spawn(move || {
            check::run(
                &paths,
                &Collect(tx),
                &Root::new(false),
                &check::Options {
                    mode: check::Mode::Full,
                    can_ask: false,
                },
            );
        });
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = h)]
            self,
            async move {
                let mut events = Vec::new();
                while let Ok(e) = rx.recv().await {
                    events.push(e);
                }
                h.loading.set(false);
                h.spinner.set_visible(false);
                h.render(&events);
                if h.again.replace(false) {
                    h.load();
                }
            }
        ));
    }

    fn render(self: &Rc<Self>, events: &[Event]) {
        *self.sections.borrow_mut() = sections(events);
        self.draw_all();
    }

    /// Shows the last check again, without checking again: for when the window's mode
    /// changes. While the first check is still running there's nothing to show again: the
    /// page that says it's checking just changes its sentence to the mode's.
    pub(crate) fn redraw(self: &Rc<Self>) {
        if self.stack.visible_child_name().as_deref() == Some("loading") {
            self.loading_page
                .set_description(Some(loading_about(self.ui.mode())));
            return;
        }
        self.draw_all();
    }

    fn draw_all(self: &Rc<Self>) {
        let (ok, bad, note) = {
            let found = self.sections.borrow();
            let (ok, bad) = found.iter().fold((0, 0), |(ok, bad), s| {
                (ok + s.count(Mark::Ok), bad + s.count(Mark::Bad))
            });
            (ok, bad, fix_note(&found))
        };
        self.top.set_visible(bad > 0);
        self.headline.set_label(&headline(bad).unwrap_or_default());
        self.summary
            .set_label(&format!("{ok} of {} checks are fine.", ok + bad));
        self.fix_all.set_label(&format!("Fix All {bad}…"));
        self.fix_note.set_label(note.unwrap_or_default());
        self.fix_note.set_visible(note.is_some());
        if let Some(fix_box) = self.fix_all.parent() {
            fix_box.set_visible(bad > 1);
        }
        self.ui.set_badge("health", bad);
        self.draw();
        self.stack.set_visible_child_name("list");
    }

    /// What needs you, the tiles and the picked section's checks.
    fn draw(self: &Rc<Self>) {
        for list in [&self.needs, &self.list] {
            while let Some(child) = list.first_child() {
                list.remove(&child);
            }
        }
        while let Some(child) = self.tiles.first_child() {
            self.tiles.remove(&child);
        }
        let mode = self.ui.mode();
        let sections = self.sections.borrow();
        let mut needs = 0;
        for s in sections.iter() {
            for c in s
                .checks
                .iter()
                .filter(|c| c.mark == Mark::Bad && shown(c, mode))
            {
                self.needs.append(&self.row(c, Some(&s.title), mode));
                needs += 1;
            }
        }
        // What Plain hides still shows, as one quiet row.
        let hidden = hidden_problems(&sections, mode);
        if hidden > 0 {
            self.needs.append(&self.quiet_row(hidden));
        }
        self.needs_box.set_visible(needs > 0 || hidden > 0);
        let picked = pick(&sections, self.picked.borrow().as_deref());
        *self.picked.borrow_mut() = picked.map(|i| sections[i].title.clone());
        for (i, s) in sections.iter().enumerate() {
            let child = gtk::FlowBoxChild::builder()
                .focusable(false)
                .child(&self.tile(s, picked == Some(i), mode))
                .build();
            self.tiles.append(&child);
        }
        self.picked_box.set_visible(picked.is_some());
        let Some(s) = picked.map(|i| &sections[i]) else {
            self.list_title.set_label("");
            return;
        };
        self.list_title
            .set_label(&words::section_title(&s.title, mode));
        let order = |m: Mark| match m {
            Mark::Bad => 0,
            Mark::Info => 1,
            Mark::Ok => 2,
        };
        let mut checks: Vec<&Check> = s.checks.iter().filter(|c| shown(c, mode)).collect();
        checks.sort_by_key(|c| order(c.mark));
        for c in checks {
            self.list.append(&self.row(c, None, mode));
        }
        let hidden = hidden_problems(std::slice::from_ref(s), mode);
        if hidden > 0 {
            self.list.append(&self.quiet_row(hidden));
        }
    }

    /// Scrolls the picked section's checks into view, as they sit under the tiles: once
    /// GTK has laid out the new list (a low-priority idle runs after the frame's layout).
    fn show_list(self: &Rc<Self>) {
        glib::idle_add_local_full(
            glib::Priority::LOW,
            glib::clone!(
                #[weak(rename_to = h)]
                self,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    h.scroll_to_list();
                    glib::ControlFlow::Break
                }
            ),
        );
    }

    fn scroll_to_list(&self) {
        let (Some(content), Some(adj)) = (self.viewport.child(), self.viewport.vadjustment())
        else {
            return;
        };
        let Some(at) = self
            .picked_box
            .compute_point(&content, &gtk::graphene::Point::new(0.0, 0.0))
        else {
            return;
        };
        let top = (f64::from(at.y()) - 12.0).min(adj.upper() - adj.page_size());
        // Only when the list starts in the lower half of what's shown, or below it.
        if top > adj.value() + adj.page_size() * 0.5 {
            adj.set_value(top);
        }
    }

    /// A section's tile: its icon and name, how many of its checks are fine, and whether
    /// any need you. Clicking it shows its checks under the tiles; clicking it again hides them.
    fn tile(self: &Rc<Self>, s: &Section, on: bool, mode: Mode) -> gtk::Button {
        let name_in_mode = words::section_title(&s.title, mode);
        let bad = s.count(Mark::Bad);
        let image = gtk::Image::builder()
            .icon_name(icon(&s.title))
            .css_classes(["health-icon"])
            .build();
        if bad > 0 {
            image.add_css_class("bad");
        }
        // A short natural width, so four tiles fit on a line; a long name wraps.
        let name = gtk::Label::builder()
            .label(&name_in_mode)
            .xalign(0.0)
            .wrap(true)
            .max_width_chars(10)
            .hexpand(true)
            .css_classes(["heading"])
            .build();
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        head.append(&image);
        head.append(&name);
        let counted = s.counted();
        let score = gtk::Label::builder()
            .label(if counted == 0 {
                "—".to_string()
            } else {
                format!("{} / {counted}", s.count(Mark::Ok))
            })
            .xalign(0.0)
            .css_classes(["heading", "numeric"])
            .build();
        let chip = gtk::Label::builder()
            .label(status(bad))
            .halign(gtk::Align::Start)
            .valign(gtk::Align::Center)
            .css_classes(["status-chip", if bad > 0 { "warning" } else { "success" }])
            .build();
        let foot = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        foot.append(&score);
        foot.append(&chip);
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .build();
        content.append(&head);
        content.append(&foot);
        let button = gtk::Button::builder()
            .child(&content)
            .css_classes(["card", "health-tile"])
            .tooltip_text(format!("Show the checks in {name_in_mode}"))
            .build();
        button.update_property(&[gtk::accessible::Property::Label(&format!(
            "{}: {}",
            name_in_mode,
            status(bad)
        ))]);
        if on {
            button.add_css_class("on");
            button.update_state(&[gtk::accessible::State::Pressed(
                gtk::AccessibleTristate::True,
            )]);
        }
        let title = s.title.clone();
        button.connect_clicked(glib::clone!(
            #[weak(rename_to = h)]
            self,
            move |_| {
                let again = h.picked.borrow().as_deref() == Some(title.as_str());
                *h.picked.borrow_mut() = (!again).then(|| title.clone());
                h.draw();
                if !again {
                    h.show_list();
                }
            }
        ));
        button
    }

    /// A row for one thing the check looked at. A row that needs attention gets the button
    /// for the command that fixes it (else it says how); an optional one gets a quiet
    /// Set Up… button. `section`: the section it's in, said first (in Needs You). In Plain
    /// mode the technical text sits under Details, so the row opens.
    fn row(self: &Rc<Self>, c: &Check, section: Option<&str>, mode: Mode) -> gtk::Widget {
        let RowText {
            title,
            subtitle,
            details,
        } = row_text(c, section, mode);
        let (title, subtitle) = (
            glib::markup_escape_text(&title),
            glib::markup_escape_text(&subtitle.join("\n")),
        );
        let (mark, fix) = (c.mark, c.fix.as_deref());
        let button = fix.and_then(fix_button);
        let optional = mark == Mark::Info && fix.is_some();
        let (icon, class) = match mark {
            Mark::Ok => ("object-select-symbolic", "success"),
            Mark::Bad => ("dialog-warning-symbolic", "warning"),
            Mark::Info if optional => ("list-add-symbolic", "dim-label"),
            Mark::Info => ("dialog-information-symbolic", "dim-label"),
        };
        let image = gtk::Image::from_icon_name(icon);
        image.add_css_class(class);
        let suffix = button.filter(|_| mark != Mark::Ok).map(|(label, command)| {
            let b = gtk::Button::builder()
                .label(if optional { "Set Up…" } else { label })
                .valign(gtk::Align::Center)
                .build();
            if optional {
                b.add_css_class("flat");
            }
            b.connect_clicked(glib::clone!(
                #[weak(rename_to = h)]
                self,
                move |_| h.ui.start(command)
            ));
            b
        });
        let dim = mark == Mark::Info && !optional;
        if let Some(details) = details {
            let row = adw::ExpanderRow::builder()
                .title(title)
                .title_lines(0)
                .subtitle(subtitle)
                .subtitle_lines(0)
                .build();
            if dim {
                row.add_css_class("dim-label");
            }
            row.add_prefix(&image);
            if let Some(b) = &suffix {
                row.add_suffix(b);
            }
            row.add_row(
                &adw::ActionRow::builder()
                    .title("Details")
                    .subtitle(glib::markup_escape_text(&details))
                    .subtitle_lines(0)
                    .subtitle_selectable(true)
                    .build(),
            );
            return row.upcast();
        }
        let row = adw::ActionRow::builder()
            .title(title)
            .title_lines(0)
            .subtitle(subtitle)
            .subtitle_lines(0)
            .build();
        if dim {
            row.add_css_class("dim-label");
        }
        row.add_prefix(&image);
        if let Some(b) = &suffix {
            row.add_suffix(b);
        }
        row.upcast()
    }

    /// Plain mode's quiet line for the developer problems it hides, with the way to see them.
    fn quiet_row(self: &Rc<Self>, n: usize) -> adw::ActionRow {
        let row = adw::ActionRow::builder()
            .title(quiet_title(n))
            .css_classes(["dim-label"])
            .build();
        let b = gtk::Button::builder()
            .label("Show in Developer Mode")
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        b.connect_clicked(glib::clone!(
            #[weak(rename_to = h)]
            self,
            move |_| h.ui.set_mode(Mode::Developer)
        ));
        row.add_suffix(&b);
        row
    }
}

/// The button for a fix the check names: (label, command). None for fixes done by hand.
pub(crate) fn fix_button(fix: &str) -> Option<(&'static str, &'static str)> {
    Some(match fix {
        "dot install" => ("Fix", "install"),
        "dot apps" => ("Fix", "apps-setup"),
        "dot ssh" => ("Set Up…", "ssh"),
        "dot push" => ("Save", "push"),
        "dot pull" => ("Get Changes", "pull"),
        "dot upgrade --sources-only" => ("Switch On", "sources"),
        // Backups is off: opens it, to switch automatic backups on there.
        _ if fix.starts_with("open Backups") => ("Open Backups", "backups"),
        // A newer dot app is pinned: installs it (it asks for your password).
        _ if fix.ends_with("scripts/install-app.sh") => ("Update…", "app-update"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        Check, Mark, RowText, fix_button, fix_note, headline, hidden_problems, pick, quiet_title,
        row_text, row_text_for, sections, status,
    };
    use crate::mode::Mode;
    use crate::words;
    use dot_core::plain::is_plain;
    use dot_core::ui::Event;

    fn check(mark: Mark, text: &str) -> Event {
        Event::Check {
            mark,
            text: text.into(),
            why: None,
            plain_why: None,
            fix: None,
            plain: String::new(),
            plain_fix: None,
            dev: false,
        }
    }

    #[test]
    fn the_check_as_sections() {
        let events = vec![
            Event::Section("Config links".into()),
            check(Mark::Ok, "all config files linked"),
            check(Mark::Info, "1 backup(s) of files the dotfiles replaced"),
            Event::Section("Apps and system jobs (dot apps)".into()),
            check(Mark::Ok, "Steam"),
            check(Mark::Bad, "weekly automatic updates"),
            Event::Section("Nothing here".into()),
        ];
        let s = sections(&events);
        assert_eq!(s.len(), 2, "a section with no checks isn't shown");
        assert_eq!(s[0].title, "Config Links");
        assert_eq!(s[1].title, "Apps and System Jobs", "(dot apps) is dropped");
        assert_eq!(
            (s[0].count(Mark::Ok), s[0].counted()),
            (1, 1),
            "notes don't count"
        );
        assert_eq!((s[1].count(Mark::Bad), s[1].counted()), (1, 2));
        // No section is open until you pick one (Needs You lists the problems), and the
        // one you picked stays picked while it's there.
        assert_eq!(pick(&s, None), None);
        assert_eq!(pick(&s, Some("Config Links")), Some(0));
        assert_eq!(pick(&s, Some("Gone")), None);
        assert_eq!(pick(&[], None), None);
        assert_eq!(fix_note(&s), None);
        let backups = vec![
            Event::Section("Safety".into()),
            Event::Check {
                mark: Mark::Bad,
                text: "automatic backups are off".into(),
                why: None,
                plain_why: None,
                fix: Some("open Backups: turn on Back Up Automatically".into()),
                plain: String::new(),
                plain_fix: None,
                dev: false,
            },
        ];
        assert_eq!(
            fix_note(&sections(&backups)),
            Some("Backups you turn on yourself")
        );
    }

    fn check_with(mark: Mark, text: &str, plain: &str, dev: bool) -> Check {
        Check {
            mark,
            text: text.into(),
            why: Some("Why it matters.".into()),
            plain_why: None,
            fix: Some("dot install".into()),
            plain: plain.into(),
            plain_fix: None,
            dev,
        }
    }

    fn found(mark: Mark, text: &str, plain: &str, dev: bool) -> Vec<Event> {
        vec![
            Event::Section("Terminal tools".into()),
            Event::Check {
                mark,
                text: text.into(),
                why: None,
                plain_why: None,
                fix: None,
                plain: plain.into(),
                plain_fix: None,
                dev,
            },
        ]
    }

    #[test]
    fn developer_rows_read_as_today() {
        let long =
            "snapshots out of date: apps/qBittorrent (gone), desktop-settings.dconf, dock.txt";
        let mut c = check_with(Mark::Bad, long, "Some saved settings are old", false);
        c.fix = Some("restart".into());
        let t = row_text(&c, Some("Config Links"), Mode::Developer);
        assert_eq!(t.title, words::split(long).0);
        assert_eq!(
            t.subtitle,
            vec![
                "Config Links · Why it matters.".to_string(),
                "apps/qBittorrent (gone), desktop-settings.dconf, dock.txt".into(),
                "Fix: restart".into(),
            ]
        );
        assert_eq!(t.details, None);
    }

    #[test]
    fn a_command_page_says_every_fix_in_developer() {
        // A note you may set up has a fix, no button on a command's page: main said it.
        let mut c = check_with(Mark::Info, "commits aren't signed", "Not signed", false);
        c.fix = Some("dot ssh".into());
        let t = row_text_for(&c, None, Mode::Developer, true);
        assert_eq!(
            t.subtitle,
            vec![
                "Why it matters.".to_string(),
                "Fix: “SSH and Signing”".into()
            ]
        );
        // Health's rows keep theirs to the rows with no button.
        assert_eq!(
            row_text(&c, None, Mode::Developer).subtitle,
            vec!["Why it matters.".to_string()]
        );
        // A button's fix on a ✘ row is said on a command's page too.
        let c = check_with(Mark::Bad, "fonts missing", "Fonts are missing", false);
        assert_eq!(
            row_text_for(&c, None, Mode::Developer, true).subtitle,
            vec![
                "Why it matters.".to_string(),
                "Fix: “Configs and Desktop”".into()
            ]
        );
    }

    #[test]
    fn plain_shows_the_plain_why_and_developer_the_original() {
        let mut c = check_with(Mark::Bad, "x", "X is off", false);
        c.why = Some("Your dotfiles set it up.".into());
        c.plain_why = Some("Your saved list includes it.".into());
        assert_eq!(
            row_text(&c, None, Mode::Plain).subtitle,
            vec!["Your saved list includes it.".to_string()]
        );
        assert_eq!(
            row_text(&c, None, Mode::Developer).subtitle[0],
            "Your dotfiles set it up."
        );
    }

    #[test]
    fn plain_rows_use_plain_words() {
        let text = "some config files aren't linked";
        let mut c = check_with(
            Mark::Bad,
            text,
            "Some settings files aren't in place",
            false,
        );
        assert_eq!(
            row_text(&c, Some("Config links"), Mode::Plain),
            RowText {
                title: "Some settings files aren't in place".into(),
                subtitle: vec!["Your Settings Files · Why it matters.".into()],
                details: Some(text.into()),
            }
        );
        c.fix = Some("restart".into());
        c.plain_fix = Some("Restart the computer".into());
        let t = row_text(&c, Some("Config links"), Mode::Plain);
        assert_eq!(
            t.subtitle.last().map(String::as_str),
            Some("Restart the computer")
        );
        assert!(
            t.details
                .is_some_and(|d| d.contains(text) && d.contains("restart"))
        );
    }

    #[test]
    fn plain_hides_dev_problems_but_counts_them() {
        let mut events = found(
            Mark::Bad,
            "cargo-deb is missing",
            "Developer tools are missing",
            true,
        );
        events.push(check(Mark::Bad, "bat is missing"));
        let s = sections(&events);
        assert_eq!(hidden_problems(&s, Mode::Plain), 1);
        assert_eq!(hidden_problems(&s, Mode::Developer), 0);
        let bad: usize = s.iter().map(|s| s.count(Mark::Bad)).sum();
        assert_eq!(bad, 2, "the hidden row counts");
    }

    #[test]
    fn only_a_dev_problem() {
        let s = sections(&found(
            Mark::Bad,
            "cargo-deb is missing",
            "Developer tools are missing",
            true,
        ));
        let bad: usize = s.iter().map(|s| s.count(Mark::Bad)).sum();
        assert_eq!(headline(bad).as_deref(), Some("1 Thing Needs You"));
        assert_eq!(hidden_problems(&s, Mode::Plain), 1);
    }

    #[test]
    fn quiet_titles() {
        assert_eq!(quiet_title(1), "1 developer item needs you");
        assert_eq!(quiet_title(2), "2 developer items need you");
    }

    #[test]
    fn every_section_has_a_plain_name() {
        let source = include_str!("../../dot-core/src/check.rs");
        let mut n = 0;
        for part in source.split("f.section(\"").skip(1) {
            let title = part.split('"').next().unwrap_or_default();
            let plain = words::section_title(title, Mode::Plain);
            assert!(is_plain(&plain), "{title}: {plain}");
            assert_ne!(
                plain,
                words::section_title(title, Mode::Developer),
                "{title}"
            );
            n += 1;
        }
        assert_eq!(n, 8);
        assert_eq!(
            words::section_title("Config links", Mode::Plain),
            "Your Settings Files"
        );
    }

    #[test]
    fn the_words() {
        assert_eq!(status(0), "All fine");
        assert_eq!(status(1), "1 needs you");
        assert_eq!(status(3), "3 need you");
        assert_eq!(headline(0), None);
        assert_eq!(headline(1).as_deref(), Some("1 Thing Needs You"));
        assert_eq!(headline(7).as_deref(), Some("7 Things Need You"));
    }

    #[test]
    fn the_fixes_with_buttons() {
        assert_eq!(fix_button("dot install"), Some(("Fix", "install")));
        assert_eq!(
            fix_button("dot upgrade --sources-only"),
            Some(("Switch On", "sources"))
        );
        assert_eq!(
            fix_button("bash ~/code/github/dotfiles/scripts/install-app.sh"),
            Some(("Update…", "app-update"))
        );
        assert_eq!(
            fix_button("open Backups: connect where to back up (Google Drive), then dot push"),
            Some(("Open Backups", "backups"))
        );
        assert_eq!(fix_button("restart; with Secure Boot, enrol the key"), None);
    }
}
