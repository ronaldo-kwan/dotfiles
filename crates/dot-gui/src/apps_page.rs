//! The Apps page: the apps that need a look first, then every app the dotfiles know of and
//! the ones you installed yourself, by where they come from, each with where it stands on
//! this computer and a button for what makes sense (dot_core::applist works these out);
//! then the GNOME extensions. A group of more than five shows three until you ask for all.
//! (The setup jobs, the NVIDIA driver and the firewall, are on the Health page.) Install
//! goes through dot apps' own page (one app); the rest happens here, with a spinner in the
//! row, and the list is read again after each.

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

/// What the page shows: the apps and the extensions.
#[derive(Default)]
struct Shown {
    apps: Vec<App>,
    extensions: Vec<Extension>,
}

pub(crate) struct AppsPage {
    ui: Rc<Ui>,
    pub(crate) page: adw::NavigationPage,
    stack: gtk::Stack,
    search: gtk::SearchEntry,
    filter: adw::ToggleGroup,
    summary: gtk::Label,
    groups: gtk::Box,
    shown: RefCell<Shown>,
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
        let filter = adw::ToggleGroup::new();
        for (name, label) in [
            ("all", "All"),
            ("here", "Installed"),
            ("missing", "Not Installed"),
            ("unsaved", "Not Saved"),
        ] {
            filter.add(adw::Toggle::builder().name(name).label(label).build());
        }
        filter.set_active_name(Some("all"));
        let summary = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .css_classes(["dim-label"])
            .build();
        let everything = gtk::Button::builder()
            .label("Set Up All…")
            .tooltip_text("dot apps: every app and setup job still to do, as a checklist")
            .valign(gtk::Align::Center)
            .css_classes(["pill", "suggested-action"])
            .build();
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        top.append(&summary);
        summary.set_hexpand(true);
        top.append(&everything);
        let groups = gtk::Box::new(gtk::Orientation::Vertical, 24);
        let body = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(18)
            .margin_top(18)
            .margin_bottom(24)
            .margin_start(12)
            .margin_end(12)
            .build();
        body.append(&top);
        body.append(&search);
        body.append(&filter);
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
        let p = Rc::new(AppsPage {
            ui: ui.clone(),
            page,
            stack,
            search,
            filter,
            summary,
            groups,
            shown: RefCell::default(),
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
        p.filter.connect_active_name_notify(glib::clone!(
            #[weak]
            p,
            move |_| p.render()
        ));
        everything.connect_clicked(glib::clone!(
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

    /// Shows the apps that match `text` (from the sidebar's search).
    pub(crate) fn search_for(&self, text: &str) {
        self.filter.set_active_name(Some("all"));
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

    /// Shows what was read, as the search and the filter pick.
    fn render(self: &Rc<Self>) {
        while let Some(child) = self.groups.first_child() {
            self.groups.remove(&child);
        }
        let shown = self.shown.borrow();
        let count = |s: State| shown.apps.iter().filter(|a| a.state == s).count();
        let mut said = Vec::new();
        for (s, what) in [
            (State::Missing, "not installed here"),
            (State::NotSaved, "not saved"),
            (State::RemovedElsewhere, "removed on another computer"),
        ] {
            let n = count(s);
            if n > 0 {
                said.push(format!("{n} {what}"));
            }
        }
        let installed = shown.apps.iter().filter(|a| a.installed).count();
        self.summary.set_label(&if said.is_empty() {
            format!("{installed} apps here, all saved and as they should be.")
        } else {
            format!("{installed} apps here; {}.", said.join(", "))
        });

        let query = self.search.text().to_lowercase();
        let filter = self.filter.active_name().unwrap_or_default();
        let matches = |a: &App| {
            (query.is_empty()
                || a.name.to_lowercase().contains(&query)
                || a.id.to_lowercase().contains(&query))
                && match filter.as_str() {
                    "here" => a.installed,
                    "missing" => !a.installed && a.state != State::Removed,
                    "unsaved" => matches!(a.state, State::NotSaved | State::NotForNew),
                    _ => true,
                }
        };
        // Only the whole list folds: a search or a filter shows everything it finds.
        let whole = filter == "all" && query.is_empty();
        let ext_ok = |e: &Extension| e.installed && e.enabled;
        let needs = shown
            .apps
            .iter()
            .filter(|a| a.state.wants_attention())
            .count()
            + shown.extensions.iter().filter(|e| !ext_ok(e)).count();
        self.ui.set_badge("apps", needs);
        let mut any = false;
        if whole {
            let look: Vec<&App> = shown
                .apps
                .iter()
                .filter(|a| a.state.wants_attention())
                .collect();
            if !look.is_empty() {
                any = true;
                let group = adw::PreferencesGroup::builder()
                    .title(format!("Needs a Look · {}", look.len()))
                    .description("Each says what it needs; the button does it")
                    .build();
                for a in look {
                    group.add(&self.app_row(a));
                }
                self.groups.append(&group);
            }
        }
        for source in Source::ALL {
            let apps: Vec<&App> = shown
                .apps
                .iter()
                .filter(|a| a.source == source && matches(a))
                .collect();
            if apps.is_empty() {
                continue;
            }
            any = true;
            let title = words::title(source.title());
            let group = adw::PreferencesGroup::builder()
                .title(&title)
                .description(source.about())
                .build();
            let rows: Vec<adw::ActionRow> = apps.iter().map(|a| self.app_row(a)).collect();
            self.add_folded(&group, &title, rows, whole);
            self.groups.append(&group);
        }
        let extensions: Vec<&Extension> = shown
            .extensions
            .iter()
            .filter(|e| {
                (query.is_empty()
                    || e.name.to_lowercase().contains(&query)
                    || e.uuid.to_lowercase().contains(&query))
                    && match filter.as_str() {
                        "here" => e.installed,
                        "missing" => !ext_ok(e),
                        "unsaved" => false,
                        _ => true,
                    }
            })
            .collect();
        if !extensions.is_empty() {
            any = true;
            let title = "GNOME Extensions".to_owned();
            let group = adw::PreferencesGroup::builder()
                .title(&title)
                .description("setup/gnome-extensions.txt")
                .build();
            let rows: Vec<adw::ActionRow> =
                extensions.iter().map(|e| self.extension_row(e)).collect();
            self.add_folded(&group, &title, rows, whole);
            self.groups.append(&group);
        }
        if !any {
            self.groups.append(
                &adw::StatusPage::builder()
                    .icon_name("edit-find-symbolic")
                    .title("No Apps Here")
                    .description("Nothing matches the search and the filter.")
                    .build(),
            );
        }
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
                .css_classes(["caption", class])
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
            .css_classes(["caption", tag_class(app.state)])
            .build();
        row.add_suffix(&tag);

        let spinner = adw::Spinner::builder().visible(false).build();
        row.add_suffix(&spinner);
        let actions = applist::actions(app);
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        if let Some(main) = actions.first() {
            let b = gtk::Button::builder()
                .label(words::title(main.label()))
                .tooltip_text(main.about())
                .valign(gtk::Align::Center)
                .build();
            // Install and Save stand out; Remove, on every installed app, doesn't.
            match main {
                Action::Install | Action::Save => b.add_css_class("suggested-action"),
                Action::Remove if app.state != State::RemovedElsewhere => b.add_css_class("flat"),
                _ => {}
            }
            let (app, action) = (app.clone(), *main);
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
        if actions.len() > 1 {
            let more = gtk::Box::new(gtk::Orientation::Vertical, 2);
            let popover = gtk::Popover::builder().child(&more).build();
            for action in &actions[1..] {
                let b = gtk::Button::builder().css_classes(["flat"]).build();
                let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
                text.append(
                    &gtk::Label::builder()
                        .label(words::title(action.label()))
                        .xalign(0.0)
                        .build(),
                );
                text.append(
                    &gtk::Label::builder()
                        .label(action.about())
                        .xalign(0.0)
                        .wrap(true)
                        .max_width_chars(36)
                        .css_classes(["caption", "dim-label"])
                        .build(),
                );
                b.set_child(Some(&text));
                let (app, action) = (app.clone(), *action);
                b.connect_clicked(glib::clone!(
                    #[weak(rename_to = p)]
                    self,
                    #[weak]
                    buttons,
                    #[weak]
                    spinner,
                    #[weak]
                    popover,
                    move |_| {
                        popover.popdown();
                        p.act(&app, action, &buttons, &spinner);
                    }
                ));
                more.append(&b);
            }
            let menu = gtk::MenuButton::builder()
                .icon_name("view-more-symbolic")
                .tooltip_text("More")
                .valign(gtk::Align::Center)
                .popover(&popover)
                .css_classes(["flat"])
                .build();
            buttons.append(&menu);
        }
        row.add_suffix(&buttons);
        row
    }

    /// A button: Remove asks first (here or everywhere, and what goes with it); Install of an
    /// app from apt goes through dot apps' page; the rest happens here.
    fn act(self: &Rc<Self>, app: &App, action: Action, buttons: &gtk::Box, spinner: &adw::Spinner) {
        if self.ui.running.get() {
            return;
        }
        match action {
            Action::Remove => self.ask_remove(app, buttons, spinner),
            Action::Install if app.source != Source::Flathub => {
                let p = applist::plan(app, action, false);
                match self.change_lists(app, &p.changes) {
                    Ok(()) => self.ui.start_native(Kind::Apps(Some(app.word.clone()))),
                    Err(e) => self.failed(&format!("Couldn't install {}", app.name), &e),
                }
            }
            _ => self.run(app.clone(), action, false, buttons, spinner),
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

    /// Asks whether to remove it here or everywhere, showing what apt would remove with it.
    fn ask_remove(self: &Rc<Self>, app: &App, buttons: &gtk::Box, spinner: &adw::Spinner) {
        let app = app.clone();
        let packages = app.packages.clone();
        let flatpak = app.source == Source::Flathub;
        busy(buttons, spinner, true);
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = p)]
            self,
            #[weak]
            buttons,
            #[weak]
            spinner,
            async move {
                let preview = if flatpak {
                    Ok(packages.clone())
                } else {
                    gio::spawn_blocking(move || applist::removal_preview(&packages))
                        .await
                        .unwrap_or_else(|_| Err("couldn't ask apt".into()))
                };
                busy(&buttons, &spinner, false);
                match preview {
                    Ok(goes) => p.confirm_remove(app, goes, &buttons, &spinner),
                    Err(e) => p.failed(&format!("Couldn't remove {}", app.name), &e),
                }
            }
        ));
    }

    fn confirm_remove(
        self: &Rc<Self>,
        app: App,
        goes: Vec<String>,
        buttons: &gtk::Box,
        spinner: &adw::Spinner,
    ) {
        let saved_elsewhere = app.state == State::RemovedElsewhere;
        let mut body = if app.source == Source::Flathub {
            format!(
                "Its settings and files in ~/.var/app/{} stay, in case you install it again.",
                app.id
            )
        } else {
            let extra: Vec<&String> = goes.iter().filter(|g| !app.packages.contains(g)).collect();
            if extra.is_empty() {
                format!("This removes {}.", goes.join(", "))
            } else {
                format!(
                    "This removes {}, and with it what needs it: {}.",
                    app.packages.join(", "),
                    extra
                        .iter()
                        .map(|s| s.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        };
        if !saved_elsewhere {
            body += match app.state {
                State::Installed => {
                    "\n\nOnly this computer: it stays saved, and this computer leaves it off.\n\nEvery computer: new computers don't get it, and once you dot push, your other computers are told to remove it."
                }
                _ => {
                    "\n\nOnly this computer: your other computers that have it keep it.\n\nEvery computer: once you dot push, your other computers are told to remove it too."
                }
            };
        }
        let dialog = adw::AlertDialog::new(Some(&format!("Remove {}?", app.name)), Some(&body));
        dialog.add_response("cancel", "Cancel");
        if saved_elsewhere {
            dialog.add_response("here", "Remove");
            dialog.set_response_appearance("here", adw::ResponseAppearance::Destructive);
        } else {
            dialog.add_response("here", "Only This Computer");
            dialog.add_response("everywhere", "Every Computer");
            dialog.set_response_appearance("everywhere", adw::ResponseAppearance::Destructive);
        }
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
                move |_, response| match response {
                    "here" => p.run(app.clone(), Action::Remove, false, &buttons, &spinner),
                    "everywhere" => p.run(app.clone(), Action::Remove, true, &buttons, &spinner),
                    _ => {}
                }
            ),
        );
        dialog.present(Some(&self.ui.window));
    }

    /// Does what the button says (removing or installing in the background), then says so
    /// and reads the apps again.
    fn run(
        self: &Rc<Self>,
        app: App,
        action: Action,
        everywhere: bool,
        buttons: &gtk::Box,
        spinner: &adw::Spinner,
    ) {
        if self.ui.running.replace(true) {
            return;
        }
        busy(buttons, spinner, true);
        let paths = self.ui.paths.clone();
        let plan = applist::plan(&app, action, everywhere);
        let done = done_text(&app, action, everywhere);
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
fn done_text(app: &App, action: Action, everywhere: bool) -> String {
    let n = &app.name;
    match action {
        Action::Install => format!("Installed {n}"),
        Action::Remove if app.state == State::RemovedElsewhere => format!("Removed {n}"),
        Action::Remove if everywhere => {
            format!("Removed {n}: dot push tells your other computers")
        }
        Action::Remove => format!("Removed {n} from this computer"),
        Action::Save => format!("Saved {n}: dot push to share it"),
        Action::KeepOff => format!("{n} stays here, but new computers won't get it"),
        Action::LeaveOffHere => format!("This computer leaves {n} off"),
        Action::Forget => format!("{n} is removed from every computer: dot push to share it"),
        Action::Keep => format!("Kept {n}: saved again"),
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
        s if s.wants_attention() => "warning",
        _ => "dim-label",
    }
}

fn state_about(s: State) -> &'static str {
    match s {
        State::Installed => "Saved, and on this computer",
        State::Missing => "Saved, but not on this computer yet",
        State::LeftOffHere => "Saved, but this computer leaves it off (~/.config/dotfiles/choices)",
        State::NotForNew => "Kept off new computers on purpose (-name in its list)",
        State::NotSaved => "On this computer, but a new computer wouldn't get it",
        State::RemovedElsewhere => {
            "Removed on purpose on another computer (setup/apps-removed.txt): remove it here too, or keep it"
        }
        State::Removed => "Removed on purpose (setup/apps-removed.txt)",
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
