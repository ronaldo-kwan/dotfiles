//! The Apps page: every app the dotfiles know of and the ones you installed yourself, and
//! the GNOME extensions, in views picked under Apps in the window's sidebar, each with its
//! count: what's saved but not installed yet, everything, what's installed here, what's
//! only on this computer, what you uninstalled here, and by where it comes from. Each row
//! has where it stands and one button: Install or Uninstall (dot_core::applist works out
//! what they change; only this computer changes). In All Apps a group of more than five
//! shows three until you ask for all. (The setup jobs, the NVIDIA driver and the firewall,
//! are on the Health page.) Install goes through dot apps' own page (one app); Uninstall
//! asks first, then happens here, with a spinner in the row, and the list is read again
//! after each.

use crate::native::Kind;
use crate::{Ui, words};
use adw::prelude::*;
use dot_core::applist::{self, Action, App, Lists, Source, State};
use dot_core::root::Root;
use dot_core::ui::{Event, Recorder};
use gtk::{gio, glib};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

/// A group with more than this many apps shows three, and a button for the rest.
const FOLD_OVER: usize = 5;
const FOLDED: usize = 3;

/// A GNOME extension from setup/gnome-extensions.txt, and where it stands here.
#[derive(Clone)]
struct Extension {
    uuid: String,
    name: String,
    installed: bool,
    enabled: bool,
}

impl Extension {
    /// Installed and turned on: nothing to do.
    fn ok(&self) -> bool {
        self.installed && self.enabled
    }
}

/// What the page shows: the apps and the extensions.
#[derive(Default)]
struct Shown {
    apps: Vec<App>,
    extensions: Vec<Extension>,
}

/// One way of looking at the apps: a row under Apps in the sidebar.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum View {
    Missing,
    All,
    Installed,
    OnlyHere,
    UninstalledHere,
    From(Source),
    Extensions,
}

impl View {
    /// In the sidebar's order: the views of where things stand and the extensions, then
    /// by where they come from (under "From").
    fn all() -> Vec<View> {
        let mut views = vec![
            View::Missing,
            View::All,
            View::Installed,
            View::OnlyHere,
            View::UninstalledHere,
            View::Extensions,
        ];
        views.extend(Source::ALL.map(View::From));
        views
    }

    fn title(self) -> String {
        match self {
            View::Missing => "Not Installed".into(),
            View::All => "All Apps".into(),
            View::Installed => "Installed Here".into(),
            View::OnlyHere => "Only on This Computer".into(),
            View::UninstalledHere => "Uninstalled Here".into(),
            View::From(s) => words::title(s.title().trim_start_matches("From ")),
            View::Extensions => "GNOME Extensions".into(),
        }
    }

    fn about(self) -> &'static str {
        match self {
            View::Missing => {
                "Saved, so every computer gets them, but not on this one yet (and extensions not turned on)."
            }
            View::All => "Every app you have here or have saved, and the GNOME extensions.",
            View::Installed => "On this computer now.",
            View::OnlyHere => {
                "Installed here but not saved, so new computers don't get them. They stay that way."
            }
            View::UninstalledHere => {
                "Saved, but you uninstalled them on this computer. New computers still get them."
            }
            View::From(s) => s.about(),
            View::Extensions => "The saved GNOME extensions: setup/gnome-extensions.txt.",
        }
    }

    fn shows_app(self, a: &App) -> bool {
        match self {
            View::Missing => a.state == State::Missing,
            View::All => true,
            View::Installed => a.installed,
            View::OnlyHere => a.state == State::OnlyHere,
            View::UninstalledHere => a.state == State::UninstalledHere,
            View::From(s) => a.source == s,
            View::Extensions => false,
        }
    }

    fn shows_extension(self, e: &Extension) -> bool {
        match self {
            View::Missing => !e.ok(),
            View::All | View::Extensions => true,
            View::Installed => e.installed,
            View::OnlyHere | View::UninstalledHere | View::From(_) => false,
        }
    }

    /// Listed by where each comes from (else as one list).
    fn grouped(self) -> bool {
        !matches!(self, View::Missing | View::From(_) | View::Extensions)
    }

    /// Hidden from the sidebar when it would show nothing.
    fn optional(self) -> bool {
        matches!(
            self,
            View::From(Source::Snap) | View::From(Source::Other) | View::Extensions
        )
    }
}

/// A view's row in the sidebar, and its count.
struct ViewRow {
    view: View,
    row: gtk::ListBoxRow,
    count: gtk::Label,
}

pub(crate) struct AppsPage {
    ui: Rc<Ui>,
    pub(crate) page: adw::NavigationPage,
    stack: gtk::Stack,
    search: gtk::SearchEntry,
    title: gtk::Label,
    about: gtk::Label,
    everything: gtk::Button,
    groups: gtk::Box,
    shown: RefCell<Shown>,
    view: Cell<View>,
    /// A view was picked (else it's Not Installed when something is, All Apps if not).
    picked: Cell<bool>,
    /// The views' rows in the sidebar, under "From" the sources'.
    heading: gtk::ListBoxRow,
    rows: Vec<ViewRow>,
    /// The views are showing in the sidebar (while Apps is the page).
    rows_shown: Cell<bool>,
    /// Views with nothing in them.
    empty: RefCell<HashSet<String>>,
    /// The groups opened with Show All, by title.
    opened: RefCell<HashSet<String>>,
    /// Being read again: a second read waits for this one.
    loading: Cell<bool>,
}

impl AppsPage {
    pub(crate) fn new(ui: &Rc<Ui>) -> Rc<AppsPage> {
        let search = gtk::SearchEntry::builder()
            .placeholder_text("Search apps")
            .hexpand(true)
            .build();
        let title = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .css_classes(["title-2"])
            .build();
        let about = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .css_classes(["dim-label"])
            .build();
        let everything = gtk::Button::builder()
            .label("Set Up All…")
            .tooltip_text("Every app and setup job still to do, as a checklist")
            .valign(gtk::Align::Center)
            .css_classes(["pill", "suggested-action"])
            .build();
        let words_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(4)
            .hexpand(true)
            .build();
        words_box.append(&title);
        words_box.append(&about);
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        top.append(&words_box);
        top.append(&everything);
        let groups = gtk::Box::new(gtk::Orientation::Vertical, 24);
        let body = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(18)
            .margin_top(24)
            .margin_bottom(24)
            .margin_start(12)
            .margin_end(12)
            .build();
        body.append(&top);
        body.append(&search);
        body.append(&groups);
        let clamp = adw::Clamp::builder().maximum_size(760).child(&body).build();
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&clamp)
            .vexpand(true)
            .build();
        let loading = adw::StatusPage::builder()
            .title("Looking at your apps…")
            .description("What's saved, what's installed, and where each comes from")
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
        let refresh = gtk::Button::from_icon_name("view-refresh-symbolic");
        refresh.set_tooltip_text(Some("Look Again"));
        let header = adw::HeaderBar::new();
        header.pack_start(&refresh);
        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.set_content(Some(&stack));
        let page = adw::NavigationPage::builder()
            .title("Apps")
            .tag("apps")
            .child(&view)
            .build();
        let heading = gtk::ListBoxRow::builder()
            .activatable(false)
            .selectable(false)
            .visible(false)
            .child(
                &gtk::Label::builder()
                    .label("From")
                    .xalign(0.0)
                    .css_classes(["caption-heading", "dim-label", "sidebar-subheading"])
                    .build(),
            )
            .build();
        let rows = View::all()
            .into_iter()
            .map(|view| {
                let count = gtk::Label::builder()
                    .valign(gtk::Align::Center)
                    .css_classes(if view == View::Missing {
                        vec!["count-badge", "numeric"]
                    } else {
                        vec!["dim-label", "numeric", "caption"]
                    })
                    .build();
                let line = gtk::Box::builder()
                    .spacing(12)
                    .css_classes(["sidebar-subrow"])
                    .build();
                line.append(
                    &gtk::Label::builder()
                        .label(view.title())
                        .hexpand(true)
                        .xalign(0.0)
                        .build(),
                );
                line.append(&count);
                let row = gtk::ListBoxRow::builder()
                    .child(&line)
                    .name(format!("apps:{view:?}"))
                    .visible(false)
                    .build();
                ViewRow { view, row, count }
            })
            .collect();
        let p = Rc::new(AppsPage {
            ui: ui.clone(),
            page,
            stack,
            search,
            title,
            about,
            everything,
            groups,
            shown: RefCell::default(),
            view: Cell::new(View::Missing),
            picked: Cell::new(false),
            heading,
            rows,
            rows_shown: Cell::new(false),
            empty: RefCell::default(),
            opened: RefCell::default(),
            loading: Cell::new(false),
        });
        // Read each time it shows: when it opens, and back from installing.
        p.page.connect_shown(glib::clone!(
            #[weak]
            p,
            move |_| p.load()
        ));
        refresh.connect_clicked(glib::clone!(
            #[weak]
            p,
            move |_| p.load()
        ));
        p.search.connect_search_changed(glib::clone!(
            #[weak]
            p,
            move |_| p.render()
        ));
        p.everything.connect_clicked(glib::clone!(
            #[weak]
            p,
            move |_| {
                if !p.ui.running.get() {
                    p.ui.start_native(Kind::Apps(None));
                }
            }
        ));
        p
    }

    /// The views' rows, for the sidebar: they go under Apps, hidden until it's picked.
    pub(crate) fn sidebar_rows(&self) -> Vec<gtk::ListBoxRow> {
        let (before, after): (Vec<&ViewRow>, Vec<&ViewRow>) = self
            .rows
            .iter()
            .partition(|r| !matches!(r.view, View::From(_)));
        before
            .iter()
            .map(|r| r.row.clone())
            .chain(std::iter::once(self.heading.clone()))
            .chain(after.iter().map(|r| r.row.clone()))
            .collect()
    }

    /// Shows the views in the sidebar (while Apps is the page), or hides them.
    pub(crate) fn show_views(&self, on: bool) {
        self.rows_shown.set(on);
        self.heading.set_visible(on);
        let empty = self.empty.borrow();
        for r in &self.rows {
            r.row.set_visible(
                on && !(r.view.optional() && empty.contains(&format!("{:?}", r.view))),
            );
        }
    }

    /// The sidebar row of the view that's showing.
    pub(crate) fn current_row(&self) -> Option<gtk::ListBoxRow> {
        self.rows
            .iter()
            .find(|r| r.view == self.view.get())
            .map(|r| r.row.clone())
    }

    /// A view's row was picked in the sidebar (its name: "apps:Installed"): shows it.
    pub(crate) fn pick(self: &Rc<Self>, name: &str) {
        if let Some(r) = self.rows.iter().find(|r| r.row.widget_name() == name) {
            self.set_view(r.view);
        }
    }

    fn set_view(self: &Rc<Self>, view: View) {
        self.picked.set(true);
        if self.view.replace(view) != view {
            self.search.set_text("");
        }
        self.select_current();
        self.render();
    }

    fn select_current(&self) {
        if let Some(row) = self.current_row()
            && let Some(list) = row.parent().and_downcast::<gtk::ListBox>()
        {
            list.select_row(Some(&row));
        }
    }

    /// Every app's and extension's name, and what it is: for the sidebar's search.
    pub(crate) fn names(&self) -> Vec<(String, &'static str)> {
        let shown = self.shown.borrow();
        shown
            .apps
            .iter()
            .map(|a| (a.name.clone(), "App"))
            .chain(
                shown
                    .extensions
                    .iter()
                    .map(|e| (e.name.clone(), "GNOME extension")),
            )
            .collect()
    }

    /// Shows the apps that match `text` (from the sidebar's search), in All Apps.
    pub(crate) fn search_for(self: &Rc<Self>, text: &str) {
        self.set_view(View::All);
        self.search.set_text(text);
    }

    /// Reads the apps again (in the background), then shows them.
    pub(crate) fn load(self: &Rc<Self>) {
        if self.loading.replace(true) {
            return;
        }
        if self.shown.borrow().apps.is_empty() {
            self.stack.set_visible_child_name("loading");
        }
        let paths = self.ui.paths.clone();
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = p)]
            self,
            async move {
                let read = gio::spawn_blocking(move || {
                    let facts = applist::read(&paths);
                    (applist::list(&facts), extensions(&paths))
                })
                .await;
                p.loading.set(false);
                if let Ok((apps, extensions)) = read {
                    *p.shown.borrow_mut() = Shown { apps, extensions };
                }
                p.stack.set_visible_child_name("list");
                p.render();
            }
        ));
    }

    /// The views' counts, in the sidebar; and the one that's showing, as the search finds.
    fn render(self: &Rc<Self>) {
        while let Some(child) = self.groups.first_child() {
            self.groups.remove(&child);
        }
        let shown = self.shown.borrow();
        let count = |v: View| {
            shown.apps.iter().filter(|a| v.shows_app(a)).count()
                + shown
                    .extensions
                    .iter()
                    .filter(|e| v.shows_extension(e))
                    .count()
        };
        let needs = count(View::Missing);
        self.ui.set_badge("apps", needs);
        // Until one is picked: what isn't installed yet, or everything when it all is.
        if !self.picked.get() && !shown.apps.is_empty() {
            self.view
                .set(if needs > 0 { View::Missing } else { View::All });
            self.select_current();
        }
        {
            let mut empty = self.empty.borrow_mut();
            empty.clear();
            for r in &self.rows {
                let n = count(r.view);
                r.count.set_label(&n.to_string());
                if r.view == View::Missing {
                    r.count.set_visible(n > 0);
                }
                if n == 0 {
                    empty.insert(format!("{:?}", r.view));
                }
            }
        }
        self.show_views(self.rows_shown.get());

        let view = self.view.get();
        self.title.set_label(&view.title());
        self.about.set_label(view.about());
        self.everything.set_visible(
            view == View::Missing && shown.apps.iter().any(|a| a.state == State::Missing),
        );
        let query = self.search.text().to_lowercase();
        let found = |name: &str, id: &str| {
            query.is_empty()
                || name.to_lowercase().contains(&query)
                || id.to_lowercase().contains(&query)
        };
        let apps: Vec<&App> = shown
            .apps
            .iter()
            .filter(|a| view.shows_app(a) && found(&a.name, &a.id))
            .collect();
        let extensions: Vec<&Extension> = shown
            .extensions
            .iter()
            .filter(|e| view.shows_extension(e) && found(&e.name, &e.uuid))
            .collect();
        // Only the whole list folds: a search shows everything it finds.
        let fold = view == View::All && query.is_empty();
        if view.grouped() {
            for source in Source::ALL {
                let of: Vec<&App> = apps
                    .iter()
                    .copied()
                    .filter(|a| a.source == source)
                    .collect();
                if of.is_empty() {
                    continue;
                }
                let title = words::title(source.title());
                let group = adw::PreferencesGroup::builder()
                    .title(&title)
                    .description(source.about())
                    .build();
                let rows: Vec<adw::ActionRow> = of.iter().map(|a| self.app_row(a)).collect();
                self.add_folded(&group, &title, rows, fold);
                self.groups.append(&group);
            }
            if !extensions.is_empty() {
                let title = "GNOME Extensions".to_owned();
                let group = adw::PreferencesGroup::builder()
                    .title(&title)
                    .description("setup/gnome-extensions.txt")
                    .build();
                let rows: Vec<adw::ActionRow> =
                    extensions.iter().map(|e| self.extension_row(e)).collect();
                self.add_folded(&group, &title, rows, fold);
                self.groups.append(&group);
            }
        } else if !apps.is_empty() || !extensions.is_empty() {
            let group = adw::PreferencesGroup::new();
            for a in &apps {
                group.add(&self.app_row(a));
            }
            for e in &extensions {
                group.add(&self.extension_row(e));
            }
            self.groups.append(&group);
        }
        if apps.is_empty() && extensions.is_empty() {
            self.groups.append(&self.nothing(view, query.is_empty()));
        }
    }

    /// What an empty view says: all set (with a way to everything), or nothing found.
    fn nothing(self: &Rc<Self>, view: View, no_search: bool) -> adw::StatusPage {
        if !no_search {
            return adw::StatusPage::builder()
                .icon_name("edit-find-symbolic")
                .title("No Apps Found")
                .description("Nothing here matches the search.")
                .build();
        }
        let (icon, title, about) = match view {
            View::Missing => (
                "object-select-symbolic",
                "Everything Is Installed",
                "Every saved app is on this computer.",
            ),
            _ => (
                "view-list-symbolic",
                "No Apps Here",
                "Nothing is in this view.",
            ),
        };
        let all = gtk::Button::builder()
            .label("Show All Apps")
            .halign(gtk::Align::Center)
            .css_classes(["pill"])
            .build();
        all.connect_clicked(glib::clone!(
            #[weak(rename_to = p)]
            self,
            move |_| p.set_view(View::All)
        ));
        adw::StatusPage::builder()
            .icon_name(icon)
            .title(title)
            .description(about)
            .child(&all)
            .build()
    }

    /// Adds the rows: all of them, or when `fold` and there are more than five, three and a
    /// Show All button (then Show Less).
    fn add_folded(
        self: &Rc<Self>,
        group: &adw::PreferencesGroup,
        title: &str,
        rows: Vec<adw::ActionRow>,
        fold: bool,
    ) {
        let n = rows.len();
        if !fold || n <= FOLD_OVER {
            for r in rows {
                group.add(&r);
            }
            return;
        }
        let open = self.opened.borrow().contains(title);
        let shown = if open { n } else { FOLDED };
        for r in rows.into_iter().take(shown) {
            group.add(&r);
        }
        let toggle = adw::ButtonRow::builder()
            .title(if open {
                "Show Less".to_owned()
            } else {
                format!("Show All {n}")
            })
            .build();
        let title = title.to_owned();
        toggle.connect_activated(glib::clone!(
            #[weak(rename_to = p)]
            self,
            move |_| {
                {
                    let mut opened = p.opened.borrow_mut();
                    if !opened.remove(&title) {
                        opened.insert(title.clone());
                    }
                }
                p.render();
            }
        ));
        group.add(&toggle);
    }

    /// An extension: its name, and Install or Turn On (dot install does both) when it isn't
    /// on.
    fn extension_row(self: &Rc<Self>, e: &Extension) -> adw::ActionRow {
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&e.name))
            .subtitle(glib::markup_escape_text(&e.uuid))
            .build();
        let image = gtk::Image::from_icon_name("application-x-addon-symbolic");
        image.set_pixel_size(32);
        row.add_prefix(&image);
        let (text, class, button) = match (e.installed, e.enabled) {
            (true, true) => ("Installed", "success", None),
            (true, false) => ("Turned off", "warning", Some("Turn On")),
            _ => ("Not on this computer", "warning", Some("Install")),
        };
        row.add_suffix(
            &gtk::Label::builder()
                .label(text)
                .valign(gtk::Align::Center)
                .css_classes(["status-chip", class])
                .build(),
        );
        if let Some(label) = button {
            let b = gtk::Button::builder()
                .label(label)
                .tooltip_text("Configs and Desktop installs and turns on the saved extensions")
                .valign(gtk::Align::Center)
                .css_classes(["suggested-action"])
                .build();
            b.connect_clicked(glib::clone!(
                #[weak(rename_to = p)]
                self,
                move |_| p.ui.start("install")
            ));
            row.add_suffix(&b);
        }
        row
    }

    fn app_row(self: &Rc<Self>, app: &App) -> adw::ActionRow {
        // The package (unless it's the title already), and what the list says about it.
        let mut said = Vec::new();
        if app.name != app.id {
            said.push(app.id.as_str());
        }
        if app.source == Source::Maker {
            said.push("from its maker");
        }
        if !app.about.is_empty() && app.about != app.name {
            said.push(app.about.as_str());
        }
        let subtitle = said.join(" · ");
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&app.name))
            .subtitle(glib::markup_escape_text(&subtitle))
            .subtitle_lines(2)
            .build();
        row.add_prefix(&icon(app.icon.as_deref()));

        let tag = gtk::Label::builder()
            .label(app.state.text())
            .tooltip_text(state_about(app.state))
            .valign(gtk::Align::Center)
            .css_classes(["status-chip", tag_class(app.state)])
            .build();
        row.add_suffix(&tag);
        // Why it has no Uninstall.
        if app.desktop_needs {
            let needs = gtk::Label::builder()
                .label("Ubuntu Needs It")
                .tooltip_text(
                    "Ubuntu's desktop needs it: uninstalling it would also remove the login screen and the desktop, so it can't be uninstalled here",
                )
                .valign(gtk::Align::Center)
                .css_classes(["status-chip", "neutral"])
                .build();
            row.add_suffix(&needs);
        }

        let spinner = adw::Spinner::builder().visible(false).build();
        row.add_suffix(&spinner);
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        for action in applist::actions(app) {
            let b = gtk::Button::builder()
                .label(action.label())
                .tooltip_text(action.about())
                .valign(gtk::Align::Center)
                .build();
            // Install stands out; Uninstall, on every installed app, doesn't.
            b.add_css_class(match action {
                Action::Install => "suggested-action",
                Action::Uninstall => "flat",
            });
            let app = app.clone();
            b.connect_clicked(glib::clone!(
                #[weak(rename_to = p)]
                self,
                #[weak]
                buttons,
                #[weak]
                spinner,
                move |_| p.act(&app, action, &buttons, &spinner)
            ));
            buttons.append(&b);
        }
        row.add_suffix(&buttons);
        row
    }

    /// A button: Uninstall asks first (showing what goes with it); Install of an app from apt
    /// goes through dot apps' page; a Flatpak installs here.
    fn act(self: &Rc<Self>, app: &App, action: Action, buttons: &gtk::Box, spinner: &adw::Spinner) {
        if self.ui.running.get() {
            return;
        }
        match action {
            Action::Uninstall => self.ask_uninstall(app, buttons, spinner),
            Action::Install if app.source != Source::Flathub => {
                let p = applist::plan(app, action);
                match self.change_lists(app, &p.changes) {
                    Ok(()) => self.ui.start_native(Kind::Apps(Some(app.word.clone()))),
                    Err(e) => self.failed(&format!("Couldn't install {}", app.name), &e),
                }
            }
            Action::Install => self.run(app.clone(), action, buttons, spinner),
        }
    }

    fn change_lists(&self, app: &App, changes: &[applist::Change]) -> Result<(), String> {
        let before = Lists::read(&self.ui.paths);
        let mut after = before.clone();
        for c in changes {
            after = applist::edited(&after, app, *c);
        }
        after.write(&self.ui.paths, &before)
    }

    /// Asks before uninstalling, showing what apt would remove with it.
    fn ask_uninstall(self: &Rc<Self>, app: &App, buttons: &gtk::Box, spinner: &adw::Spinner) {
        let app = app.clone();
        let packages = app.packages.clone();
        let flatpak = app.source == Source::Flathub;
        let snap = (app.source == Source::Snap).then(|| format!("snap:{}", app.id));
        busy(buttons, spinner, true);
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = p)]
            self,
            #[weak]
            buttons,
            #[weak]
            spinner,
            async move {
                // What apt would remove with it, and what that would stop.
                let preview = if flatpak {
                    Ok((packages.clone(), Vec::new()))
                } else if let Some(snap) = snap {
                    // No apt here: the snap alone goes (Docker's snap stops its containers).
                    gio::spawn_blocking(move || {
                        let warn = applist::removal_warnings(&[snap], &applist::containers());
                        Ok((packages, warn))
                    })
                    .await
                    .unwrap_or_else(|_| Err("couldn't ask Docker".into()))
                } else {
                    gio::spawn_blocking(move || {
                        applist::removal_preview(&packages).map(|goes| {
                            let warn = applist::removal_warnings(&goes, &applist::containers());
                            (goes, warn)
                        })
                    })
                    .await
                    .unwrap_or_else(|_| Err("couldn't ask apt".into()))
                };
                busy(&buttons, &spinner, false);
                match preview {
                    Ok((goes, _)) if !applist::takes_desktop(&goes).is_empty() => {
                        p.cant_uninstall(&app, &goes)
                    }
                    Ok((goes, warn)) => p.confirm_uninstall(app, goes, warn, &buttons, &spinner),
                    Err(e) => p.failed(&format!("Couldn't uninstall {}", app.name), &e),
                }
            }
        ));
    }

    /// Says why an app can't be uninstalled: apt would take Ubuntu's desktop with it.
    fn cant_uninstall(&self, app: &App, goes: &[String]) {
        let body = format!(
            "Ubuntu's desktop needs it: uninstalling it would also remove {}, leaving no login screen or desktop, and Ubuntu's upgrades couldn't tell which Ubuntu this is.",
            applist::takes_desktop(goes).join(", ")
        );
        let dialog =
            adw::AlertDialog::new(Some(&format!("Can't Uninstall {}", app.name)), Some(&body));
        dialog.add_responses(&[("ok", "OK")]);
        dialog.set_default_response(Some("ok"));
        dialog.set_close_response("ok");
        dialog.present(Some(&self.ui.window));
    }

    fn confirm_uninstall(
        self: &Rc<Self>,
        app: App,
        goes: Vec<String>,
        warnings: Vec<String>,
        buttons: &gtk::Box,
        spinner: &adw::Spinner,
    ) {
        let mut body = if app.source == Source::Flathub {
            format!(
                "Its settings and files in ~/.var/app/{} stay, in case you install it again.",
                app.id
            )
        } else if app.source == Source::Snap {
            format!(
                "This removes the {} snap. Snap keeps a copy of its data for 31 days (snap saved lists it), in case you install it again.",
                app.id
            )
        } else {
            let extra: Vec<&str> = goes
                .iter()
                .filter(|g| !app.packages.contains(g))
                .map(String::as_str)
                .collect();
            if extra.is_empty() {
                format!("This removes {}.", goes.join(", "))
            } else {
                format!(
                    "This removes {}, and with it what needs it: {}.",
                    app.packages.join(", "),
                    extra.join(", ")
                )
            }
        };
        for w in &warnings {
            body += "\n\n";
            body += w;
        }
        if app.state == State::Installed {
            body +=
                "\n\nOnly this computer changes: it stays saved, so new computers still get it.";
        }
        let dialog = adw::AlertDialog::new(Some(&format!("Uninstall {}?", app.name)), Some(&body));
        dialog.add_responses(&[("cancel", "Cancel"), ("uninstall", "Uninstall")]);
        dialog.set_response_appearance("uninstall", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        dialog.connect_response(
            None,
            glib::clone!(
                #[weak(rename_to = p)]
                self,
                #[weak]
                buttons,
                #[weak]
                spinner,
                move |_, response| {
                    if response == "uninstall" {
                        p.run(app.clone(), Action::Uninstall, &buttons, &spinner);
                    }
                }
            ),
        );
        dialog.present(Some(&self.ui.window));
    }

    /// Does what the button says (uninstalling, or installing a Flatpak, in the background),
    /// then says so and reads the apps again.
    fn run(self: &Rc<Self>, app: App, action: Action, buttons: &gtk::Box, spinner: &adw::Spinner) {
        if self.ui.running.replace(true) {
            return;
        }
        busy(buttons, spinner, true);
        let paths = self.ui.paths.clone();
        let plan = applist::plan(&app, action);
        let done = done_text(&app, action);
        let name = app.name.clone();
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = p)]
            self,
            async move {
                let result = gio::spawn_blocking(move || -> Result<(), String> {
                    if plan.uninstall {
                        let ui = Recorder::default();
                        applist::uninstall(&app, &ui, &Root::new(false))
                            .map_err(|e| with_output(e, &ui))?;
                    }
                    if plan.install && app.source == Source::Flathub {
                        applist::install_flatpak(&app.id)?;
                    }
                    let before = Lists::read(&paths);
                    let mut after = before.clone();
                    for c in &plan.changes {
                        after = applist::edited(&after, &app, *c);
                    }
                    after.write(&paths, &before)
                })
                .await
                .unwrap_or_else(|_| Err("it stopped partway".into()));
                p.ui.running.set(false);
                match result {
                    Ok(()) => {
                        p.ui.toasts.add_toast(adw::Toast::new(&done));
                        p.ui.refresh(false);
                    }
                    Err(e) => p.failed(&format!("Couldn't change {name}"), &e),
                }
                p.load();
            }
        ));
    }

    fn failed(&self, heading: &str, why: &str) {
        let dialog = adw::AlertDialog::new(Some(heading), Some(why));
        dialog.add_response("ok", "OK");
        dialog.present(Some(&self.ui.window));
    }
}

/// What happened, for the toast.
fn done_text(app: &App, action: Action) -> String {
    let n = &app.name;
    match action {
        Action::Install => format!("Installed {n}"),
        Action::Uninstall if app.state == State::Installed => {
            format!("Uninstalled {n} here: new computers still get it")
        }
        Action::Uninstall => format!("Uninstalled {n}"),
    }
}

/// The error, with the last lines the root helper said.
fn with_output(e: String, ui: &Recorder) -> String {
    let said: Vec<String> = ui
        .events
        .lock()
        .map(|ev| {
            ev.iter()
                .filter_map(|e| match e {
                    Event::Output(l) | Event::Line(l) | Event::Error(l) | Event::Warn(l) => {
                        Some(l.clone())
                    }
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    let tail = said[said.len().saturating_sub(6)..].join("\n");
    if tail.is_empty() {
        e
    } else {
        format!("{e}\n\n{tail}")
    }
}

fn busy(buttons: &gtk::Box, spinner: &adw::Spinner, on: bool) {
    buttons.set_visible(!on);
    spinner.set_visible(on);
}

/// The app's icon: its theme name, a file, or a stand-in.
fn icon(name: Option<&str>) -> gtk::Image {
    let image = match name {
        Some(n) if n.starts_with('/') => gtk::Image::from_file(n),
        Some(n)
            if gtk::gdk::Display::default()
                .is_some_and(|d| gtk::IconTheme::for_display(&d).has_icon(n)) =>
        {
            gtk::Image::from_icon_name(n)
        }
        _ => gtk::Image::from_icon_name("application-x-executable"),
    };
    image.set_pixel_size(32);
    image.add_css_class("lowres-icon");
    image
}

fn tag_class(s: State) -> &'static str {
    match s {
        State::Installed => "success",
        State::Missing => "warning",
        State::UninstalledHere | State::OnlyHere => "neutral",
    }
}

fn state_about(s: State) -> &'static str {
    match s {
        State::Installed => "Saved, and on this computer",
        State::Missing => "Saved, but not on this computer yet",
        State::UninstalledHere => {
            "Saved, but uninstalled on this computer (~/.config/dotfiles/choices): new computers still get it"
        }
        State::OnlyHere => "On this computer, but not saved: new computers don't get it",
    }
}

/// The saved GNOME extensions, and whether each is installed and on here (none without
/// gnome-extensions).
fn extensions(paths: &dot_core::paths::Paths) -> Vec<Extension> {
    use dot_core::step::{have, output};
    if !have("gnome-extensions") {
        return Vec::new();
    }
    let saved = dot_core::choices::list_of(
        &std::fs::read_to_string(paths.setup().join("gnome-extensions.txt")).unwrap_or_default(),
    );
    let installed = output("gnome-extensions", &["list"]).unwrap_or_default();
    let enabled = output("gnome-extensions", &["list", "--enabled"]).unwrap_or_default();
    saved
        .into_iter()
        .map(|uuid| {
            let name = output("gnome-extensions", &["info", &uuid])
                .and_then(|info| {
                    info.lines()
                        .find_map(|l| l.trim().strip_prefix("Name: ").map(str::to_owned))
                })
                .unwrap_or_else(|| uuid.split('@').next().unwrap_or(&uuid).to_owned());
            Extension {
                installed: installed.lines().any(|l| l == uuid),
                enabled: enabled.lines().any(|l| l == uuid),
                name,
                uuid,
            }
        })
        .collect()
}
