//! The Health page: the health check (dot check), run in the background when the window
//! opens and after each command, without fixing anything. It leads with how much is fine:
//! "27 of 47 Checks Are Fine", a bar, and how many problems are important and how many can
//! wait. Then every problem from every section in one list, the important ones first, each
//! with its section, why it matters, a tag (Important, Can wait, Nice to have) and the
//! button that fixes it (the command it names), so nothing that needs you is out of sight.
//! Only the important ones count on the badge. Under the list, "All Checks": a small tile
//! for each section, with a bar and how many of its checks are fine and whether any need
//! you. Picking one shows all its checks under the tiles (picking it again hides them). Optional things (signed commits) say so, with a button to set them
//! up, and don't count. "Fix in N Steps…" runs the fixes, asking before each, on a page of
//! their own: it counts the Fix page's steps, not the problems, and says how many of the
//! problems they fix ("Fixes 16 of 19"). Under the heading, "What Fix does, step by step"
//! lists those steps, each with how many problems it fixes and how many are important, and the
//! ones that only open something say you finish them, and a problem no step fixes says you
//! do it yourself. A picked section's fine checks are a grid of ticks, not rows.
//! In Plain mode the words are plain (each section and check has a plain name, and the technical
//! text sits under Details) and the developer tools' checks are left out of the lists, with a
//! quiet row saying how many problems that hides. Every count still includes them.

use crate::Ui;
use adw::prelude::*;
use dot_core::check;
use dot_core::root::Root;
use dot_core::ui::{self as core_ui, Answer, Event, Mark, Question, Rank};
use dot_core::window::health::{
    Check, Found, RowText, Section, StepLine, by_hand, fix_button, fix_label, fix_reach, headline,
    hidden_problems, icon, loading_about, pick, quiet_title, rank_tag, row_text, sections, shown,
    status, step_lines, step_look, summary, tally, tick_label,
};
use dot_core::window::mode::Mode;
use dot_core::window::words;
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

/// A bar for how much is fine.
pub(crate) fn fine_bar(fraction: f64, small: bool) -> gtk::ProgressBar {
    let bar = gtk::ProgressBar::builder()
        .fraction(fraction)
        .css_classes(["fine-bar"])
        .valign(gtk::Align::Center)
        .build();
    if small {
        bar.add_css_class("small");
    }
    bar
}

pub(crate) struct Health {
    ui: Rc<Ui>,
    pub(crate) page: adw::NavigationPage,
    stack: gtk::Stack,
    spinner: adw::Spinner,
    /// The heading, how many checks are fine, and Fix All: only when something needs you.
    top: gtk::Box,
    headline: gtk::Label,
    /// How much is fine, as a bar.
    bar: gtk::ProgressBar,
    summary: gtk::Label,
    fix_all: gtk::Button,
    /// Under the button: how many of the problems the steps fix.
    fix_note: gtk::Label,
    /// What Fix does, step by step: a row that opens to the steps.
    steps_list: gtk::ListBox,
    steps_row: RefCell<Option<adw::ExpanderRow>>,
    /// Whether the steps are shown (it stays as you leave it).
    steps_open: Cell<bool>,
    /// Every problem, from every section, with its button.
    needs_box: gtk::Box,
    needs: gtk::ListBox,
    tiles: gtk::FlowBox,
    list_title: gtk::Label,
    list: gtk::ListBox,
    /// The picked section's title and checks, under the tiles.
    picked_box: gtk::Box,
    /// Its fine checks, as ticks.
    ticks: RefCell<Option<gtk::FlowBox>>,
    viewport: gtk::Viewport,
    sections: RefCell<Vec<Section>>,
    /// The section shown under the tiles, by title.
    picked: RefCell<Option<String>>,
    loading: Cell<bool>,
    /// While the check waits for GitHub: what it says. What's found so far is shown, with
    /// no Fix yet (its steps aren't all known) and the badge left as it was.
    waiting: RefCell<Option<String>>,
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
        let bar = fine_bar(0.0, false);
        bar.set_margin_top(6);
        bar.set_margin_bottom(4);
        words_box.append(&headline);
        words_box.append(&bar);
        words_box.append(&summary);
        let fix_all = gtk::Button::builder()
            .css_classes(["suggested-action", "pill"])
            .tooltip_text("Runs each step that fixes something here, asking before each")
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
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 20);
        top.append(&words_box);
        top.append(&fix_box);
        let steps_list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .visible(false)
            .build();
        let needs = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build();
        let needs_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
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
        body.append(&steps_list);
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
            bar,
            summary,
            fix_all,
            fix_note,
            steps_list,
            steps_row: RefCell::default(),
            steps_open: Cell::new(true),
            needs_box,
            needs,
            tiles,
            list_title,
            list,
            picked_box,
            ticks: RefCell::default(),
            viewport,
            sections: RefCell::default(),
            picked: RefCell::default(),
            loading: Cell::new(false),
            waiting: RefCell::default(),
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

    /// The checks, for the sidebar's search: each one's title, and how it is.
    pub(crate) fn titles(&self) -> Vec<Found> {
        let mode = self.ui.mode();
        self.sections
            .borrow()
            .iter()
            .flat_map(|s| s.checks.iter().filter(|c| shown(c, mode)))
            .map(|c| Found {
                title: row_text(c, None, mode).title,
                mark: c.mark,
                rank: c.rank,
            })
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
                    // Everything on this computer is checked: show it, and the rest when
                    // GitHub answers.
                    if let Event::Waiting(text) = &e {
                        h.waiting.replace(Some(text.clone()));
                        h.render(&events);
                    }
                    events.push(e);
                }
                h.waiting.replace(None);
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
        let mode = self.ui.mode();
        let (ok, bad, important, steps, reach, tally) = {
            let found = self.sections.borrow();
            let (ok, bad) = found.iter().fold((0, 0), |(ok, bad), s| {
                (ok + s.count(Mark::Ok), bad + s.count(Mark::Bad))
            });
            let important = found
                .iter()
                .flat_map(|s| &s.checks)
                .filter(|c| c.mark == Mark::Bad && c.rank == Rank::Important)
                .count();
            (
                ok,
                bad,
                important,
                step_lines(&found, mode),
                fix_reach(&found, mode),
                tally(&found, mode),
            )
        };
        let shown_important = tally
            .problems
            .iter()
            .filter(|(r, _)| *r == Rank::Important)
            .count();
        self.top.set_visible(ok + bad > 0);
        self.headline.set_label(&headline(ok, ok + bad));
        self.bar.set_fraction(ok as f64 / (ok + bad).max(1) as f64);
        self.summary.set_label(&summary(
            shown_important,
            tally.problems.len() - shown_important,
        ));
        let waiting = self.waiting.borrow().clone();
        if let Some(text) = &waiting {
            self.summary.set_label(text);
        }
        let can_fix = waiting.is_none() && bad > 1 && !steps.is_empty();
        self.fix_all.set_label(&fix_label(steps.len()));
        self.fix_note.set_label(&reach);
        if let Some(fix_box) = self.fix_all.parent() {
            fix_box.set_visible(can_fix);
        }
        let yourself = if can_fix {
            by_hand(&self.sections.borrow(), mode)
        } else {
            Vec::new()
        };
        self.draw_steps(
            if can_fix && steps.len() > 1 {
                &steps
            } else {
                &[]
            },
            &yourself,
        );
        // Only the important ones count on the badge: the rest can wait. Not until the
        // check is done: a count that goes up a moment later would only alarm.
        if waiting.is_none() {
            self.ui.set_badge("health", important);
            if let Some(o) = self.ui.overview.borrow().as_ref() {
                o.show_computer(tally);
            }
        }
        self.draw();
        self.stack.set_visible_child_name("list");
    }

    /// What Fix does, step by step: a row that opens to each step, with what it fixes and,
    /// when it only opens something, that you finish it, then each problem no step fixes.
    /// Hidden when Fix has a single step or none.
    fn draw_steps(self: &Rc<Self>, steps: &[StepLine], yourself: &[String]) {
        while let Some(child) = self.steps_list.first_child() {
            self.steps_list.remove(&child);
        }
        self.steps_row.replace(None);
        self.steps_list.set_visible(!steps.is_empty());
        if steps.is_empty() {
            return;
        }
        let row = adw::ExpanderRow::builder()
            .title("What Fix does, step by step")
            .expanded(self.steps_open.get())
            .build();
        row.connect_expanded_notify(glib::clone!(
            #[weak(rename_to = h)]
            self,
            move |r| h.steps_open.set(r.is_expanded())
        ));
        for step in steps {
            let line = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&step.title))
                .subtitle(glib::markup_escape_text(&step.fixes))
                .build();
            line.add_prefix(&crate::apps_page::small_tile(step_look(step.key)));
            if step.yours {
                line.add_suffix(
                    &gtk::Label::builder()
                        .label("You finish it")
                        .valign(gtk::Align::Center)
                        .css_classes(["status-chip", "neutral"])
                        .tooltip_text("It opens what you need: the rest is up to you")
                        .build(),
                );
            }
            row.add_row(&line);
        }
        for title in yourself {
            let line = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&format!("Not a step: {title}")))
                .subtitle("You do this one yourself.")
                .build();
            let image = gtk::Image::from_icon_name("dialog-information-symbolic");
            image.add_css_class("dim-label");
            line.add_prefix(&image);
            row.add_row(&line);
        }
        self.steps_list.append(&row);
        self.steps_row.replace(Some(row));
    }

    /// A picked section's fine checks and notes, as a grid of ticks: three to a line, each
    /// with its title (in Plain, the technical words show when you point at it).
    fn ticks(c: &[&Check], mode: Mode) -> gtk::FlowBox {
        let grid = gtk::FlowBox::builder()
            .homogeneous(true)
            .min_children_per_line(2)
            .max_children_per_line(3)
            .column_spacing(16)
            .row_spacing(8)
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["card", "tick-grid"])
            .build();
        for c in c {
            let (icon, class) = match c.mark {
                Mark::Ok => ("object-select-symbolic", "success"),
                _ => ("dialog-information-symbolic", "dim-label"),
            };
            let image = gtk::Image::from_icon_name(icon);
            image.add_css_class(class);
            image.set_valign(gtk::Align::Start);
            image.set_margin_top(2);
            let text = row_text(c, None, mode);
            let label = gtk::Label::builder()
                .label(tick_label(&text.title))
                .xalign(0.0)
                .wrap(true)
                // A short natural width, so three fit on a line, and a long title wraps.
                .max_width_chars(16)
                .hexpand(true)
                .build();
            if c.mark != Mark::Ok {
                label.add_css_class("dim-label");
            }
            let tick = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            tick.append(&image);
            tick.append(&label);
            if let Some(details) = text.details {
                tick.set_tooltip_text(Some(&details));
            }
            grid.append(
                &gtk::FlowBoxChild::builder()
                    .focusable(false)
                    .child(&tick)
                    .build(),
            );
        }
        grid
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
        // The important ones first, then what can wait, then the extras, each in the
        // check's own order.
        let mut problems: Vec<(&Check, &str)> = sections
            .iter()
            .flat_map(|s| {
                s.checks
                    .iter()
                    .filter(|c| c.mark == Mark::Bad && shown(c, mode))
                    .map(|c| (c, s.title.as_str()))
            })
            .collect();
        problems.sort_by_key(|(c, _)| c.rank);
        let needs = problems.len();
        for (c, title) in problems {
            self.needs.append(&self.row(c, Some(title), mode));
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
        // What needs you and what you may set up, as rows with their buttons, and the fine
        // checks and notes as ticks under them.
        let checks: Vec<&Check> = s.checks.iter().filter(|c| shown(c, mode)).collect();
        let (rows, fine): (Vec<&Check>, Vec<&Check>) = checks
            .into_iter()
            .partition(|c| c.mark == Mark::Bad || (c.mark == Mark::Info && c.fix.is_some()));
        let mut rows = rows;
        rows.sort_by_key(|c| c.mark != Mark::Bad);
        for c in &rows {
            self.list.append(&self.row(c, None, mode));
        }
        let hidden = hidden_problems(std::slice::from_ref(s), mode);
        if hidden > 0 {
            self.list.append(&self.quiet_row(hidden));
        }
        self.list.set_visible(!rows.is_empty() || hidden > 0);
        if let Some(old) = self.ticks.take() {
            self.picked_box.remove(&old);
        }
        if !fine.is_empty() {
            let grid = Self::ticks(&fine, mode);
            self.picked_box.append(&grid);
            self.ticks.replace(Some(grid));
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
    /// any need you. Clicking it shows its checks under the tiles, and clicking it again hides them.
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
        // A short natural width, so four tiles fit on a line, and a long name wraps.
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
            .label(format!("{} / {counted}", s.count(Mark::Ok)))
            // Nothing counted: no score, the chip says it all.
            .visible(counted > 0)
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
        if counted > 0 {
            let bar = fine_bar(s.count(Mark::Ok) as f64 / counted as f64, true);
            if bad > 0 {
                bar.add_css_class("bad");
            }
            content.append(&bar);
        }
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
    /// for the command that fixes it (else it says how), and an optional one gets a quiet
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
        let (icon, class) = match (mark, c.rank) {
            (Mark::Ok, _) => ("object-select-symbolic", "success"),
            (Mark::Bad, Rank::Important) => ("emblem-important-symbolic", "error"),
            (Mark::Bad, Rank::CanWait) => ("dialog-warning-symbolic", "warning"),
            (Mark::Bad, Rank::Nice) => ("dialog-information-symbolic", "dim-label"),
            (Mark::Info, _) if optional => ("list-add-symbolic", "dim-label"),
            (Mark::Info, _) => ("dialog-information-symbolic", "dim-label"),
        };
        let image = gtk::Image::from_icon_name(icon);
        image.add_css_class(class);
        // A problem's tag: how much it matters.
        let tag = (mark == Mark::Bad).then(|| {
            let (word, class) = rank_tag(c.rank);
            gtk::Label::builder()
                .label(word)
                .valign(gtk::Align::Center)
                .css_classes(["status-chip", class])
                .build()
        });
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
            // An expander row puts each suffix before the last: the button first, so the
            // tag shows before it.
            if let Some(b) = &suffix {
                row.add_suffix(b);
            }
            if let Some(t) = &tag {
                row.add_suffix(t);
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
        if let Some(t) = &tag {
            row.add_suffix(t);
        }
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
