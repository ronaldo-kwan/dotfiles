//! The Overview: one big icon and one sentence for where the dotfiles and the notes stand
//! against GitHub, the one button that fits (Get Changes while GitHub has something new,
//! then Review and Save… while anything is unsaved, none when everything is saved), and
//! round buttons for Apps, Add-ons, Health, VS Code and GitHub. Plain mode says "your
//! settings" and "new changes from your other computers", and has no VS Code or GitHub
//! button (the yellow bar's words change too). When GitHub can't be reached, a
//! yellow bar says so (what's shown is what this computer last heard), with a plain Try Again.
//! A newer dot app pinned is a quiet row under the round buttons: the big button stays the
//! only blue one. Under the big button, once Health has checked, a This Computer card: a
//! bar for how many checks are fine, how many problems are important and how many can wait
//! (leaving out what the big button already offers), and Open Health.

use crate::health::Tally;
use crate::mode::Mode;
use crate::{Ui, words};
use adw::prelude::*;
use dot_core::repo::{self, State, Status};
use dot_core::ui::Rank;
use gtk::glib;
use std::cell::{Cell, RefCell};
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
    /// The yellow bar's sentence.
    offline_label: gtk::Label,
    /// The round buttons only a developer uses (VS Code, GitHub): hidden in Plain.
    developer_items: RefCell<Vec<gtk::Widget>>,
    /// The window, for the mode the words are in.
    ui: std::rc::Weak<Ui>,
    /// This Computer: hidden until Health has checked once.
    computer: gtk::Box,
    computer_count: gtk::Label,
    computer_bar: gtk::ProgressBar,
    computer_icon: gtk::Image,
    computer_line: gtk::Label,
    /// What Health found last.
    tally: RefCell<Option<Tally>>,
    /// The last statuses shown, to draw the sentences again when the mode changes. None
    /// until GitHub has answered once: until then the page says it's looking, and a
    /// change of mode leaves it so.
    statuses: RefCell<Option<Vec<Status>>>,
}

/// Which repo it is, in words: the notes, or the dotfiles (Plain: "your settings").
fn what(s: &Status, vault: &std::path::Path, mode: Mode) -> &'static str {
    match (s.dir == vault, mode) {
        (true, _) => "your notes",
        (false, Mode::Plain) => "your settings",
        (false, Mode::Developer) => "your dotfiles",
    }
}

/// The This Computer card's line, its icon and the icon's class: how many problems are
/// important and how many can wait.
pub(crate) fn computer_line(important: usize, wait: usize) -> (String, &'static str, &'static str) {
    let things = |n: usize| match n {
        1 => "1 thing".to_owned(),
        n => format!("{n} things"),
    };
    match (important, wait) {
        (0, 0) => (
            "Everything on this computer is fine".into(),
            "object-select-symbolic",
            "success",
        ),
        (0, w) => (
            format!("Nothing urgent: {} can wait", things(w)),
            "dialog-information-symbolic",
            "accent",
        ),
        (i, w) => (
            format!(
                "{i} important thing{}{}",
                if i == 1 { "" } else { "s" },
                if w > 0 {
                    format!(", {w} can wait")
                } else {
                    String::new()
                }
            ),
            "dialog-warning-symbolic",
            "warning",
        ),
    }
}

/// How many problems the card counts, (important, can wait): all Health shows, but not
/// the ones the big button offers (`github`: it offers Save or Get Changes).
pub(crate) fn computer_counts(t: &Tally, github: bool) -> (usize, usize) {
    let counted = t.problems.iter().filter(|(_, step)| !(github && *step));
    let important = counted
        .clone()
        .filter(|(r, _)| *r == Rank::Important)
        .count();
    (important, counted.count() - important)
}

/// The sentence when everything is saved.
pub(crate) fn saved_sentence(mode: Mode) -> &'static str {
    match mode {
        Mode::Plain => "Your settings and notes are saved",
        Mode::Developer => "Your dotfiles and notes are saved",
    }
}

/// The yellow bar's sentence when GitHub can't be reached.
pub(crate) fn offline_sentence(mode: Mode) -> &'static str {
    match mode {
        Mode::Plain => "Couldn't reach GitHub, so this may be out of date",
        Mode::Developer => "Couldn't reach GitHub: what you see is what this computer last heard",
    }
}

/// The sentences under the big icon: what's new on GitHub, and what isn't saved yet
/// (empty when there's none), each joined with " · ". Plain says "new changes from your
/// other computers" once, however many repos are behind, and no repo name on what's not
/// sent yet.
pub(crate) fn overview_sentences(
    statuses: &[Status],
    vault: &std::path::Path,
    mode: Mode,
) -> (String, String) {
    let s = |n: u32| if n == 1 { "" } else { "s" };
    let what = |st: &Status| what(st, vault, mode);
    let behind: Vec<String> = match mode {
        Mode::Plain => {
            let n: u32 = statuses
                .iter()
                .filter_map(|st| match st.state {
                    State::Behind(n) => Some(n),
                    _ => None,
                })
                .sum();
            if n == 0 {
                vec![]
            } else {
                vec![format!("{n} new change{} from your other computers", s(n))]
            }
        }
        Mode::Developer => statuses
            .iter()
            .filter_map(|st| match st.state {
                State::Behind(n) => Some(format!("{n} new commit{} for {}", s(n), what(st))),
                _ => None,
            })
            .collect(),
    };
    let unsaved: Vec<String> = statuses
        .iter()
        .filter(|st| st.unsaved || matches!(st.state, State::Unsaved(_) | State::Ahead(_)))
        .map(|st| match (st.state.clone(), mode) {
            (State::Unsaved(_) | State::Ahead(_), Mode::Plain) => {
                format!("{} in {}", st.plain_summary(), what(st))
            }
            (State::Unsaved(_) | State::Ahead(_), Mode::Developer) => {
                format!("{} in {}", st.summary(), what(st))
            }
            _ => format!("changes in {}", what(st)),
        })
        .collect();
    (behind.join(" · "), unsaved.join(" · "))
}

impl Overview {
    /// The window's mode (Plain if the window is gone).
    fn mode(&self) -> Mode {
        self.ui.upgrade().map(|ui| ui.mode()).unwrap_or_default()
    }

    /// Shows its words again in the window's mode: no VS Code or GitHub buttons in Plain,
    /// and the sentences drawn again from the last statuses.
    pub(crate) fn apply_mode(&self) {
        let mode = self.mode();
        for w in self.developer_items.borrow().iter() {
            w.set_visible(mode == Mode::Developer);
        }
        self.offline_label.set_label(offline_sentence(mode));
        self.draw();
    }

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
        let computer_count = gtk::Label::builder()
            .css_classes(["dim-label", "caption", "numeric"])
            .build();
        let computer_head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        computer_head.append(
            &gtk::Label::builder()
                .label("This Computer")
                .xalign(0.0)
                .hexpand(true)
                .css_classes(["caption-heading", "dim-label"])
                .build(),
        );
        computer_head.append(&computer_count);
        let computer_bar = crate::health::fine_bar(0.0, false);
        let computer_icon = gtk::Image::new();
        let computer_line = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .hexpand(true)
            .build();
        let open_health = gtk::Button::builder()
            .label("Open Health")
            .valign(gtk::Align::Center)
            .build();
        open_health.connect_clicked(glib::clone!(
            #[weak]
            ui,
            move |_| ui.show_page("health")
        ));
        let computer_foot = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        computer_foot.append(&computer_icon);
        computer_foot.append(&computer_line);
        computer_foot.append(&open_health);
        let computer = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(10)
            .margin_top(36)
            .css_classes(["card", "computer-card"])
            .visible(false)
            .build();
        computer.append(&computer_head);
        computer.append(&computer_bar);
        computer.append(&computer_foot);
        body.append(&computer);
        round.set_margin_top(36);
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
        let offline_label = gtk::Label::builder()
            .label(offline_sentence(ui.mode()))
            .wrap(true)
            .build();
        offline_text.append(&offline_label);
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
            offline_label,
            developer_items: RefCell::default(),
            computer,
            computer_count,
            computer_bar,
            computer_icon,
            computer_line,
            tally: RefCell::default(),
            ui: Rc::downgrade(ui),
            statuses: RefCell::new(None),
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
            if label == "VS Code" || label == "GitHub" {
                item.set_visible(ui.mode() == Mode::Developer);
                o.developer_items.borrow_mut().push(item.upcast());
            }
        }
        o.spinner.set_visible(false);
        o.offline.set_visible(false);
        o.draw_from(&[]);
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

    /// What Health found: the This Computer card.
    pub(crate) fn show_computer(&self, tally: Tally) {
        *self.tally.borrow_mut() = Some(tally);
        self.draw_computer();
    }

    /// The This Computer card, from what Health found last: hidden until it has checked.
    /// While the big button offers Save or Get Changes, the card leaves those problems out.
    fn draw_computer(&self) {
        let tally = self.tally.borrow();
        let Some(t) = tally.as_ref() else {
            self.computer.set_visible(false);
            return;
        };
        let github = self
            .statuses
            .borrow()
            .as_deref()
            .is_some_and(|s| matches!(repo::next_step(s), "pull" | "push"));
        let (important, wait) = computer_counts(t, github);
        let (line, icon, class) = computer_line(important, wait);
        self.computer_count
            .set_label(&format!("{} of {} checks fine", t.ok, t.total));
        self.computer_bar
            .set_fraction(t.ok as f64 / t.total.max(1) as f64);
        for c in ["success", "accent", "warning"] {
            self.computer_icon.remove_css_class(c);
        }
        self.computer_icon.set_icon_name(Some(icon));
        self.computer_icon.add_css_class(class);
        self.computer_line.set_label(&line);
        self.computer.set_visible(t.total > 0);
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
        *self.statuses.borrow_mut() = Some(statuses.to_vec());
        self.draw();
    }

    /// The big icon, the sentence and the button, from the last statuses in the mode, and
    /// nothing before the first ones.
    fn draw(&self) {
        let statuses = self.statuses.borrow();
        if let Some(statuses) = statuses.as_deref() {
            self.draw_from(statuses);
        }
    }

    fn draw_from(&self, statuses: &[Status]) {
        let mode = self.mode();
        let (behind, unsaved) = overview_sentences(statuses, &self.vault, mode);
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
                        behind
                    } else {
                        format!("{behind} · then save your changes")
                    },
                    Some(("pull", "Get Changes")),
                ),
                "push" => (
                    "unsaved",
                    "dot-cloud-up-symbolic",
                    "Not saved yet",
                    words::sentence(&unsaved),
                    Some(("push", "Review and Save…")),
                ),
                _ => (
                    "saved",
                    "dot-done-symbolic",
                    "Everything is on GitHub",
                    saved_sentence(mode).into(),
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
        self.draw_computer();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dot_core::plain::is_plain;
    use std::path::Path;

    #[test]
    fn the_computer_card() {
        assert_eq!(computer_line(5, 14).0, "5 important things, 14 can wait");
        assert_eq!(computer_line(1, 0).0, "1 important thing");
        assert_eq!(computer_line(0, 1).0, "Nothing urgent: 1 thing can wait");
        assert_eq!(computer_line(0, 0).0, "Everything on this computer is fine");
        for (i, w) in [(5, 14), (0, 3), (0, 0)] {
            assert!(is_plain(&computer_line(i, w).0));
        }
        let t = Tally {
            ok: 56,
            total: 57,
            problems: vec![(Rank::Important, true), (Rank::CanWait, false)],
        };
        // The big button already offers Save: the card leaves that one out.
        assert_eq!(computer_counts(&t, true), (0, 1));
        assert_eq!(computer_counts(&t, false), (1, 1));
    }

    #[test]
    fn plain_overview_words() {
        assert_eq!(
            saved_sentence(Mode::Plain),
            "Your settings and notes are saved"
        );
        assert_eq!(
            saved_sentence(Mode::Developer),
            "Your dotfiles and notes are saved"
        );
        assert_eq!(
            offline_sentence(Mode::Plain),
            "Couldn't reach GitHub, so this may be out of date"
        );
        assert_eq!(
            offline_sentence(Mode::Developer),
            "Couldn't reach GitHub: what you see is what this computer last heard"
        );
        let s = Status {
            dir: "/home/x/dotfiles".into(),
            name: "dotfiles".into(),
            state: State::Saved { last_push: None },
            unsaved: false,
        };
        assert_eq!(
            what(&s, Path::new("/home/x/notes"), Mode::Plain),
            "your settings"
        );
        assert_eq!(
            what(&s, Path::new("/home/x/notes"), Mode::Developer),
            "your dotfiles"
        );
        assert_eq!(
            what(&s, Path::new("/home/x/dotfiles"), Mode::Plain),
            "your notes"
        );
        for text in [saved_sentence(Mode::Plain), offline_sentence(Mode::Plain)] {
            assert!(is_plain(text), "{text}");
        }
    }

    #[test]
    fn overview_sentences_follow_the_mode() {
        let vault = Path::new("/n");
        let st = |dir: &str, state, unsaved| Status {
            dir: dir.into(),
            name: "x".into(),
            state,
            unsaved,
        };
        let behind = [
            st("/d", State::Behind(3), false),
            st("/n", State::Behind(2), true),
        ];
        let (b, u) = overview_sentences(&behind, vault, Mode::Plain);
        assert_eq!(b, "5 new changes from your other computers");
        assert_eq!(u, "changes in your notes");
        let (b, _) = overview_sentences(&behind[..1], vault, Mode::Plain);
        assert_eq!(b, "3 new changes from your other computers");
        let one = [st("/d", State::Behind(1), false)];
        assert_eq!(
            overview_sentences(&one, vault, Mode::Plain).0,
            "1 new change from your other computers"
        );
        let (b, u) = overview_sentences(&behind, vault, Mode::Developer);
        assert_eq!(
            b,
            "3 new commits for your dotfiles · 2 new commits for your notes"
        );
        assert_eq!(u, "changes in your notes");

        let ahead = [
            st("/d", State::Ahead(1), false),
            st("/n", State::Unsaved(2), false),
        ];
        let (_, u) = overview_sentences(&ahead, vault, Mode::Plain);
        assert_eq!(
            u,
            "1 change saved here, not sent yet in your settings · 2 unsaved changes in your notes"
        );
        let (_, u) = overview_sentences(&ahead[..1], vault, Mode::Plain);
        assert_eq!(u, "1 change saved here, not sent yet in your settings");
        let unsaved = [st("/d", State::Unsaved(2), false)];
        let (_, u) = overview_sentences(&unsaved, vault, Mode::Plain);
        assert_eq!(u, "2 unsaved changes in your settings");
        let (_, u) = overview_sentences(&ahead, vault, Mode::Developer);
        assert_eq!(
            u,
            "1 commit not on GitHub yet in your dotfiles · 2 unsaved changes in your notes"
        );
        for text in [
            overview_sentences(&behind, vault, Mode::Plain).0,
            overview_sentences(&ahead, vault, Mode::Plain).1,
            overview_sentences(&unsaved, vault, Mode::Plain).1,
        ] {
            assert!(is_plain(&text), "{text}");
        }
    }
}
