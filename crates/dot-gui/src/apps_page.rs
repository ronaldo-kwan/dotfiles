//! The Apps and Add-ons pages (one page, two shelves, each a line in the window's sidebar):
//! every app the dotfiles know of and the ones you installed yourself; and the add-ons,
//! what has no window of its own (codecs, fonts, command-line tools) with the GNOME
//! extensions. A Filter lays them out by category or by where they come from, one heading
//! each. Each row has one button, as an icon: download it, or remove it (it asks first);
//! dot_core::applist works out what they change, and only this computer changes. Nothing
//! here warns: what needs doing shows on the Health page. Downloading an app from apt goes
//! through dot apps' own page (one app); removing happens here, with a spinner in the row,
//! and the list is read again after each.

use crate::native::Kind;
use crate::{Ui, words};
use adw::prelude::*;
use dot_core::applist::{self, Action, App, Category, Lists, Shelf, Source, State};
use dot_core::root::Root;
use dot_core::ui::{Event, Recorder};
use gtk::{gio, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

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

/// How the Filter lays the list out: a heading per category, or per source.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Layout {
    Category,
    From,
}

impl Layout {
    fn word(self) -> &'static str {
        match self {
            Layout::Category => "category",
            Layout::From => "from",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Layout::Category => "Filter: Category",
            Layout::From => "Filter: From",
        }
    }
}

/// A heading's rows, before they're made.
enum Item<'a> {
    App(&'a App),
    Extension(&'a Extension),
}

pub(crate) struct AppsPage {
    ui: Rc<Ui>,
    pub(crate) page: adw::NavigationPage,
    stack: gtk::Stack,
    search: gtk::SearchEntry,
    title: gtk::Label,
    about: gtk::Label,
    filter: gtk::MenuButton,
    groups: gtk::Box,
    shown: RefCell<Shown>,
    shelf: Cell<Shelf>,
    layout: Cell<Layout>,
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
        // The Filter: two choices, by category or by where they come from.
        let menu = gio::Menu::new();
        menu.append(Some("Category"), Some("apps.layout::category"));
        menu.append(Some("From"), Some("apps.layout::from"));
        let filter = gtk::MenuButton::builder()
            .label(Layout::Category.label())
            .menu_model(&menu)
            .tooltip_text("Lay the list out by category, or by where each comes from")
            .valign(gtk::Align::Center)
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
        top.append(&filter);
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
        let clamp = adw::Clamp::builder()
            .maximum_size(1100)
            .child(&body)
            .build();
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
        let p = Rc::new(AppsPage {
            ui: ui.clone(),
            page,
            stack,
            search,
            title,
            about,
            filter,
            groups,
            shown: RefCell::default(),
            shelf: Cell::new(Shelf::Apps),
            layout: Cell::new(Layout::Category),
            loading: Cell::new(false),
        });
        let layout = gio::SimpleAction::new_stateful(
            "layout",
            Some(glib::VariantTy::STRING),
            &Layout::Category.word().to_variant(),
        );
        layout.connect_change_state(glib::clone!(
            #[weak]
            p,
            move |action, value| {
                let Some(word) = value.and_then(|v| v.get::<String>()) else {
                    return;
                };
                let chosen = if word == Layout::From.word() {
                    Layout::From
                } else {
                    Layout::Category
                };
                action.set_state(&chosen.word().to_variant());
                p.layout.set(chosen);
                p.filter.set_label(chosen.label());
                p.render();
            }
        ));
        let actions = gio::SimpleActionGroup::new();
        actions.add_action(&layout);
        p.page.insert_action_group("apps", Some(&actions));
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
        p
    }

    /// Shows the apps or the add-ons (picked in the window's sidebar).
    pub(crate) fn set_shelf(self: &Rc<Self>, shelf: Shelf) {
        if self.shelf.replace(shelf) != shelf {
            self.search.set_text("");
        }
        let (title, search) = match shelf {
            Shelf::Apps => ("Apps", "Search apps"),
            Shelf::AddOns => ("Add-ons", "Search add-ons"),
        };
        self.page.set_title(title);
        self.search.set_placeholder_text(Some(search));
        self.render();
    }

    /// Every app's, add-on's and extension's name, what it is, and its page ("apps",
    /// "addons"): for the sidebar's search.
    pub(crate) fn names(&self) -> Vec<(String, &'static str, &'static str)> {
        let shown = self.shown.borrow();
        shown
            .apps
            .iter()
            .map(|a| match a.category.shelf() {
                Shelf::Apps => (a.name.clone(), "App", "apps"),
                Shelf::AddOns => (a.name.clone(), "Add-on", "addons"),
            })
            .chain(
                shown
                    .extensions
                    .iter()
                    .map(|e| (e.name.clone(), "GNOME extension", "addons")),
            )
            .collect()
    }

    /// Shows what matches `text` (from the sidebar's search) on the page that's showing.
    pub(crate) fn search_for(&self, text: &str) {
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

    /// The shelf's apps (and on Add-ons the extensions) that the search finds, under a
    /// heading each: by category, or by where they come from. Within one, what isn't here
    /// first, then by name.
    fn render(self: &Rc<Self>) {
        while let Some(child) = self.groups.first_child() {
            self.groups.remove(&child);
        }
        let shown = self.shown.borrow();
        let shelf = self.shelf.get();
        let (title, about) = match shelf {
            Shelf::Apps => (
                "Apps",
                "Download or remove them on this computer. A saved app stays saved when you remove it, so new computers still get it.",
            ),
            Shelf::AddOns => (
                "Add-ons",
                "What has no window of its own: GNOME extensions, codecs, fonts, sounds and command-line tools.",
            ),
        };
        self.title.set_label(title);
        self.about.set_label(about);
        let query = self.search.text().to_lowercase();
        let found = |name: &str, id: &str| {
            query.is_empty()
                || name.to_lowercase().contains(&query)
                || id.to_lowercase().contains(&query)
        };
        let mut apps: Vec<&App> = shown
            .apps
            .iter()
            .filter(|a| a.category.shelf() == shelf && found(&a.name, &a.id))
            .collect();
        apps.sort_by_key(|a| (a.installed, a.name.to_lowercase()));
        let mut extensions: Vec<&Extension> = shown
            .extensions
            .iter()
            .filter(|e| shelf == Shelf::AddOns && found(&e.name, &e.uuid))
            .collect();
        extensions.sort_by_key(|e| (e.ok(), e.name.to_lowercase()));

        // (heading, what it is, its rows)
        let mut headings: Vec<(String, Option<&str>, Vec<Item>)> = Vec::new();
        match self.layout.get() {
            Layout::Category => {
                let order: &[Category] = match shelf {
                    Shelf::Apps => &Category::APPS,
                    Shelf::AddOns => &Category::ADD_ONS,
                };
                for c in order {
                    let of = apps.iter().filter(|a| a.category == *c);
                    headings.push((c.title().into(), None, of.map(|a| Item::App(a)).collect()));
                }
                headings.push((
                    "GNOME Extensions".into(),
                    None,
                    extensions.iter().map(|e| Item::Extension(e)).collect(),
                ));
            }
            Layout::From => {
                for s in Source::ALL {
                    let of = apps.iter().filter(|a| a.source == s);
                    headings.push((
                        words::title(s.title()),
                        Some(s.about()),
                        of.map(|a| Item::App(a)).collect(),
                    ));
                }
                headings.push((
                    "From extensions.gnome.org".into(),
                    Some("setup/gnome-extensions.txt"),
                    extensions.iter().map(|e| Item::Extension(e)).collect(),
                ));
            }
        }
        let mut any = false;
        for (heading, what, items) in headings.into_iter().filter(|h| !h.2.is_empty()) {
            any = true;
            let n = items.len();
            let noun = match (shelf, n) {
                (Shelf::Apps, 1) => "app",
                (Shelf::Apps, _) => "apps",
                (Shelf::AddOns, 1) => "add-on",
                (Shelf::AddOns, _) => "add-ons",
            };
            // The heading and its count on one line, what it is under them.
            let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            head.append(
                &gtk::Label::builder()
                    .label(&heading)
                    .xalign(0.0)
                    .css_classes(["heading"])
                    .build(),
            );
            head.append(
                &gtk::Label::builder()
                    .label(format!("{n} {noun}"))
                    .hexpand(true)
                    .xalign(0.0)
                    .css_classes(["dim-label", "caption", "numeric"])
                    .build(),
            );
            let section = gtk::Box::new(gtk::Orientation::Vertical, 6);
            section.append(&head);
            if let Some(what) = what {
                section.append(
                    &gtk::Label::builder()
                        .label(what)
                        .xalign(0.0)
                        .wrap(true)
                        .css_classes(["dim-label", "caption"])
                        .build(),
                );
            }
            // Cards, three to a line (fewer when the window is narrow).
            let flow = gtk::FlowBox::builder()
                .selection_mode(gtk::SelectionMode::None)
                .homogeneous(true)
                .min_children_per_line(1)
                .max_children_per_line(3)
                .column_spacing(8)
                .row_spacing(8)
                .build();
            for item in items {
                let card = match item {
                    Item::App(a) => self.app_card(a),
                    Item::Extension(e) => self.extension_card(e),
                };
                flow.append(&card);
            }
            section.append(&flow);
            self.groups.append(&section);
        }
        if !any {
            self.groups.append(&nothing(shelf, query.is_empty()));
        }
    }

    /// An extension's card: its name, and a download button when it isn't installed and on
    /// (dot install does both).
    fn extension_card(self: &Rc<Self>, e: &Extension) -> gtk::Box {
        let (card, end) = card(
            &icon(None, "application-x-addon-symbolic"),
            &e.name,
            &e.uuid,
        );
        if !e.ok() {
            let tip = if e.installed {
                format!("Turn on {}", e.name)
            } else {
                format!("Download {}", e.name)
            };
            let b = icon_button(Action::Install, &tip);
            b.connect_clicked(glib::clone!(
                #[weak(rename_to = p)]
                self,
                move |_| p.ui.start("install")
            ));
            end.append(&b);
        }
        card
    }

    fn app_card(self: &Rc<Self>, app: &App) -> gtk::Box {
        // Under the name: why it's different (not saved, Ubuntu needs it), else what it is
        // (the list's comment), else its package when that isn't its name.
        let subtitle = if app.desktop_needs {
            "Ubuntu needs it"
        } else if app.state == State::OnlyHere {
            "Only on this computer"
        } else if !app.about.is_empty() && app.about != app.name {
            app.about.as_str()
        } else if app.name != app.id {
            app.id.as_str()
        } else {
            ""
        };
        // An add-on without its own icon: a puzzle piece, or a terminal for a command.
        let stand_in = match app.category {
            Category::Codecs => "application-x-addon-symbolic",
            Category::Tools => "utilities-terminal-symbolic",
            _ => "application-x-executable",
        };
        let (card, end) = card(&icon(app.icon.as_deref(), stand_in), &app.name, subtitle);
        if app.desktop_needs {
            card.set_tooltip_text(Some(
                "Ubuntu's desktop needs it: removing it would also remove the login screen and the desktop, so it can't be removed here",
            ));
        } else if app.state == State::OnlyHere {
            card.set_tooltip_text(Some(state_about(app.state)));
        }
        let spinner = adw::Spinner::builder().visible(false).build();
        end.append(&spinner);
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        for action in applist::actions(app) {
            let tip = match action {
                Action::Install => format!("Download {}", app.name),
                Action::Uninstall => format!("Remove {}", app.name),
            };
            let b = icon_button(action, &tip);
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
        end.append(&buttons);
        card
    }

    /// A button: remove asks first (showing what goes with it); downloading an app from apt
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

    /// Asks before removing, showing what apt would remove with it.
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
                    Err(e) => p.failed(&format!("Couldn't remove {}", app.name), &e),
                }
            }
        ));
    }

    /// Says why an app can't be removed: apt would take Ubuntu's desktop with it.
    fn cant_uninstall(&self, app: &App, goes: &[String]) {
        let body = format!(
            "Ubuntu's desktop needs it: removing it would also remove {}, leaving no login screen or desktop, and Ubuntu's upgrades couldn't tell which Ubuntu this is.",
            applist::takes_desktop(goes).join(", ")
        );
        let dialog =
            adw::AlertDialog::new(Some(&format!("Can't Remove {}", app.name)), Some(&body));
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
        let dialog = adw::AlertDialog::new(Some(&format!("Remove {}?", app.name)), Some(&body));
        dialog.add_responses(&[("cancel", "Cancel"), ("remove", "Remove")]);
        dialog.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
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
                    if response == "remove" {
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
        Action::Install => format!("Downloaded {n}"),
        Action::Uninstall if app.state == State::Installed => {
            format!("Removed {n} here: new computers still get it")
        }
        Action::Uninstall => format!("Removed {n}"),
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

/// The app's icon: its theme name, a file, or the stand-in.
fn icon(name: Option<&str>, stand_in: &str) -> gtk::Image {
    let image = match name {
        Some(n) if n.starts_with('/') => gtk::Image::from_file(n),
        Some(n)
            if gtk::gdk::Display::default()
                .is_some_and(|d| gtk::IconTheme::for_display(&d).has_icon(n)) =>
        {
            gtk::Image::from_icon_name(n)
        }
        _ => {
            let image = gtk::Image::from_icon_name(stand_in);
            image.add_css_class("dim-label"); // a stand-in, lighter than an app's own icon
            image
        }
    };
    image.set_pixel_size(32);
    image.add_css_class("lowres-icon");
    image
}

/// The row's one button, as an icon: download (filled blue, as in the prototype, whatever
/// the accent colour) or remove (only an outline). Its tooltip names the app, and is what a screen reader says.
fn icon_button(action: Action, tip: &str) -> gtk::Button {
    let (icon, look) = match action {
        Action::Install => ("folder-download-symbolic", "download"),
        Action::Uninstall => ("user-trash-symbolic", "outlined"),
    };
    let b = gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(tip)
        .valign(gtk::Align::Center)
        .css_classes(["app-action", look])
        .build();
    b.update_property(&[gtk::accessible::Property::Label(tip)]);
    b
}

/// A card: the icon, the name over one line of what it is (both cut short with "…"), and
/// a box at the end for its button.
fn card(image: &gtk::Image, name: &str, subtitle: &str) -> (gtk::Box, gtk::Box) {
    let card = gtk::Box::builder()
        .spacing(10)
        .css_classes(["card", "app-card"])
        .build();
    image.set_pixel_size(24);
    card.append(image);
    let words = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .valign(gtk::Align::Center)
        .hexpand(true)
        .build();
    words.append(
        &gtk::Label::builder()
            .label(name)
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .max_width_chars(12) // asks for little, so three fit a line; it still fills its card
            .tooltip_text(name)
            .css_classes(["app-card-name"])
            .build(),
    );
    if !subtitle.is_empty() {
        words.append(
            &gtk::Label::builder()
                .label(subtitle)
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .max_width_chars(12) // asks for little, so three fit a line; it still fills its card
                .css_classes(["dim-label", "caption"])
                .build(),
        );
    }
    card.append(&words);
    let end = gtk::Box::builder()
        .spacing(6)
        .valign(gtk::Align::Center)
        .build();
    card.append(&end);
    (card, end)
}

/// An empty page: nothing the search finds, or nothing on this shelf.
fn nothing(shelf: Shelf, no_search: bool) -> adw::StatusPage {
    let (what, icon) = match shelf {
        Shelf::Apps => ("Apps", "view-app-grid-symbolic"),
        Shelf::AddOns => ("Add-ons", "application-x-addon-symbolic"),
    };
    if no_search {
        adw::StatusPage::builder()
            .icon_name(icon)
            .title(format!("No {what}"))
            .description("Nothing here yet.")
            .build()
    } else {
        adw::StatusPage::builder()
            .icon_name("edit-find-symbolic")
            .title(format!("No {what} Found"))
            .description("Nothing here matches the search.")
            .build()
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
