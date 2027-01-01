//! The Apps and Add-ons pages (one page, two shelves, each a line in the window's sidebar):
//! every app the dotfiles know of and the ones you installed yourself, and the add-ons,
//! what has no window of its own (codecs, fonts and sounds, and in Developer mode the
//! command-line tools) with the GNOME extensions. A Filter lays them out by category or by where they come from, one heading
//! each. Each row has one button, as an icon: download it, or remove it (it asks first), and
//! dot_core::applist works out what they change, and only this computer changes. Clicking
//! an app opens its details in a dialog (dot_core::details), with the same button. Nothing
//! here warns: what needs doing shows on the Health page. Downloading an app from apt goes
//! through dot apps' own page (one app), and removing happens here, with a spinner in the row,
//! and the list is read again after each.

use crate::Ui;
use adw::prelude::*;
use dot_core::applist::{self, Action, App, Category, Lists, Shelf, Source, State};
use dot_core::root::Root;
use dot_core::ui::Recorder;
use dot_core::window::apps::{
    Extension, Layout, Look, SearchName, addon_about, addon_look, app_stand_in, display_about,
    display_name, done_text, extension_about, extension_look, extension_name, failure_text,
    flatpak_stays, heading_note, installed_count, quiet_tag, shown, state_about, with_output,
};
use dot_core::window::command::Kind;
use dot_core::window::details;
use dot_core::window::mode::Mode;
use dot_core::window::words;
use gtk::{gio, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// A search result's picture, small enough for the sidebar: an app's own icon when the
/// theme has it, else a tile.
pub(crate) fn small_look(look: &Look) -> gtk::Widget {
    match look {
        Look::Icon(name)
            if name.starts_with('/')
                || gtk::gdk::Display::default()
                    .is_some_and(|d| gtk::IconTheme::for_display(&d).has_icon(name)) =>
        {
            let image = icon(Some(name), "dot-apps-symbolic");
            image.set_pixel_size(28);
            image.upcast()
        }
        Look::Icon(_) => small_tile(("dot-apps-symbolic", "slate")).upcast(),
        Look::Tile(icon, colour) => small_tile((icon, colour)).upcast(),
    }
}

pub(crate) fn small_tile(look: (&str, &str)) -> gtk::Box {
    let t = tile(look);
    t.add_css_class("small");
    if let Some(image) = t.first_child().and_downcast::<gtk::Image>() {
        image.set_pixel_size(16);
    }
    t
}

/// The details dialog's tile: an add-on's colour and icon, big.
fn big_tile(look: (&str, &str)) -> gtk::Box {
    let tile = tile(look);
    tile.add_css_class("big");
    tile.set_margin_top(6);
    tile.set_margin_bottom(6);
    if let Some(image) = tile.first_child().and_downcast::<gtk::Image>() {
        image.set_pixel_size(44);
    }
    tile
}

/// An add-on's coloured tile with its icon.
pub(crate) fn tile((icon, colour): (&str, &str)) -> gtk::Box {
    let tile = gtk::Box::builder()
        .valign(gtk::Align::Center)
        .halign(gtk::Align::Start)
        .hexpand(false)
        .css_classes(["addon-tile", colour])
        .build();
    tile.append(
        &gtk::Image::builder()
            .icon_name(icon)
            .pixel_size(20)
            .hexpand(true)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .build(),
    );
    tile
}

/// What the page shows: the apps and the extensions.
#[derive(Default)]
struct Shown {
    apps: Vec<App>,
    extensions: Vec<Extension>,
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
    group_by: gtk::Box,
    groups: gtk::Box,
    shown: RefCell<Shown>,
    shelf: Cell<Shelf>,
    layout: Cell<Layout>,
    /// Being read again: a second read waits for this one.
    loading: Cell<bool>,
    /// Asked to read again while it was reading.
    again: Cell<bool>,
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
        // Group by: two choices, by kind (category) or by where they come from.
        let choices = gtk::Box::builder()
            .valign(gtk::Align::Center)
            .css_classes(["linked"])
            .build();
        for (label, layout) in [("Kind", Layout::Category), ("Where From", Layout::From)] {
            choices.append(
                &gtk::ToggleButton::builder()
                    .label(label)
                    .action_name("apps.layout")
                    .action_target(&layout.word().to_variant())
                    .build(),
            );
        }
        let group_by = gtk::Box::builder()
            .spacing(8)
            .valign(gtk::Align::Center)
            .build();
        group_by.append(
            &gtk::Label::builder()
                .label("Group by")
                .css_classes(["dim-label", "caption"])
                .build(),
        );
        group_by.append(&choices);
        let words_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(4)
            .hexpand(true)
            .build();
        words_box.append(&title);
        words_box.append(&about);
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        top.append(&words_box);
        top.append(&group_by);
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
            group_by,
            groups,
            shown: RefCell::default(),
            shelf: Cell::new(Shelf::Apps),
            layout: Cell::new(Layout::Category),
            loading: Cell::new(false),
            again: Cell::new(false),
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

    /// Every app's, add-on's and extension's name (as the mode shows it), what it is, and
    /// its page, for the sidebar's search.
    pub(crate) fn names(&self, mode: Mode) -> Vec<SearchName> {
        let read = self.shown.borrow();
        read.apps
            .iter()
            .map(|a| SearchName {
                look: match (a.category.shelf(), &a.icon) {
                    (Shelf::Apps, Some(icon)) => Look::Icon(icon.clone()),
                    (Shelf::Apps, None) => {
                        let (icon, colour) = app_stand_in(a);
                        Look::Tile(icon, colour)
                    }
                    (Shelf::AddOns, _) => {
                        let (icon, colour) = addon_look(a);
                        Look::Tile(icon, colour)
                    }
                },
                name: display_name(a, mode),
                kind: match a.category.shelf() {
                    Shelf::Apps => "App",
                    Shelf::AddOns => "Add-on",
                },
                page: match a.category.shelf() {
                    Shelf::Apps => "apps",
                    Shelf::AddOns => "addons",
                },
                hidden_in_plain: !shown(a, Mode::Plain),
            })
            .chain(read.extensions.iter().map(|e| SearchName {
                name: extension_name(e, mode),
                kind: "GNOME extension",
                page: "addons",
                hidden_in_plain: false,
                look: {
                    let (icon, colour) = extension_look(e);
                    Look::Tile(icon, colour)
                },
            }))
            .collect()
    }

    /// Shows what matches `text` (from the sidebar's search) on the page that's showing.
    pub(crate) fn search_for(&self, text: &str) {
        self.search.set_text(text);
    }

    /// Reads the apps again (in the background), then shows them.
    pub(crate) fn load(self: &Rc<Self>) {
        // Asked again while it reads: read again once it's done, as that read may have
        // started before the change.
        if self.loading.replace(true) {
            self.again.set(true);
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
                    (applist::list(&facts), dot_core::details::extensions(&paths))
                })
                .await;
                p.loading.set(false);
                if let Ok((apps, extensions)) = read {
                    *p.shown.borrow_mut() = Shown { apps, extensions };
                }
                p.stack.set_visible_child_name("list");
                p.render();
                if p.again.replace(false) {
                    p.load();
                }
            }
        ));
    }

    /// The shelf's apps (and on Add-ons the extensions) that the search finds, under a
    /// heading each: by kind, or by where they come from, and by name within one. Under the
    /// title, how many are installed: every app is optional, so nothing warns.
    pub(crate) fn render(self: &Rc<Self>) {
        while let Some(child) = self.groups.first_child() {
            self.groups.remove(&child);
        }
        let read = self.shown.borrow();
        let shelf = self.shelf.get();
        let mode = self.ui.mode();
        self.title.set_label(match shelf {
            Shelf::Apps => "Apps",
            Shelf::AddOns => "Add-ons",
        });
        // Group by lays out the apps, but the add-ons have one layout.
        self.group_by.set_visible(shelf == Shelf::Apps);
        let query = self.search.text().to_lowercase();
        if shelf == Shelf::AddOns {
            self.render_addons(&read, mode, &query);
            return;
        }
        let all: Vec<&App> = read
            .apps
            .iter()
            .filter(|a| a.category.shelf() == shelf && shown(a, mode))
            .collect();
        self.about.set_label(&installed_count(
            all.iter().filter(|a| a.installed).count(),
            all.len(),
        ));
        let found = |name: &str, id: &str| {
            query.is_empty()
                || name.to_lowercase().contains(&query)
                || id.to_lowercase().contains(&query)
        };
        // An app is found by its kind too: "browser" finds the web browsers.
        let mut apps: Vec<&App> = read
            .apps
            .iter()
            .filter(|a| {
                a.category.shelf() == shelf
                    && shown(a, mode)
                    && (found(&a.name, &a.id)
                        || found(&display_name(a, mode), "")
                        || found(&a.kind, ""))
            })
            .collect();
        apps.sort_by_key(|a| display_name(a, mode).to_lowercase());
        let mut extensions: Vec<&Extension> = read
            .extensions
            .iter()
            .filter(|e| {
                shelf == Shelf::AddOns
                    && (found(&e.name, &e.uuid) || found(&extension_name(e, mode), ""))
            })
            .collect();
        extensions.sort_by_key(|e| (e.ok(), extension_name(e, mode).to_lowercase()));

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
                        heading_note(s, mode),
                        of.map(|a| Item::App(a)).collect(),
                    ));
                }
                headings.push((
                    "From extensions.gnome.org".into(),
                    (mode == Mode::Developer).then_some("setup/gnome-extensions.txt"),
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
            // Cards, two to a line (one when the window is narrow).
            let flow = two_a_line();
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

    /// The Add-ons page: how many are installed under its title, then the codecs, fonts and
    /// sounds (and in Developer mode the command-line tools) and the GNOME extensions, as
    /// cards two to a line, by name. An extension has its on/off switch. Anything not here
    /// is faded, with Install.
    fn render_addons(self: &Rc<Self>, read: &Shown, mode: Mode, query: &str) {
        let found = |name: &str, id: &str| {
            query.is_empty()
                || name.to_lowercase().contains(query)
                || id.to_lowercase().contains(query)
        };
        let others: Vec<&App> = read
            .apps
            .iter()
            .filter(|a| a.category.shelf() == Shelf::AddOns && shown(a, mode))
            .collect();
        self.about.set_label(&installed_count(
            others.iter().filter(|a| a.installed).count()
                + read.extensions.iter().filter(|e| e.installed).count(),
            others.len() + read.extensions.len(),
        ));
        let mut any = false;
        for c in Category::ADD_ONS {
            let mut apps: Vec<&App> = others
                .iter()
                .copied()
                .filter(|a| {
                    a.category == c
                        && (found(&a.name, &a.id)
                            || found(&display_name(a, mode), "")
                            || found(&a.about, ""))
                })
                .collect();
            if apps.is_empty() {
                continue;
            }
            any = true;
            apps.sort_by_key(|a| display_name(a, mode).to_lowercase());
            let section = section(c.title(), apps.len());
            let flow = two_a_line();
            for a in apps {
                flow.append(&self.app_card(a));
            }
            section.append(&flow);
            self.groups.append(&section);
        }
        let mut extensions: Vec<&Extension> = read
            .extensions
            .iter()
            .filter(|e| found(&e.name, &e.uuid) || found(&extension_name(e, mode), ""))
            .collect();
        extensions.sort_by_key(|e| extension_name(e, mode).to_lowercase());
        if !extensions.is_empty() {
            any = true;
            let section = section("GNOME Extensions", extensions.len());
            let flow = two_a_line();
            for e in extensions {
                flow.append(&self.extension_card(e));
            }
            section.append(&flow);
            self.groups.append(&section);
        }
        if !any {
            self.groups
                .append(&nothing(Shelf::AddOns, query.is_empty()));
        }
    }

    /// An extension's card: its tile, name and description, with its on/off switch at the
    /// end (the switch says whether it's on), or Install, and a faded tile, when it isn't here.
    /// The card and its ⋯ menu open its details, where its Settings are.
    fn extension_card(self: &Rc<Self>, e: &Extension) -> gtk::Box {
        let mode = self.ui.mode();
        let name = extension_name(e, mode);
        let about = match mode {
            Mode::Plain => extension_about(e, mode),
            Mode::Developer if e.about.is_empty() => e.uuid.clone(),
            Mode::Developer => e.about.clone(),
        };
        let card = gtk::Box::builder()
            .spacing(12)
            .css_classes(["card", "addon-card"])
            .build();
        let inner = gtk::Box::builder().spacing(12).hexpand(true).build();
        let looks = tile(extension_look(e));
        looks.set_valign(gtk::Align::Start);
        if !e.installed {
            looks.add_css_class("faded");
        }
        inner.append(&looks);
        let words = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .valign(gtk::Align::Center)
            .hexpand(true)
            .build();
        words.append(
            &gtk::Label::builder()
                .label(&name)
                .xalign(0.0)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .max_width_chars(14)
                .css_classes(["heading"])
                .build(),
        );
        if !about.is_empty() {
            words.append(
                &gtk::Label::builder()
                    .label(&about)
                    .xalign(0.0)
                    .wrap(true)
                    .lines(2)
                    .ellipsize(gtk::pango::EllipsizeMode::End)
                    .max_width_chars(18)
                    .tooltip_text(&about)
                    .css_classes(["dim-label", "caption"])
                    .build(),
            );
        }
        inner.append(&words);
        let open = gtk::Button::builder()
            .child(&inner)
            .hexpand(true)
            .tooltip_text(format!("{name}: details"))
            .css_classes(["flat", "app-open"])
            .build();
        open.update_property(&[gtk::accessible::Property::Label(&format!(
            "{name}: details"
        ))]);
        let shown = e.clone();
        open.connect_clicked(glib::clone!(
            #[weak(rename_to = p)]
            self,
            move |_| p.show_extension_details(&shown)
        ));
        card.append(&open);
        if e.installed {
            let switch = gtk::Switch::builder()
                .active(e.enabled)
                .valign(gtk::Align::Center)
                .tooltip_text(if e.saved_off {
                    format!("{name}: switched off on every computer you set up")
                } else {
                    format!("{name}: on or off")
                })
                .build();
            switch.update_property(&[gtk::accessible::Property::Label(&format!(
                "{name}: on or off"
            ))]);
            let uuid = e.uuid.clone();
            switch.connect_state_set(glib::clone!(
                #[weak(rename_to = p)]
                self,
                #[upgrade_or]
                glib::Propagation::Proceed,
                move |_, on| {
                    p.switch_extension(uuid.clone(), on);
                    glib::Propagation::Proceed
                }
            ));
            card.append(&switch);
        } else {
            let b = install_button(&name);
            b.connect_clicked(glib::clone!(
                #[weak(rename_to = p)]
                self,
                move |_| p.download_extension()
            ));
            card.append(&b);
        }
        let (menu, more) = more_button(&name);
        let details = menu_item(&menu, "Details");
        let shown = e.clone();
        details.connect_clicked(glib::clone!(
            #[weak(rename_to = p)]
            self,
            #[weak]
            more,
            move |_| {
                more.popdown();
                p.show_extension_details(&shown);
            }
        ));
        card.append(&more);
        card
    }

    /// Switches an extension on or off, here and in the saved list for every computer
    /// (dot_core::applist::switch_extension), then reads every page again: the list is a
    /// change to save, and Health checks against it.
    fn switch_extension(self: &Rc<Self>, uuid: String, on: bool) {
        let paths = self.ui.paths.clone();
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = p)]
            self,
            async move {
                let done =
                    gio::spawn_blocking(move || applist::switch_extension(&paths, &uuid, on)).await;
                if let Ok(Err(why)) = done {
                    p.failed(
                        if on {
                            "Couldn't switch it on"
                        } else {
                            "Couldn't switch it off"
                        },
                        &why,
                    );
                }
                p.ui.after_command();
            }
        ));
    }

    /// Downloads an extension that isn't here: Your Settings and Desktop does it (one
    /// switched off for every computer comes down off).
    fn download_extension(&self) {
        self.ui.start("install");
    }

    /// An app's or an add-on's card: its icon (an add-on's coloured tile), its name, what
    /// it is on up to two lines, and a quiet tag when it was removed here or isn't saved.
    /// At its end, a button only when there's something to do (Install when it isn't here,
    /// Save when it's here but not saved), then a ⋯ menu with Details and Remove. Every
    /// app is optional: one that isn't here is faded, never a warning.
    fn app_card(self: &Rc<Self>, app: &App) -> gtk::Box {
        let mode = self.ui.mode();
        let name = display_name(app, mode);
        let addon = app.category.shelf() == Shelf::AddOns;
        let subtitle = if app.desktop_needs {
            "Ubuntu needs it".to_owned()
        } else if addon {
            addon_about(app, mode)
        } else {
            app.kind.clone()
        };
        let picture: gtk::Widget = if addon {
            tile(addon_look(app)).upcast()
        } else if app.icon.is_some() {
            let image = icon(app.icon.as_deref(), "application-x-executable");
            image.set_pixel_size(40);
            image.upcast()
        } else {
            tile(app_stand_in(app)).upcast()
        };
        picture.set_valign(gtk::Align::Center);
        if !app.installed {
            picture.add_css_class("faded");
        }
        let card = gtk::Box::builder()
            .spacing(6)
            .css_classes(["card", "quiet-card"])
            .build();
        if app.desktop_needs {
            card.set_tooltip_text(Some(
                "Ubuntu's desktop needs it: removing it would also remove the login screen and the desktop, so it can't be removed here",
            ));
        }
        let inner = gtk::Box::builder().spacing(12).hexpand(true).build();
        inner.append(&picture);
        let words = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .valign(gtk::Align::Center)
            .hexpand(true)
            .build();
        words.append(
            &gtk::Label::builder()
                .label(&name)
                .xalign(0.0)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                // Asks for little, so two cards fit a line, but it still fills its card.
                .max_width_chars(14)
                .css_classes(["heading"])
                .build(),
        );
        if !subtitle.is_empty() {
            words.append(
                &gtk::Label::builder()
                    .label(&subtitle)
                    .xalign(0.0)
                    .wrap(true)
                    .lines(2)
                    .ellipsize(gtk::pango::EllipsizeMode::End)
                    .max_width_chars(18)
                    .tooltip_text(&subtitle)
                    .css_classes(["dim-label", "caption"])
                    .build(),
            );
        }
        if let Some(tag) = quiet_tag(app.state) {
            words.append(
                &gtk::Label::builder()
                    .label(tag)
                    .halign(gtk::Align::Start)
                    .margin_top(4)
                    .tooltip_text(state_about(app.state, mode))
                    .css_classes(["addon-chip"])
                    .build(),
            );
        }
        inner.append(&words);
        let open = gtk::Button::builder()
            .child(&inner)
            .hexpand(true)
            .tooltip_text(format!("{name}: details"))
            .css_classes(["flat", "app-open"])
            .build();
        open.update_property(&[gtk::accessible::Property::Label(&format!(
            "{name}: details"
        ))]);
        card.append(&open);
        let spinner = adw::Spinner::builder()
            .visible(false)
            .valign(gtk::Align::Center)
            .build();
        card.append(&spinner);
        let buttons = gtk::Box::builder()
            .spacing(6)
            .valign(gtk::Align::Center)
            .build();
        let actions = applist::actions(app);
        if actions.contains(&Action::Install) {
            let b = install_button(&name);
            let shown = app.clone();
            b.connect_clicked(glib::clone!(
                #[weak(rename_to = p)]
                self,
                #[weak]
                buttons,
                #[weak]
                spinner,
                move |_| p.act(&shown, Action::Install, &buttons, &spinner)
            ));
            buttons.append(&b);
        } else if applist::can_save(app) {
            let b = gtk::Button::builder()
                .label("Save")
                .valign(gtk::Align::Center)
                .tooltip_text(format!("Save {name}, so new computers get it too"))
                .css_classes(["pill", "small-pill"])
                .build();
            let shown = app.clone();
            b.connect_clicked(glib::clone!(
                #[weak(rename_to = p)]
                self,
                move |_| p.save(&shown)
            ));
            buttons.append(&b);
        }
        card.append(&buttons);
        // The ⋯ menu: Details, and Remove… (asks first) or why it can't be removed.
        let (menu, more) = more_button(&name);
        let details = menu_item(&menu, "Details");
        let shown = app.clone();
        details.connect_clicked(glib::clone!(
            #[weak(rename_to = p)]
            self,
            #[weak]
            more,
            #[weak]
            buttons,
            #[weak]
            spinner,
            move |_| {
                more.popdown();
                p.show_details(&shown, &buttons, &spinner);
            }
        ));
        if actions.contains(&Action::Uninstall) {
            let remove = menu_item(&menu, "Remove…");
            let shown = app.clone();
            remove.connect_clicked(glib::clone!(
                #[weak(rename_to = p)]
                self,
                #[weak]
                more,
                #[weak]
                buttons,
                #[weak]
                spinner,
                move |_| {
                    more.popdown();
                    p.act(&shown, Action::Uninstall, &buttons, &spinner);
                }
            ));
        } else if app.desktop_needs {
            let needs = menu_item(&menu, "Ubuntu needs it");
            needs.set_sensitive(false);
            needs.set_tooltip_text(Some(
                "Ubuntu's desktop needs it: removing it would also remove the login screen and the desktop",
            ));
        }
        card.append(&more);
        let shown = app.clone();
        open.connect_clicked(glib::clone!(
            #[weak(rename_to = p)]
            self,
            #[weak]
            buttons,
            #[weak]
            spinner,
            move |_| p.show_details(&shown, &buttons, &spinner)
        ));
        card
    }

    /// Saves an app that's only on this computer to its list, so new computers get it too
    /// (Save to GitHub sends it), then reads the page again.
    fn save(self: &Rc<Self>, app: &App) {
        let before = Lists::read(&self.ui.paths);
        let Some(after) = applist::saved(&before, app) else {
            return;
        };
        let name = display_name(app, self.ui.mode());
        match after.write(&self.ui.paths, &before) {
            Ok(()) => {
                self.ui.toast(&format!(
                    "{name} is saved: new computers get it too once you Save to GitHub"
                ));
                // The list changed: the Overview, the badge and Health say there's
                // something to save, and this page reloads.
                self.ui.after_command();
            }
            Err(why) => self.failed(&format!("Couldn't save {name}"), &why),
        }
    }

    /// The app's details, in a dialog: its icon and name, what it is and where it's from,
    /// its button (Open as well, when it has a window), then where it stands here and on
    /// new computers, its package, version, size and updates, and its website. The
    /// button does what the card's does, and closes the dialog first.
    fn show_details(self: &Rc<Self>, app: &App, buttons: &gtk::Box, spinner: &adw::Spinner) {
        let facts = dot_core::details::facts(app);
        let mode = self.ui.mode();
        let name = display_name(app, mode);
        // An app: what kind it is, as on its card. An add-on: what its list says.
        let about = if app.category.shelf() == Shelf::Apps {
            app.kind.clone()
        } else {
            display_about(app, mode)
        };
        // An app without an icon of its own gets its card's tile, big.
        let picture: gtk::Widget = if app.icon.is_none() && app.category.shelf() == Shelf::Apps {
            big_tile(app_stand_in(app)).upcast()
        } else {
            icon(app.icon.as_deref(), "application-x-executable").upcast()
        };
        let (dialog, body, actions) =
            details_top(&name, &picture, &about, details::chip(app.source));
        if let Some(launcher) = dot_core::details::launcher(app, &self.ui.paths.home) {
            let open = gtk::Button::builder()
                .label("Open")
                .css_classes(["pill"])
                .build();
            open.connect_clicked(glib::clone!(
                #[weak]
                dialog,
                #[weak(rename_to = p)]
                self,
                move |_| {
                    let started = std::process::Command::new("gio")
                        .arg("launch")
                        .arg(&launcher)
                        .stdin(std::process::Stdio::null())
                        .spawn();
                    match started {
                        Ok(mut child) => {
                            // gio launch returns once the app has started: wait for it
                            // elsewhere, so it isn't left behind as a zombie.
                            std::thread::spawn(move || child.wait());
                            dialog.close();
                        }
                        Err(e) => p.failed("Couldn't open it", &format!("gio launch: {e}")),
                    }
                }
            ));
            actions.append(&open);
        }
        for action in applist::actions(app) {
            let b = match action {
                Action::Install => gtk::Button::builder()
                    .child(
                        &adw::ButtonContent::builder()
                            .icon_name("folder-download-symbolic")
                            .label("Install")
                            .build(),
                    )
                    .css_classes(["pill", "suggested-action"])
                    .build(),
                Action::Uninstall => {
                    let tip = format!("Remove {name}");
                    let b = icon_button(action, &tip);
                    b.set_size_request(42, 42);
                    b
                }
            };
            let app = app.clone();
            b.connect_clicked(glib::clone!(
                #[weak]
                dialog,
                #[weak(rename_to = p)]
                self,
                #[weak]
                buttons,
                #[weak]
                spinner,
                move |_| {
                    dialog.close();
                    p.act(&app, action, &buttons, &spinner);
                }
            ));
            actions.append(&b);
        }
        if applist::can_save(app) {
            let b = gtk::Button::builder()
                .label("Save")
                .tooltip_text("Save it, so new computers get it too")
                .css_classes(["pill"])
                .build();
            let shown = app.clone();
            b.connect_clicked(glib::clone!(
                #[weak]
                dialog,
                #[weak(rename_to = p)]
                self,
                move |_| {
                    dialog.close();
                    p.save(&shown);
                }
            ));
            actions.append(&b);
        }
        let note = app
            .desktop_needs
            .then_some("Ubuntu's desktop needs it, so it can't be removed here.");
        self.details_bottom(
            &dialog,
            &body,
            &actions,
            note,
            details::rows(app, &facts, self.ui.mode()),
            facts.site,
        );
    }

    /// A GNOME extension's details: what it is, its version and website, where it stands
    /// here, and **Download** (or **Turn On**) when it isn't installed and on, which runs
    /// dot install as the card's button does, and **Settings** when it has its own.
    fn show_extension_details(self: &Rc<Self>, e: &Extension) {
        let mode = self.ui.mode();
        let (dialog, body, actions) = details_top(
            &extension_name(e, mode),
            // The same coloured tile as its card, bigger.
            big_tile(extension_look(e)).upcast_ref(),
            &extension_about(e, mode),
            "From extensions.gnome.org",
        );
        if !e.ok() {
            let label = if e.installed { "Turn On" } else { "Download" };
            let b = gtk::Button::builder()
                .child(
                    &adw::ButtonContent::builder()
                        .icon_name("folder-download-symbolic")
                        .label(label)
                        .build(),
                )
                .css_classes(["pill", "suggested-action"])
                .build();
            let (uuid, installed) = (e.uuid.clone(), e.installed);
            b.connect_clicked(glib::clone!(
                #[weak]
                dialog,
                #[weak(rename_to = p)]
                self,
                move |_| {
                    dialog.close();
                    if installed {
                        p.switch_extension(uuid.clone(), true);
                    } else {
                        p.download_extension();
                    }
                }
            ));
            actions.append(&b);
        } else if e.prefs {
            let b = gtk::Button::builder()
                .label("Settings")
                .css_classes(["pill"])
                .build();
            let uuid = e.uuid.clone();
            b.connect_clicked(glib::clone!(
                #[weak]
                dialog,
                #[weak(rename_to = p)]
                self,
                move |_| {
                    let started = std::process::Command::new("gnome-extensions")
                        .args(["prefs", &uuid])
                        .stdin(std::process::Stdio::null())
                        .spawn();
                    match started {
                        Ok(mut child) => {
                            std::thread::spawn(move || child.wait());
                            dialog.close();
                        }
                        Err(e) => p.failed(
                            "Couldn't open its settings",
                            &format!("gnome-extensions prefs: {e}"),
                        ),
                    }
                }
            ));
            actions.append(&b);
        }
        let rows = details::extension_rows(
            e.installed,
            e.enabled,
            e.version.as_deref(),
            &e.uuid,
            self.ui.mode(),
        );
        self.details_bottom(&dialog, &body, &actions, None, rows, e.url.clone());
    }

    /// The dialog's lower half: its buttons (if any), a note, the details and the website,
    /// then it opens.
    fn details_bottom(
        &self,
        dialog: &adw::Dialog,
        body: &gtk::Box,
        actions: &gtk::Box,
        note: Option<&str>,
        rows: Vec<details::Row>,
        site: Option<String>,
    ) {
        if actions.first_child().is_some() {
            body.append(actions);
        }
        if let Some(note) = note {
            body.append(
                &gtk::Label::builder()
                    .label(note)
                    .wrap(true)
                    .justify(gtk::Justification::Center)
                    .margin_bottom(12)
                    .css_classes(["dim-label", "caption"])
                    .build(),
            );
        }
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build();
        for r in rows {
            let row = adw::ActionRow::builder()
                .title(r.what)
                .subtitle(&r.value)
                .subtitle_selectable(true)
                .css_classes(["property"])
                .build();
            if r.mono {
                row.add_css_class("monospace");
            }
            list.append(&row);
        }
        if let Some(site) = site {
            let row = adw::ActionRow::builder()
                .title(
                    site.trim_start_matches("https://")
                        .trim_start_matches("http://")
                        .trim_end_matches('/'),
                )
                .tooltip_text(format!("Open {site}"))
                .activatable(true)
                .build();
            row.add_suffix(&gtk::Image::from_icon_name("adw-external-link-symbolic"));
            let window = self.ui.window.clone();
            row.connect_activated(move |_| {
                gtk::UriLauncher::new(&site).launch(Some(&window), gio::Cancellable::NONE, |_| {})
            });
            list.append(&row);
        }
        body.append(&list);
        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::builder().show_title(false).build());
        view.set_content(Some(
            &gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .propagate_natural_height(true)
                .child(body)
                .build(),
        ));
        dialog.set_child(Some(&view));
        dialog.present(Some(&self.ui.window));
    }

    /// A button: remove asks first (showing what goes with it), and downloading an app from apt
    /// goes through dot apps' page, and a Flatpak installs here.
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
            Action::Install => self.run(app.clone(), action, vec![], buttons, spinner),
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
        let docker = app.source == Source::Docker;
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
                let ask = if p.ui.mode() == Mode::Plain {
                    "Ubuntu"
                } else {
                    "apt"
                };
                let preview = if flatpak || docker {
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
                    .unwrap_or_else(|_| Err(format!("couldn't ask {ask}")))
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
            flatpak_stays(&app.id, self.ui.mode())
        } else if app.source == Source::Docker {
            format!(
                "This removes {}'s container and its image (several GB). Your library and its secret key stay on this computer, so installing it again picks up where you left off.",
                app.name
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
        // Saved apps that go with it are left off here too, or they'd bring it back.
        let along: Vec<App> = applist::goes_along(&self.shown.borrow().apps, &app, &goes)
            .into_iter()
            .cloned()
            .collect();
        if app.state == State::Installed {
            body += if along.is_empty() {
                "\n\nOnly this computer changes: it stays saved, so new computers still get it."
            } else {
                "\n\nOnly this computer changes: they stay saved, so new computers still get them."
            };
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
                        p.run(
                            app.clone(),
                            Action::Uninstall,
                            along.clone(),
                            &buttons,
                            &spinner,
                        );
                    }
                }
            ),
        );
        dialog.present(Some(&self.ui.window));
    }

    /// Does what the button says (uninstalling, or installing a Flatpak, in the background),
    /// then says so and reads the apps again. `along`: the saved apps that go with it.
    fn run(
        self: &Rc<Self>,
        app: App,
        action: Action,
        along: Vec<App>,
        buttons: &gtk::Box,
        spinner: &adw::Spinner,
    ) {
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
                    for a in &along {
                        after = applist::edited(&after, a, applist::Change::LeaveOffHere);
                    }
                    after.write(&paths, &before)
                })
                .await
                .unwrap_or_else(|_| Err("it stopped partway".into()));
                p.ui.running.set(false);
                match result {
                    Ok(()) => p.ui.toasts.add_toast(adw::Toast::new(&done)),
                    Err(e) => p.failed(&format!("Couldn't change {name}"), &e),
                }
                // Every page, even when it failed partway: the Overview and Health show
                // what's on this computer now, not just this page.
                p.ui.after_command();
            }
        ));
    }

    fn failed(&self, heading: &str, why: &str) {
        let (body, details) = failure_text(why, self.ui.mode() == Mode::Plain);
        let dialog = adw::AlertDialog::new(Some(heading), Some(&body));
        if let Some(details) = details {
            let expander = gtk::Expander::builder()
                .label("Details")
                .child(&crate::native::mono(&details))
                .build();
            dialog.set_extra_child(Some(&expander));
        }
        dialog.add_response("ok", "OK");
        dialog.present(Some(&self.ui.window));
    }
}

fn busy(buttons: &gtk::Box, spinner: &adw::Spinner, on: bool) {
    buttons.set_visible(!on);
    spinner.set_visible(on);
}

/// The details dialog's upper half: the icon, the name, what it is and where it's from,
/// and an empty row for its buttons, which the caller fills.
fn details_top(
    name: &str,
    picture: &gtk::Widget,
    about: &str,
    chip: &str,
) -> (adw::Dialog, gtk::Box, gtk::Box) {
    let body = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .margin_start(24)
        .margin_end(24)
        .margin_bottom(24)
        .build();
    if let Some(image) = picture.downcast_ref::<gtk::Image>() {
        image.set_pixel_size(64);
        image.add_css_class("details-icon");
    }
    picture.set_halign(gtk::Align::Center);
    body.append(picture);
    body.append(
        &gtk::Label::builder()
            .label(name)
            .wrap(true)
            .justify(gtk::Justification::Center)
            .css_classes(["title-2"])
            .build(),
    );
    if !about.is_empty() {
        body.append(
            &gtk::Label::builder()
                .label(about)
                .wrap(true)
                .justify(gtk::Justification::Center)
                .css_classes(["dim-label"])
                .build(),
        );
    }
    body.append(
        &gtk::Label::builder()
            .label(chip)
            .halign(gtk::Align::Center)
            .margin_top(4)
            .css_classes(["details-chip"])
            .build(),
    );
    let dialog = adw::Dialog::builder()
        .title(name)
        .content_width(460)
        .build();
    let actions = gtk::Box::builder()
        .spacing(8)
        .halign(gtk::Align::Center)
        .margin_top(14)
        .margin_bottom(12)
        .build();
    (dialog, body, actions)
}

/// The app's icon: its theme name, a file, or the stand-in.
/// A heading with its count ("4 add-ons"), the section's rows going under it.
fn section(heading: &str, n: usize) -> gtk::Box {
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    head.append(
        &gtk::Label::builder()
            .label(heading)
            .xalign(0.0)
            .css_classes(["heading"])
            .build(),
    );
    head.append(
        &gtk::Label::builder()
            .label(format!("{n} {}", if n == 1 { "add-on" } else { "add-ons" }))
            .hexpand(true)
            .xalign(0.0)
            .css_classes(["dim-label", "caption", "numeric"])
            .build(),
    );
    let section = gtk::Box::new(gtk::Orientation::Vertical, 8);
    section.append(&head);
    section
}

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

/// A list of cards, two to a line (one when the window is narrow).
fn two_a_line() -> gtk::FlowBox {
    gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .homogeneous(true)
        .min_children_per_line(1)
        .max_children_per_line(2)
        .column_spacing(8)
        .row_spacing(8)
        .build()
}

/// A card's Install button: plain, since installing is an offer.
fn install_button(name: &str) -> gtk::Button {
    gtk::Button::builder()
        .label("Install")
        .valign(gtk::Align::Center)
        .tooltip_text(format!("Install {name}"))
        .css_classes(["pill", "small-pill"])
        .build()
}

/// A card's ⋯ button, and the box its menu's items go in.
fn more_button(name: &str) -> (gtk::Box, gtk::MenuButton) {
    let menu = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    let more = gtk::MenuButton::builder()
        .icon_name("view-more-symbolic")
        .popover(&gtk::Popover::builder().child(&menu).build())
        .valign(gtk::Align::Center)
        .tooltip_text(format!("More for {name}"))
        .css_classes(["flat"])
        .build();
    (menu, more)
}

/// An item of a ⋯ menu.
fn menu_item(menu: &gtk::Box, label: &str) -> gtk::Button {
    let b = gtk::Button::builder()
        .label(label)
        .css_classes(["flat"])
        .build();
    if let Some(l) = b.child().and_downcast::<gtk::Label>() {
        l.set_xalign(0.0);
    }
    menu.append(&b);
    b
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
