//! The Health page: the health check (dot check), run in the background when the window
//! opens and after each command, without fixing anything. A group for each of its
//! sections, a row for each thing it looked at, and on a row that needs attention the
//! button that fixes it (the command it names). Optional things (signed commits) say so,
//! with a button to set them up, and don't count. "Fix N…" in the header runs the fixes,
//! asking before each, on a page of their own.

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

pub(crate) struct Health {
    ui: Rc<Ui>,
    pub(crate) page: adw::NavigationPage,
    stack: gtk::Stack,
    spinner: adw::Spinner,
    summary: gtk::Label,
    progress: gtk::ProgressBar,
    groups: gtk::Box,
    fix_all: gtk::Button,
    /// Every row's title, for the sidebar's search.
    titles: RefCell<Vec<String>>,
    loading: Cell<bool>,
    /// Asked again while it was checking: check once more after.
    again: Cell<bool>,
}

impl Health {
    pub(crate) fn new(ui: &Rc<Ui>) -> Rc<Health> {
        let summary = gtk::Label::builder()
            .xalign(0.0)
            .css_classes(["heading"])
            .build();
        let progress = gtk::ProgressBar::builder().margin_top(6).build();
        let top = gtk::Box::new(gtk::Orientation::Vertical, 0);
        top.append(&summary);
        top.append(&progress);
        let groups = gtk::Box::new(gtk::Orientation::Vertical, 24);
        let body = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(24)
            .margin_top(24)
            .margin_bottom(24)
            .margin_start(12)
            .margin_end(12)
            .build();
        body.append(&top);
        body.append(&groups);
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&adw::Clamp::builder().maximum_size(760).child(&body).build())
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
        let fix_all = gtk::Button::builder()
            .css_classes(["suggested-action"])
            .tooltip_text("Fixes what needs attention, asking before each")
            .visible(false)
            .build();
        let header = adw::HeaderBar::new();
        header.pack_start(&again);
        header.pack_end(&fix_all);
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
            summary,
            progress,
            groups,
            fix_all,
            titles: RefCell::default(),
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

    /// The rows' titles, for the sidebar's search.
    pub(crate) fn titles(&self) -> Vec<String> {
        self.titles.borrow().clone()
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
        while let Some(child) = self.groups.first_child() {
            self.groups.remove(&child);
        }
        let mut titles = Vec::new();
        let (mut ok, mut bad) = (0, 0);
        let mut group: Option<(adw::PreferencesGroup, usize, usize)> = None;
        let finish = |g: Option<(adw::PreferencesGroup, usize, usize)>| {
            if let Some((g, ok, all)) = g
                && all > 0
            {
                g.set_header_suffix(Some(
                    &gtk::Label::builder()
                        .label(format!("{ok} of {all}"))
                        .css_classes(["dim-label", "numeric"])
                        .build(),
                ));
            }
        };
        for e in events {
            match e {
                Event::Section(title) => {
                    finish(group.take());
                    let title = match title.rsplit_once(" (dot ") {
                        Some((what, _)) if title.ends_with(')') => what,
                        _ => title,
                    };
                    let g = adw::PreferencesGroup::builder()
                        .title(glib::markup_escape_text(&words::title(title)))
                        .build();
                    self.groups.append(&g);
                    group = Some((g, 0, 0));
                }
                Event::Check { mark, text, fix } => {
                    let (row, title) = self.row(*mark, text, fix.as_deref());
                    titles.push(title);
                    let (g, g_ok, g_all) = group.get_or_insert_with(|| {
                        let g = adw::PreferencesGroup::new();
                        self.groups.append(&g);
                        (g, 0, 0)
                    });
                    g.add(&row);
                    match mark {
                        Mark::Ok => {
                            ok += 1;
                            *g_ok += 1;
                            *g_all += 1;
                        }
                        Mark::Bad => {
                            bad += 1;
                            *g_all += 1;
                        }
                        Mark::Info => {}
                    }
                }
                _ => {}
            }
        }
        finish(group);
        *self.titles.borrow_mut() = titles;
        let all = ok + bad;
        self.summary.set_label(&if bad == 0 {
            format!("All good: {ok} of {all} set up")
        } else {
            format!(
                "{ok} of {all} set up · {bad} need{} attention",
                if bad == 1 { "s" } else { "" }
            )
        });
        self.progress.set_fraction(if all == 0 {
            1.0
        } else {
            ok as f64 / all as f64
        });
        self.fix_all.set_label(&format!("Fix {bad}…"));
        self.fix_all.set_visible(bad > 0);
        self.ui.set_badge("health", bad);
        self.stack.set_visible_child_name("list");
    }

    /// A row for one thing the check looked at, and its title. A row that needs attention
    /// gets the button for the command that fixes it (else it says how); an optional one
    /// gets a quiet Set Up… button.
    fn row(self: &Rc<Self>, mark: Mark, text: &str, fix: Option<&str>) -> (adw::ActionRow, String) {
        let (title, list) = words::split(text);
        let button = fix.and_then(fix_button);
        let how = match (mark, fix, button) {
            (Mark::Bad, Some(f), None) => Some(format!("Fix: {}", words::commands(f))),
            _ => None,
        };
        let subtitle: Vec<String> = list.into_iter().chain(how).collect();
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
fn fix_button(fix: &str) -> Option<(&'static str, &'static str)> {
    Some(match fix {
        "dot install" => ("Fix", "install"),
        "dot apps" => ("Fix", "apps-setup"),
        "dot ssh" => ("Set Up…", "ssh"),
        "dot push" => ("Save", "push"),
        "dot pull" => ("Get Changes", "pull"),
        "dot upgrade --sources-only" => ("Switch On", "sources"),
        // A newer dot app is pinned: installs it (it asks for your password).
        _ if fix.ends_with("scripts/install-app.sh") => ("Update…", "app-update"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::fix_button;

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
        assert_eq!(fix_button("restart; with Secure Boot, enrol the key"), None);
    }
}
