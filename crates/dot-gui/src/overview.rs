//! The Overview: one big icon and one sentence for where the dotfiles and the notes stand
//! against GitHub, the one button that fits (Get Changes while GitHub has something new,
//! then Review and Save… while anything is unsaved, none when everything is saved), and
//! round buttons for Apps, Add-ons, Health, VS Code and GitHub. When GitHub can't be reached, a
//! yellow bar says so (what's shown is what this computer last heard), with a plain Try Again.
//! A newer dot app pinned is a quiet row under the round buttons: the big button stays the
//! only blue one.

use crate::{Ui, words};
use adw::prelude::*;
use dot_core::repo::{self, State, Status};
use gtk::glib;
use std::cell::Cell;
use std::rc::Rc;

pub(crate) struct Overview {
    pub(crate) page: adw::NavigationPage,
    /// GitHub couldn't be reached: a yellow bar under the header.
    offline: gtk::Box,
    /// A newer dot app is pinned: a row under the round buttons that offers to install it.
    update: gtk::ListBox,
    update_row: adw::ActionRow,
    spinner: adw::Spinner,
    icon_box: gtk::Box,
    icon: gtk::Image,
    title: gtk::Label,
    about: gtk::Label,
    button: gtk::Button,
    /// What the button does: "pull", "push".
    step: Cell<&'static str>,
    /// The notes' folder: which repo is which.
    vault: std::path::PathBuf,
}

impl Overview {
    pub(crate) fn new(ui: &Rc<Ui>) -> Rc<Overview> {
        let icon = gtk::Image::builder().pixel_size(64).build();
        let icon_box = gtk::Box::builder()
            .halign(gtk::Align::Center)
            .css_classes(["status-icon"])
            .build();
        icon.set_hexpand(true);
        icon.set_vexpand(true);
        icon_box.append(&icon);
        let title = gtk::Label::builder()
            .wrap(true)
            .justify(gtk::Justification::Center)
            .css_classes(["hero-title"])
            .margin_top(28)
            .build();
        let about = gtk::Label::builder()
            .wrap(true)
            .justify(gtk::Justification::Center)
            .css_classes(["dim-label", "hero-about"])
            .margin_top(10)
            .build();
        let button = gtk::Button::builder()
            .halign(gtk::Align::Center)
            .margin_top(26)
            .css_classes(["pill", "suggested-action", "hero-button"])
            .visible(false)
            .build();
        let round = gtk::Box::builder()
            .spacing(8)
            .halign(gtk::Align::Center)
            .homogeneous(true)
            .margin_top(56)
            .build();
        let body = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .valign(gtk::Align::Start)
            .margin_top(64)
            .margin_bottom(28)
            .margin_start(12)
            .margin_end(12)
            .build();
        body.append(&icon_box);
        body.append(&title);
        body.append(&about);
        body.append(&button);
        body.append(&round);
        let update_row = adw::ActionRow::builder()
            .title_lines(0)
            .subtitle("Installing it asks for your password.")
            .build();
        update_row.add_prefix(&gtk::Image::from_icon_name(
            "software-update-available-symbolic",
        ));
        let update_button = gtk::Button::builder()
            .label("Update…")
            .valign(gtk::Align::Center)
            .build();
        update_button.connect_clicked(glib::clone!(
            #[weak]
            ui,
            move |_| ui.start("app-update")
        ));
        update_row.add_suffix(&update_button);
        let update = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .margin_top(32)
            .visible(false)
            .build();
        update.append(&update_row);
        body.append(&update);
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&adw::Clamp::builder().maximum_size(560).child(&body).build())
            .vexpand(true)
            .build();
        // A problem, so yellow, and its button plain: not news, and not the next step.
        let offline = gtk::Box::builder()
            .spacing(12)
            .halign(gtk::Align::Fill)
            .css_classes(["offline-bar"])
            .visible(false)
            .build();
        let offline_text = gtk::Box::builder()
            .spacing(12)
            .halign(gtk::Align::Center)
            .hexpand(true)
            .build();
        let offline_icon = gtk::Image::from_icon_name("network-offline-symbolic");
        offline_icon.add_css_class("warning");
        offline_text.append(&offline_icon);
        offline_text.append(
            &gtk::Label::builder()
                .label("Couldn't reach GitHub: what you see is what this computer last heard")
                .wrap(true)
                .build(),
        );
        offline_text.append(
            &gtk::Button::builder()
                .label("Try Again")
                .valign(gtk::Align::Center)
                .action_name("win.refresh")
                .build(),
        );
        offline.append(&offline_text);
        let spinner = adw::Spinner::builder()
            .tooltip_text("Asking GitHub what's new…")
            .visible(false)
            .build();
        let refresh = gtk::Button::builder()
            .icon_name("view-refresh-symbolic")
            .tooltip_text("Ask GitHub Again")
            .action_name("win.refresh")
            .build();
        let header = adw::HeaderBar::new();
        header.pack_start(&refresh);
        header.pack_end(&spinner);
        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.add_top_bar(&offline);
        view.set_content(Some(&scroll));
        let page = adw::NavigationPage::builder()
            .title("Overview")
            .tag("overview")
            .child(&view)
            .build();
        let o = Rc::new(Overview {
            page,
            offline,
            update,
            update_row,
            spinner,
            icon_box,
            icon,
            title,
            about,
            button,
            step: Cell::new("push"),
            vault: ui.paths.vault.clone(),
        });
        o.button.connect_clicked(glib::clone!(
            #[weak]
            ui,
            #[weak]
            o,
            move |_| ui.start(o.step.get())
        ));
        type Run = fn(&Rc<Ui>);
        // Apps and Add-ons have no count: what needs doing shows on Health.
        let buttons: [(&str, &str, Option<&'static str>, Run); 5] = [
            ("Apps", "dot-round-apps-symbolic", None, |ui| {
                ui.show_page("apps");
            }),
            ("Add-ons", "dot-round-addons-symbolic", None, |ui| {
                ui.show_page("addons");
            }),
            (
                "Health",
                "dot-round-health-symbolic",
                Some("health"),
                |ui| {
                    ui.show_page("health");
                },
            ),
            ("VS Code", "dot-round-code-symbolic", None, |ui| ui.edit()),
            ("GitHub", "dot-round-github-symbolic", None, |ui| {
                ui.open_github()
            }),
        ];
        for (label, icon, badge, run) in buttons {
            let b = gtk::Button::builder()
                .child(&gtk::Image::builder().icon_name(icon).pixel_size(24).build())
                .tooltip_text(label)
                .halign(gtk::Align::Center)
                .css_classes(["round-button"])
                .build();
            if label == "GitHub" {
                b.set_tooltip_text(Some(crate::WEBSITE));
            }
            b.connect_clicked(glib::clone!(
                #[weak]
                ui,
                move |_| run(&ui)
            ));
            let overlay = gtk::Overlay::builder()
                .child(&b)
                .halign(gtk::Align::Center)
                .build();
            if let Some(page) = badge {
                let count = ui.badge(page);
                count.set_halign(gtk::Align::End);
                count.set_valign(gtk::Align::Start);
                count.add_css_class("round-badge");
                overlay.add_overlay(&count);
            }
            let item = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(10)
                .width_request(96)
                .build();
            item.append(&overlay);
            item.append(
                &gtk::Label::builder()
                    .label(label)
                    .css_classes(["round-label"])
                    .build(),
            );
            round.append(&item);
        }
        o.show(&[], Some(true));
        o.title.set_label("Looking…");
        o.about.set_label("Asking GitHub what's new");
        o
    }

    /// A newer dot app pinned than this one, (installed, pinned): the row that offers it.
    pub(crate) fn show_update(&self, update: Option<&(String, String)>) {
        if let Some((installed, pinned)) = update {
            self.update_row
                .set_title(&format!("Dotfiles {pinned} is ready (this is {installed})"));
        }
        self.update.set_visible(update.is_some());
    }

    /// The spinner, while GitHub is asked.
    pub(crate) fn checking(&self, on: bool) {
        self.spinner.set_visible(on);
    }

    /// Where things stand: the big icon, the sentence, and the button that fits. `reached`:
    /// whether GitHub answered (None: it wasn't asked this time).
    pub(crate) fn show(&self, statuses: &[Status], reached: Option<bool>) {
        self.spinner.set_visible(false);
        if let Some(reached) = reached {
            self.offline.set_visible(!reached);
        }
        let what = |s: &Status| {
            if s.dir == self.vault {
                "your notes"
            } else {
                "your dotfiles"
            }
        };
        let behind: Vec<String> = statuses
            .iter()
            .filter_map(|s| match s.state {
                State::Behind(n) => Some(format!(
                    "{n} new commit{} for {}",
                    if n == 1 { "" } else { "s" },
                    what(s)
                )),
                _ => None,
            })
            .collect();
        let unsaved: Vec<String> = statuses
            .iter()
            .filter(|s| s.unsaved || matches!(s.state, State::Unsaved(_) | State::Ahead(_)))
            .map(|s| match s.state {
                State::Unsaved(_) | State::Ahead(_) => format!("{} in {}", s.summary(), what(s)),
                _ => format!("changes in {}", what(s)),
            })
            .collect();
        for class in ["behind", "unsaved", "saved"] {
            self.icon_box.remove_css_class(class);
        }
        let (class, icon, title, about, step): (_, _, _, String, Option<(&'static str, &str)>) =
            match repo::next_step(statuses) {
                "pull" => (
                    "behind",
                    "dot-cloud-down-symbolic",
                    "New on GitHub",
                    if unsaved.is_empty() {
                        behind.join(" · ")
                    } else {
                        format!("{} · then save your changes", behind.join(" · "))
                    },
                    Some(("pull", "Get Changes")),
                ),
                "push" => (
                    "unsaved",
                    "dot-cloud-up-symbolic",
                    "Not saved yet",
                    words::sentence(&unsaved.join(" · ")),
                    Some(("push", "Review and Save…")),
                ),
                _ => (
                    "saved",
                    "dot-done-symbolic",
                    "Everything is on GitHub",
                    "Your dotfiles and notes are saved".into(),
                    None,
                ),
            };
        self.icon_box.add_css_class(class);
        self.icon.set_icon_name(Some(icon));
        self.title.set_label(title);
        self.about.set_label(&about);
        match step {
            Some((step, label)) => {
                self.step.set(step);
                self.button.set_label(label);
                self.button.set_visible(true);
            }
            None => self.button.set_visible(false),
        }
    }
}
