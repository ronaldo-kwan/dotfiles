//! The Health page: the health check (dot check), run in the background when the window
//! opens and after each command, without fixing anything. First "Needs You": every problem
//! from every section in one list, each with its section, why it matters and the button
//! that fixes it (the command it names), so nothing that needs you is out of sight. Under
//! it, "All Checks": a small tile for each section, with how many of its checks are fine
//! and whether any need you; picking one shows all its checks under the tiles (picking it
//! again hides them). Optional things (signed commits) say so, with a button to set them
//! up, and don't count. "Fix All N…" runs the fixes, asking before each, on a page of
//! their own; when one of them only opens an app for you to finish in (Backups), it says so.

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
struct Check {
    mark: Mark,
    text: String,
    /// For a problem, why it matters.
    why: Option<String>,
    fix: Option<String>,
    /// Its title, as the row and the search show it.
    title: String,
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
                fix,
            } => {
                if out.is_empty() {
                    out.push(Section {
                        title: "Checks".into(),
                        checks: Vec::new(),
                    });
                }
                let title = words::split(text).0;
                if let Some(s) = out.last_mut() {
                    s.checks.push(Check {
                        mark: *mark,
                        text: text.clone(),
                        why: why.clone(),
                        fix: fix.clone(),
                        title,
                    });
                }
            }
            _ => {}
        }
    }
    out.retain(|s| !s.checks.is_empty());
    out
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
            .description("Is it still set up the way the dotfiles say?")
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
        self.sections
            .borrow()
            .iter()
            .flat_map(|s| s.checks.iter().map(|c| c.title.clone()))
            .collect()
    }

    /// Shows the section that holds the check with this title (from the sidebar's search).
    pub(crate) fn reveal(self: &Rc<Self>, title: &str) {
        let found = self
            .sections
            .borrow()
            .iter()
            .find(|s| s.checks.iter().any(|c| c.title == title))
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
        let found = sections(events);
        let (ok, bad) = found.iter().fold((0, 0), |(ok, bad), s| {
            (ok + s.count(Mark::Ok), bad + s.count(Mark::Bad))
        });
        let note = fix_note(&found);
        *self.sections.borrow_mut() = found;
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
        let sections = self.sections.borrow();
        let mut needs = 0;
        for s in sections.iter() {
            for c in s.checks.iter().filter(|c| c.mark == Mark::Bad) {
                let (row, _) = self.row(
                    c.mark,
                    &c.text,
                    c.why.as_deref(),
                    c.fix.as_deref(),
                    Some(&s.title),
                );
                self.needs.append(&row);
                needs += 1;
            }
        }
        self.needs_box.set_visible(needs > 0);
        let picked = pick(&sections, self.picked.borrow().as_deref());
        *self.picked.borrow_mut() = picked.map(|i| sections[i].title.clone());
        for (i, s) in sections.iter().enumerate() {
            let child = gtk::FlowBoxChild::builder()
                .focusable(false)
                .child(&self.tile(s, picked == Some(i)))
                .build();
            self.tiles.append(&child);
        }
        self.picked_box.set_visible(picked.is_some());
        let Some(s) = picked.map(|i| &sections[i]) else {
            self.list_title.set_label("");
            return;
        };
        self.list_title.set_label(&s.title);
        let order = |m: Mark| match m {
            Mark::Bad => 0,
            Mark::Info => 1,
            Mark::Ok => 2,
        };
        let mut checks: Vec<&Check> = s.checks.iter().collect();
        checks.sort_by_key(|c| order(c.mark));
        for c in checks {
            let (row, _) = self.row(c.mark, &c.text, c.why.as_deref(), c.fix.as_deref(), None);
            self.list.append(&row);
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
    fn tile(self: &Rc<Self>, s: &Section, on: bool) -> gtk::Button {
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
            .label(&s.title)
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
            .tooltip_text(format!("Show the checks in {}", s.title))
            .build();
        button.update_property(&[gtk::accessible::Property::Label(&format!(
            "{}: {}",
            s.title,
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

    /// A row for one thing the check looked at, and its title. A row that needs attention
    /// gets the button for the command that fixes it (else it says how); an optional one
    /// gets a quiet Set Up… button. `section`: the section it's in, said first (in Needs You).
    fn row(
        self: &Rc<Self>,
        mark: Mark,
        text: &str,
        why: Option<&str>,
        fix: Option<&str>,
        section: Option<&str>,
    ) -> (adw::ActionRow, String) {
        let (title, list) = words::split(text);
        let button = fix.and_then(fix_button);
        let how = match (mark, fix, button) {
            (Mark::Bad, Some(f), None) => Some(format!("Fix: {}", words::commands(f))),
            _ => None,
        };
        // Its section and why it matters first, then what the check listed, then how to fix
        // it by hand.
        let first = match (section, why) {
            (Some(s), Some(w)) => Some(format!("{s} · {w}")),
            (Some(s), None) => Some(s.to_owned()),
            (None, w) => w.map(str::to_owned),
        };
        let subtitle: Vec<String> = first.into_iter().chain(list).chain(how).collect();
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&title))
            .title_lines(0)
            .subtitle(glib::markup_escape_text(&subtitle.join("\n")))
            .subtitle_lines(0)
            .build();
        let optional = mark == Mark::Info && fix.is_some();
        let (icon, class) = match mark {
            Mark::Ok => ("object-select-symbolic", "success"),
            Mark::Bad => ("dialog-warning-symbolic", "warning"),
            Mark::Info if optional => ("list-add-symbolic", "dim-label"),
            Mark::Info => ("dialog-information-symbolic", "dim-label"),
        };
        if mark == Mark::Info && !optional {
            row.add_css_class("dim-label");
        }
        let image = gtk::Image::from_icon_name(icon);
        image.add_css_class(class);
        row.add_prefix(&image);
        if let Some((label, command)) = button
            && mark != Mark::Ok
        {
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
            row.add_suffix(&b);
        }
        (row, title)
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
    use super::{Mark, fix_button, fix_note, headline, pick, sections, status};
    use dot_core::ui::Event;

    fn check(mark: Mark, text: &str) -> Event {
        Event::Check {
            mark,
            text: text.into(),
            why: None,
            fix: None,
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
                fix: Some("open Backups: turn on Back Up Automatically".into()),
            },
        ];
        assert_eq!(
            fix_note(&sections(&backups)),
            Some("Backups you turn on yourself")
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
