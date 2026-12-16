//! The dot app's window: a sidebar (a search over everything, then Overview, Apps, Add-ons
//! and Health, Overview and Health with a count of what needs you, and the app's version at
//! the foot) beside the page it picks. The Overview says in one sentence where the dotfiles
//! and the notes stand against GitHub, with the one button that fits; Apps and Add-ons list
//! the apps and what has no window of its own, by category or by where they come from;
//! Health is the health check, a tile for each of its parts and the picked part's
//! checks under them. Commands open pages of their own over the page (push, pull, install, apps and the fixes are Rust; ssh
//! and vm run in a terminal inside the window). When the window is narrow, the sidebar
//! folds away and the page takes the whole window.

use adw::prelude::*;
use dot_core::applist::Shelf;
use dot_core::paths::Paths;
use dot_core::repo::{self, Status};
use dot_core::{check, commands};
use gtk::{gio, glib};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use vte4::prelude::*;

/// Set by Restart Dotfiles, after an update: run() starts the new app once the window
/// is gone.
static RESTART: AtomicBool = AtomicBool::new(false);

/// A button for the terminal page's banner once its command worked: (label, what it does).
type AfterButton = (&'static str, fn(&Rc<Ui>));

mod apps_page;
mod details;
mod fixing;
mod health;
mod native;
mod overview;
mod saving;
mod style;
mod words;

/// The app's ID: the .desktop file, the icon and GNOME's window grouping use it.
pub const APP_ID: &str = "io.github.ronaldo_kwan.Dotfiles";

/// The dotfiles on GitHub: the Overview's GitHub button and About.
const WEBSITE: &str = "https://github.com/ronaldo-kwan/dotfiles";

/// One of the window's actions: its name (win.<name>), its keys, and what it does.
type WindowAction = (&'static str, &'static [&'static str], fn(&Rc<Ui>));

/// What a search result does when it's picked.
type Pick = Rc<dyn Fn(&Rc<Ui>)>;

/// How long to wait for GitHub when the window opens, in seconds.
const FETCH_TIMEOUT: u32 = 5;

/// The sidebar's pages: (name, title, icon).
const PAGES: [(&str, &str, &str); 4] = [
    ("overview", "Overview", "dot-overview-symbolic"),
    ("apps", "Apps", "dot-apps-symbolic"),
    ("addons", "Add-ons", "dot-addons-symbolic"),
    ("health", "Health", "dot-health-symbolic"),
];

/// The window's own look: count badges, the Overview's big status and round buttons.
const CSS: &str = "
.count-badge {
  background-color: #ffa348;
  color: #1d1d20;
  border-radius: 999px;
  min-width: 20px;
  min-height: 20px;
  padding: 0 6px;
  font-size: 12px;
  font-weight: bold;
}
.count-badge.round-badge { min-width: 22px; min-height: 22px; }
.status-icon {
  border-radius: 999px;
  min-width: 128px;
  min-height: 128px;
}
.status-icon.behind { color: var(--accent-color); background-color: color-mix(in srgb, var(--accent-color) 16%, transparent); }
.status-icon.unsaved { color: var(--warning-color); background-color: color-mix(in srgb, var(--warning-color) 16%, transparent); }
.status-icon.saved { color: var(--success-color); background-color: color-mix(in srgb, var(--success-color) 16%, transparent); }
.hero-title { font-size: 30px; font-weight: bold; }
.hero-about { font-size: 15px; }
.hero-button { min-height: 44px; padding: 0 28px; font-size: 15px; font-weight: bold; }
.round-button {
  min-width: 60px;
  min-height: 60px;
  border-radius: 999px;
  padding: 0;
}
.round-label { font-size: 13px; }
.status-chip { border-radius: 999px; padding: 3px 10px; font-size: 12px; font-weight: bold; }
.status-chip.success { color: var(--success-color); background-color: color-mix(in srgb, var(--success-color) 14%, transparent); }
.status-chip.warning { color: var(--warning-color); background-color: color-mix(in srgb, var(--warning-color) 16%, transparent); }
.status-chip.neutral { background-color: alpha(currentColor, 0.08); }
.health-tile { padding: 12px; border-radius: 14px; }
.offline-bar { min-height: 46px; padding: 4px 12px; background-color: color-mix(in srgb, var(--warning-color) 18%, transparent); }
.fix-segment { min-height: 6px; border-radius: 3px; background-color: alpha(currentColor, 0.12); }
.fix-segment.now { background-color: var(--accent-bg-color); }
.fix-segment.done { background-color: var(--success-color); }
.fix-segment.skip { background-color: alpha(currentColor, 0.35); }
.fix-segment.fail { background-color: var(--error-color); }
.save-add { color: var(--success-color); background-color: alpha(var(--success-color), 0.1); border-radius: 4px; padding: 1px 6px; }
.save-del { color: var(--error-color); background-color: alpha(var(--error-color), 0.1); border-radius: 4px; padding: 1px 6px; }
.save-new { color: var(--accent-color); background-color: alpha(var(--accent-color), 0.15); border-radius: 999px; padding: 1px 8px; }
.save-offline { padding: 10px 14px; background-color: alpha(var(--warning-color), 0.16); }
.monospace-subtitle .subtitle { font-family: monospace; }
.health-tile.on { box-shadow: inset 0 0 0 2px var(--accent-bg-color); }
.health-icon { min-width: 30px; min-height: 30px; border-radius: 9px; background-color: alpha(currentColor, 0.08); }
.health-icon.bad { color: var(--warning-color); background-color: color-mix(in srgb, var(--warning-color) 16%, transparent); }
.app-card { padding: 4px 8px 4px 4px; min-height: 44px; }
.app-card-name { font-weight: 600; }
.app-action { min-width: 32px; min-height: 32px; padding: 0; border-radius: 9px; }
.app-action.download { background-color: #3584e4; color: #ffffff; }
.app-action.download:hover { background-color: #2a7ae0; }
.app-action.download:active { background-color: #1c71d8; }
.app-action.outlined { background: none; box-shadow: inset 0 0 0 1px alpha(currentColor, 0.3); }
.app-action.outlined:hover { background-color: alpha(currentColor, 0.07); }
.app-action.outlined:active { background-color: alpha(currentColor, 0.14); }
.sidebar-footer { border-top: 1px solid alpha(currentColor, 0.08); padding: 10px 10px 12px 8px; }
.version-button { font-size: 13px; font-weight: normal; min-height: 36px; padding: 0 8px; }
.app-open { padding: 0 4px; border-radius: 8px; min-height: 40px; }
.style-pick { padding: 0; }
.style-pick radio { min-width: 40px; min-height: 40px; border-radius: 99px; padding: 0; margin: 0; background-image: none; box-shadow: inset 0 0 0 1px alpha(black, 0.18); color: transparent; -gtk-icon-source: none; }
.style-pick.system radio { background: linear-gradient(135deg, #ffffff 50%, #222226 50%); }
.style-pick.light radio { background: #ffffff; }
.style-pick.dark radio { background: #222226; box-shadow: inset 0 0 0 1px alpha(white, 0.25); }
.style-pick radio:checked { box-shadow: 0 0 0 3px @accent_bg_color; }
.details-icon { margin-bottom: 4px; }
.details-chip { padding: 3px 10px; border-radius: 99px; background-color: alpha(currentColor, 0.1); font-size: 12px; font-weight: 600; }
@media (prefers-color-scheme: dark) {
  .status-icon.behind { color: #93e1ea; background-color: #163a40; }
  .status-icon.unsaved { color: #ffa348; background-color: #4a3519; }
  .status-icon.saved { color: #8ff0a4; background-color: #1f3d2a; }
  .hero-button { background-color: #1c71d8; color: #ffffff; }
  .round-button { background-color: #3a3a3e; }
}
";

/// Opens the window, and returns when it's closed.
pub fn run() -> std::process::ExitCode {
    // The window's own icons (build.rs): GTK finds them under the app's resource path.
    gtk::gio::resources_register_include!("dot-gui.gresource")
        .expect("the window's icons are built into the app");
    let app = adw::Application::builder().application_id(APP_ID).build();
    // The window's state, kept here for as long as the app runs: its buttons and pages only
    // hold weak references to it, so without this one it would be gone as soon as the
    // window opened, and every button would do nothing.
    let kept: RefCell<Option<Rc<Ui>>> = RefCell::default();
    app.connect_startup(|_| {
        let css = gtk::CssProvider::new();
        css.load_from_string(CSS);
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::style_context_add_provider_for_display(
                &display,
                &css,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
    });
    app.connect_activate(move |app| {
        // Opened again (from the launcher, or dot in a terminal): the window that's there.
        if let Some(window) = app.active_window() {
            window.present();
            return;
        }
        match Paths::discover() {
            Ok(paths) => {
                let ui = Ui::new(app, paths);
                ui.window.present();
                *kept.borrow_mut() = Some(ui);
            }
            Err(e) => error_window(app, &e),
        }
    });
    // GTK doesn't get dot's own arguments (--gui): dot has read them already.
    let code = app.run_with_args::<&str>(&[]);
    if RESTART.load(Ordering::Relaxed) {
        restart();
    }
    std::process::ExitCode::from(code.get())
}

struct Ui {
    window: adw::ApplicationWindow,
    split: adw::NavigationSplitView,
    /// The page beside the sidebar, with the commands' pages over it.
    nav: adw::NavigationView,
    toasts: adw::ToastOverlay,
    paths: Paths,
    /// A command is running in a page of its own.
    running: Cell<bool>,
    /// The sidebar: the pages, and while you search, what matches.
    sidebar: gtk::ListBox,
    search: gtk::SearchEntry,
    results: gtk::ListBox,
    sidebar_stack: gtk::Stack,
    /// Each page's counts of what needs you: in the sidebar, and on the Overview's buttons.
    badges: RefCell<HashMap<&'static str, Vec<gtk::Label>>>,
    /// The page shown: "overview", "apps", "health".
    current: Cell<&'static str>,
    overview: RefCell<Option<Rc<overview::Overview>>>,
    apps_page: RefCell<Option<Rc<apps_page::AppsPage>>>,
    health: RefCell<Option<Rc<health::Health>>>,
}

impl Ui {
    fn new(app: &adw::Application, paths: Paths) -> Rc<Ui> {
        let nav = adw::NavigationView::new();
        let search = gtk::SearchEntry::builder()
            .placeholder_text("Search Everything")
            .margin_start(12)
            .margin_end(12)
            .margin_bottom(6)
            .build();
        let sidebar = gtk::ListBox::builder()
            .css_classes(["navigation-sidebar"])
            .build();
        let results = gtk::ListBox::builder()
            .css_classes(["navigation-sidebar"])
            .selection_mode(gtk::SelectionMode::None)
            .build();
        let sidebar_stack = gtk::Stack::builder().vexpand(true).build();
        sidebar_stack.add_named(&sidebar, Some("pages"));
        sidebar_stack.add_named(
            &gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .child(&results)
                .build(),
            Some("results"),
        );
        let split = adw::NavigationSplitView::builder()
            .min_sidebar_width(220.0)
            .max_sidebar_width(280.0)
            .build();
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&split));
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Dotfiles")
            .default_width(1000)
            .default_height(720)
            .width_request(360)
            .height_request(480)
            .content(&toasts)
            .build();
        // Narrow: the sidebar folds away, and the page takes the whole window.
        let narrow = adw::Breakpoint::new(
            adw::BreakpointCondition::parse("max-width: 640sp").expect("a breakpoint"),
        );
        narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
        window.add_breakpoint(narrow);
        let ui = Rc::new(Ui {
            window,
            split,
            nav,
            toasts,
            paths,
            running: Cell::new(false),
            sidebar,
            search,
            results,
            sidebar_stack,
            badges: RefCell::default(),
            current: Cell::new("overview"),
            overview: RefCell::default(),
            apps_page: RefCell::default(),
            health: RefCell::default(),
        });
        *ui.overview.borrow_mut() = Some(overview::Overview::new(&ui));
        *ui.apps_page.borrow_mut() = Some(apps_page::AppsPage::new(&ui));
        *ui.health.borrow_mut() = Some(health::Health::new(&ui));
        style::apply(style::read(&ui.paths.home));
        ui.build_sidebar();
        ui.split.set_content(Some(
            &adw::NavigationPage::builder()
                .title("Dotfiles")
                .child(&ui.nav)
                .build(),
        ));
        ui.add_actions(app);
        // Back from a command: what it changed (a push, say) shows at once.
        ui.nav.connect_popped(glib::clone!(
            #[weak(rename_to = ui)]
            ui,
            move |_, _| ui.after_command()
        ));
        ui.window.connect_close_request(glib::clone!(
            #[weak(rename_to = ui)]
            ui,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_| ui.close_request()
        ));
        ui.show_page("overview");
        ui.refresh(true);
        if let Some(apps) = ui.apps_page.borrow().as_ref() {
            apps.load();
        }
        if let Some(health) = ui.health.borrow().as_ref() {
            health.load();
        }
        ui
    }

    /// The sidebar: the search, the pages with their counts, and the version at the foot.
    fn build_sidebar(self: &Rc<Self>) {
        for (name, title, icon) in PAGES {
            let line = gtk::Box::builder().spacing(12).build();
            line.append(&gtk::Image::from_icon_name(icon));
            line.append(
                &gtk::Label::builder()
                    .label(title)
                    .hexpand(true)
                    .xalign(0.0)
                    .build(),
            );
            line.append(&self.badge(name));
            let row = gtk::ListBoxRow::builder().child(&line).name(name).build();
            self.sidebar.append(&row);
        }
        self.sidebar.connect_row_activated(glib::clone!(
            #[weak(rename_to = ui)]
            self,
            move |_, row| {
                let name = row.widget_name();
                if let Some(name) = PAGES.iter().map(|p| p.0).find(|n| *n == name) {
                    ui.show_page(name);
                }
            }
        ));
        self.search.connect_search_changed(glib::clone!(
            #[weak(rename_to = ui)]
            self,
            move |_| ui.show_results()
        ));
        self.search.connect_activate(glib::clone!(
            #[weak(rename_to = ui)]
            self,
            move |_| {
                if let Some(row) = ui.results.row_at_index(0) {
                    row.activate();
                }
            }
        ));
        self.search.connect_stop_search(glib::clone!(
            #[weak(rename_to = ui)]
            self,
            move |_| ui.search.set_text("")
        ));
        let version = gtk::Button::builder()
            .label(format!("Dotfiles {}", dot_core::VERSION))
            .tooltip_text("About Dotfiles")
            .action_name("win.about")
            .halign(gtk::Align::Start)
            .css_classes(["flat", "dim-label", "version-button"])
            .build();
        // Under a thin line, as in the prototype.
        let footer = gtk::Box::builder().css_classes(["sidebar-footer"]).build();
        footer.append(&version);
        let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
        body.append(&self.search);
        body.append(&self.sidebar_stack);
        let header = adw::HeaderBar::new();
        header.pack_end(&self.main_menu());
        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.set_content(Some(&body));
        view.add_bottom_bar(&footer);
        self.split.set_sidebar(Some(
            &adw::NavigationPage::builder()
                .title("Dotfiles")
                .child(&view)
                .build(),
        ));
    }

    /// A count of what needs you on `page`: hidden at 0. Every badge of a page shows the same.
    fn badge(&self, page: &'static str) -> gtk::Label {
        let label = gtk::Label::builder()
            .css_classes(["count-badge", "numeric"])
            .valign(gtk::Align::Center)
            .visible(false)
            .build();
        self.badges
            .borrow_mut()
            .entry(page)
            .or_default()
            .push(label.clone());
        label
    }

    fn set_badge(&self, page: &str, count: usize) {
        if let Some(labels) = self.badges.borrow().get(page) {
            for l in labels {
                l.set_label(&count.to_string());
                l.set_visible(count > 0);
            }
        }
    }

    /// Shows one of the sidebar's pages beside it (none while a command runs: its page would
    /// go).
    fn show_page(self: &Rc<Self>, name: &'static str) {
        if self.running.get() {
            self.toasts
                .add_toast(adw::Toast::new("Wait for the command to finish first"));
            return;
        }
        // Apps and Add-ons are one page, on its two shelves.
        if let Some(apps) = self.apps_page.borrow().as_ref() {
            match name {
                "apps" => apps.set_shelf(Shelf::Apps),
                "addons" => apps.set_shelf(Shelf::AddOns),
                _ => {}
            }
        }
        let page = match name {
            "apps" | "addons" => self.apps_page.borrow().as_ref().map(|p| p.page.clone()),
            "health" => self.health.borrow().as_ref().map(|p| p.page.clone()),
            _ => self.overview.borrow().as_ref().map(|p| p.page.clone()),
        };
        let Some(page) = page else { return };
        self.current.set(name);
        let shown = self.nav.navigation_stack().n_items() == 1
            && self.nav.visible_page().as_ref() == Some(&page);
        if !shown {
            self.nav.replace(&[page]);
        }
        if let Some(row) = self.sidebar_row(name) {
            self.sidebar.select_row(Some(&row));
        }
        self.split.set_show_content(true);
    }

    /// The sidebar's row for a page.
    fn sidebar_row(&self, name: &str) -> Option<gtk::ListBoxRow> {
        let mut i = 0;
        while let Some(row) = self.sidebar.row_at_index(i) {
            if row.widget_name() == name {
                return Some(row);
            }
            i += 1;
        }
        None
    }

    /// After a command's page closes: where things stand now.
    fn after_command(self: &Rc<Self>) {
        self.refresh(false);
        if let Some(health) = self.health.borrow().as_ref() {
            health.load();
        }
        if let Some(apps) = self.apps_page.borrow().as_ref() {
            apps.load();
        }
    }

    /// While you type in the sidebar's search: what matches, from the pages, the things you
    /// can do, the apps and the health check's rows. Enter picks the first.
    fn show_results(self: &Rc<Self>) {
        while let Some(row) = self.results.row_at_index(0) {
            self.results.remove(&row);
        }
        let query = self.search.text().trim().to_lowercase();
        if query.is_empty() {
            self.sidebar_stack.set_visible_child_name("pages");
            return;
        }
        self.sidebar_stack.set_visible_child_name("results");
        // (title, what it is, what it does)
        let mut found: Vec<(String, &str, Pick)> = Vec::new();
        for (name, title, _) in PAGES {
            found.push((
                title.into(),
                "Page",
                Rc::new(move |ui: &Rc<Ui>| ui.show_page(name)),
            ));
        }
        for (title, name) in [
            ("Get Changes", "pull"),
            ("Save to GitHub", "push"),
            ("Open in VS Code", "edit"),
            ("Configs and Desktop", "install"),
            ("SSH and Signing", "ssh"),
            ("Apps' Update Sources", "sources"),
        ] {
            found.push((
                title.into(),
                "Action",
                Rc::new(move |ui: &Rc<Ui>| ui.start(name)),
            ));
        }
        found.push((
            "Open on GitHub".into(),
            "Action",
            Rc::new(|ui: &Rc<Ui>| ui.open_github()),
        ));
        if let Some(apps) = self.apps_page.borrow().as_ref() {
            for (name, about, page) in apps.names() {
                let q = name.clone();
                found.push((
                    name,
                    about,
                    Rc::new(move |ui: &Rc<Ui>| {
                        ui.show_page(page);
                        if let Some(apps) = ui.apps_page.borrow().as_ref() {
                            apps.search_for(&q);
                        }
                    }),
                ));
            }
        }
        if let Some(health) = self.health.borrow().as_ref() {
            for title in health.titles() {
                let t = title.clone();
                found.push((
                    title,
                    "Health",
                    Rc::new(move |ui: &Rc<Ui>| {
                        ui.show_page("health");
                        if let Some(health) = ui.health.borrow().as_ref() {
                            health.reveal(&t);
                        }
                    }),
                ));
            }
        }
        let mut shown = 0;
        for (title, kind, run) in found {
            if !title.to_lowercase().contains(&query) || shown >= 30 {
                continue;
            }
            shown += 1;
            let row = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&title))
                .subtitle(kind)
                .activatable(true)
                .build();
            row.connect_activated(glib::clone!(
                #[weak(rename_to = ui)]
                self,
                move |_| {
                    run(&ui);
                    ui.search.set_text("");
                }
            ));
            self.results.append(&row);
        }
        if shown == 0 {
            self.results.append(
                &gtk::Label::builder()
                    .label("Nothing matches")
                    .css_classes(["dim-label"])
                    .margin_top(12)
                    .build(),
            );
        }
    }

    /// The window's actions, and their keys: search (Ctrl+F), refresh (Ctrl+R), the
    /// keyboard shortcuts (Ctrl+?), about, close (Ctrl+W) and quit (Ctrl+Q; both ask first
    /// while a command runs).
    fn add_actions(self: &Rc<Self>, app: &adw::Application) {
        let actions: [WindowAction; 5] = [
            ("search", &["<Control>f"], |ui| {
                ui.split.set_show_content(false);
                ui.search.grab_focus();
            }),
            ("refresh", &["<Control>r", "F5"], |ui| {
                if !ui.running.get() {
                    ui.refresh(true);
                    ui.after_command();
                }
            }),
            ("shortcuts", &["<Control>question"], |ui| ui.shortcuts()),
            ("about", &[], |ui| ui.about()),
            ("close", &["<Control>w", "<Control>q"], |ui| {
                ui.window.close();
            }),
        ];
        for (name, keys, run) in actions {
            let a = gio::SimpleAction::new(name, None);
            a.connect_activate(glib::clone!(
                #[weak(rename_to = ui)]
                self,
                move |_, _| run(&ui)
            ));
            self.window.add_action(&a);
            app.set_accels_for_action(&format!("win.{name}"), keys);
        }
    }

    /// The main menu: Follow System, Light or Dark at the top, then the shortcuts and About.
    fn main_menu(&self) -> gtk::MenuButton {
        let style = gio::MenuItem::new(None, None);
        style.set_attribute_value("custom", Some(&"style".to_variant()));
        let top = gio::Menu::new();
        top.append_item(&style);
        let rest = gio::Menu::new();
        rest.append(Some("Keyboard Shortcuts"), Some("win.shortcuts"));
        rest.append(Some("About Dotfiles"), Some("win.about"));
        let menu = gio::Menu::new();
        menu.append_section(None, &top);
        menu.append_section(None, &rest);
        let popover = gtk::PopoverMenu::from_model(Some(&menu));
        popover.add_child(&style::switcher(&self.paths.home), "style");
        gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .tooltip_text("Main Menu")
            .primary(true)
            .popover(&popover)
            .build()
    }

    fn shortcuts(&self) {
        let section = adw::ShortcutsSection::new(None);
        for (title, keys) in [
            ("Search Everything", "<Control>f"),
            ("Ask GitHub Again", "<Control>r"),
            ("Back", "<Alt>Left"),
            ("Keyboard Shortcuts", "<Control>question"),
            ("Close the Window", "<Control>w"),
        ] {
            section.add(adw::ShortcutsItem::new(title, keys));
        }
        let dialog = adw::ShortcutsDialog::new();
        dialog.add(section);
        dialog.present(Some(&self.window));
    }

    fn about(&self) {
        adw::AboutDialog::builder()
            .application_name("Dotfiles")
            .application_icon(APP_ID)
            .version(dot_core::VERSION)
            .website(WEBSITE)
            .issue_url(format!("{WEBSITE}/issues"))
            .license_type(gtk::License::MitX11)
            .comments("Keeps this computer's settings, apps and notes saved on GitHub, and sets up a new one the same way.")
            .build()
            .present(Some(&self.window));
    }

    /// Reads where the repos stand again, first asking GitHub what's new if `fetch`; the
    /// Overview shows it.
    fn refresh(self: &Rc<Self>, fetch: bool) {
        if let Some(o) = self.overview.borrow().as_ref() {
            o.checking(fetch);
        }
        let paths = self.paths.clone();
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = ui)]
            self,
            async move {
                let (statuses, reached, update) = gio::spawn_blocking(move || {
                    let dirs = repo::repos(&paths);
                    // None: not asked this time.
                    let reached = fetch.then(|| {
                        dirs.is_empty() || repo::fetch(&dirs, FETCH_TIMEOUT).iter().any(|&ok| ok)
                    });
                    (repo::statuses(&paths), reached, check::app_update(&paths))
                })
                .await
                .unwrap_or_default();
                ui.show_statuses(&statuses, reached);
                if let Some(o) = ui.overview.borrow().as_ref() {
                    o.show_update(update.as_ref());
                }
            }
        ));
    }

    fn show_statuses(self: &Rc<Self>, statuses: &[Status], reached: Option<bool>) {
        let behind = statuses
            .iter()
            .any(|s| matches!(s.state, repo::State::Behind(_)));
        let unsaved = statuses.iter().any(|s| s.unsaved);
        self.set_badge("overview", usize::from(behind) + usize::from(unsaved));
        if let Some(o) = self.overview.borrow().as_ref() {
            o.show(statuses, reached);
        }
    }

    /// Runs one of dot's commands: VS Code for edit, the window's own page for most, the
    /// sidebar's page for apps and check, else the command in a terminal page.
    fn start(self: &Rc<Self>, name: &'static str) {
        if self.running.get() {
            return;
        }
        match name {
            "edit" => self.edit(),
            "push" => self.start_native(native::Kind::Push),
            "pull" => self.start_native(native::Kind::Pull),
            "install" => self.start_native(native::Kind::Install),
            "apps" => self.show_page("apps"),
            "apps-setup" => self.start_native(native::Kind::Apps(None)),
            "check" => self.show_page("health"),
            "upgrade" => self.start_native(native::Kind::Upgrade),
            "sources" => self.start_native(native::Kind::Sources),
            "fix" => self.start_native(native::Kind::Fix),
            "app-update" => self.update_app(),
            "backups" => self.open_backups(),
            _ => self.start_terminal(name, Vec::new()),
        }
    }

    /// Opens Backups (Déjà Dup) to switch automatic backups on, and says what to do there.
    fn open_backups(&self) {
        let opened = Command::new("setsid")
            .arg("deja-dup")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|mut child| std::thread::spawn(move || child.wait()));
        let text = match opened {
            Ok(_) => {
                "Backups is opening: turn on Back Up Automatically, then Check Again".to_owned()
            }
            Err(e) => format!("Couldn't open Backups: {e}"),
        };
        self.toasts.add_toast(adw::Toast::new(&text));
    }

    /// Opens the dotfiles in VS Code (dot edit), and says so.
    fn edit(&self) {
        let dot = std::env::current_exe().unwrap_or_else(|_| "dotfiles".into());
        let opened = Command::new(dot)
            .arg("edit")
            .env("DOTFILES", &self.paths.dotfiles)
            .stdin(Stdio::null())
            .spawn()
            .map(|mut child| std::thread::spawn(move || child.wait()));
        let text = match opened {
            Ok(_) => "Opening the dotfiles in VS Code…".to_owned(),
            Err(e) => format!("Couldn't open VS Code: {e}"),
        };
        self.toasts.add_toast(adw::Toast::new(&text));
    }

    /// Opens the dotfiles on GitHub in the browser.
    fn open_github(&self) {
        gtk::UriLauncher::new(WEBSITE).launch(
            Some(&self.window),
            None::<&gio::Cancellable>,
            |_| {},
        );
    }

    /// Runs `dot <name> <args>` in a terminal page: for the commands that ask in a terminal
    /// (dot ssh: ssh-keygen's passphrase, gh's sign-in), or are still bash scripts, with
    /// their own questions and progress. It's this app, run again in the terminal.
    fn start_terminal(self: &Rc<Self>, name: &'static str, args: Vec<String>) {
        let dot = std::env::current_exe().unwrap_or_else(|_| "dotfiles".into());
        let title = commands::find(name)
            .map(|c| c.label)
            .filter(|l| !l.is_empty())
            .map_or_else(|| format!("dot {name}"), words::title);
        let mut argv = vec![dot.to_string_lossy().into_owned(), name.to_owned()];
        argv.extend(args);
        self.terminal_page(&title, argv, None);
    }

    /// Installs the dot app pinned in dist/app.pin (scripts/install-app.sh, in a terminal
    /// page: apt asks for your password there), then offers to restart on it.
    fn update_app(self: &Rc<Self>) {
        let script = self.paths.dotfiles.join("scripts/install-app.sh");
        let argv = vec!["bash".to_owned(), script.to_string_lossy().into_owned()];
        self.terminal_page(
            "Update Dotfiles",
            argv,
            Some(("Restart Dotfiles", |ui| {
                RESTART.store(true, Ordering::Relaxed);
                if let Some(app) = ui.window.application() {
                    app.quit();
                }
            })),
        );
    }

    /// Runs `argv` in a terminal page titled `title`; `after`: a button for its banner once
    /// the command worked.
    fn terminal_page(self: &Rc<Self>, title: &str, argv: Vec<String>, after: Option<AfterButton>) {
        if self.running.get() {
            return;
        }
        let terminal = vte4::Terminal::builder()
            .vexpand(true)
            .scrollback_lines(10_000)
            .build();
        let spinner = adw::Spinner::new();
        let header = adw::HeaderBar::new();
        header.pack_end(&spinner);
        let banner = adw::Banner::builder().revealed(false).build();
        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.add_top_bar(&banner);
        view.set_content(Some(&terminal));
        // Can't go back while it runs: it asks questions here, and stops with Ctrl+C.
        let page = adw::NavigationPage::builder()
            .title(title)
            .child(&view)
            .can_pop(false)
            .build();
        self.nav.push(&page);
        self.split.set_show_content(true);
        self.running.set(true);

        let finish = Rc::new(glib::clone!(
            #[weak(rename_to = ui)]
            self,
            #[weak]
            page,
            #[weak]
            spinner,
            #[weak]
            banner,
            move |outcome: Result<(), String>| {
                ui.running.set(false);
                page.set_can_pop(true);
                spinner.set_visible(false);
                // (The header's back button goes back: no second one here.)
                let text = match &outcome {
                    Ok(()) => "Done".to_owned(),
                    Err(why) => format!("Didn't finish: {why}"),
                };
                if let (Ok(()), Some((label, run))) = (&outcome, after) {
                    banner.set_button_label(Some(label));
                    banner.connect_button_clicked(glib::clone!(
                        #[weak]
                        ui,
                        move |_| run(&ui)
                    ));
                }
                banner.set_title(&text);
                banner.set_revealed(true);
            }
        ));
        terminal.connect_child_exited(glib::clone!(
            #[strong]
            finish,
            move |_, status| finish(wait_status(status))
        ));
        let dir = self.paths.dotfiles.to_string_lossy().into_owned();
        let env = format!("DOTFILES={dir}");
        let program = argv.first().cloned().unwrap_or_default();
        terminal.spawn_async(
            vte4::PtyFlags::DEFAULT,
            Some(&dir),
            &argv.iter().map(String::as_str).collect::<Vec<_>>(),
            &[env.as_str()],
            glib::SpawnFlags::DEFAULT,
            || {},
            -1,
            None::<&gio::Cancellable>,
            glib::clone!(
                #[weak]
                terminal,
                move |result| {
                    if let Err(e) = result {
                        terminal.feed(format!("couldn't start {program}: {e}\r\n").as_bytes());
                        finish(Err("it couldn't start".into()));
                    }
                }
            ),
        );
        terminal.grab_focus();
    }

    /// Closing the window while a command runs stops it: asks first.
    fn close_request(self: &Rc<Self>) -> glib::Propagation {
        if !self.running.get() {
            return glib::Propagation::Proceed;
        }
        let dialog = adw::AlertDialog::new(
            Some("Stop the command?"),
            Some("It's still running. Closing the window stops it partway."),
        );
        dialog.add_responses(&[("keep", "Keep running"), ("stop", "Stop and close")]);
        dialog.set_response_appearance("stop", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("keep"));
        dialog.set_close_response("keep");
        dialog.connect_response(
            None,
            glib::clone!(
                #[weak(rename_to = ui)]
                self,
                move |_, response| {
                    if response == "stop" {
                        ui.running.set(false);
                        ui.window.destroy();
                    }
                }
            ),
        );
        dialog.present(Some(&self.window));
        glib::Propagation::Stop
    }
}

/// After an update: replaces this process with the newly installed app, with the same
/// arguments (its window is gone by now, so the new one opens its own).
fn restart() {
    use std::os::unix::process::CommandExt;
    // The .deb's app; a build of your own restarts itself.
    let installed = std::path::Path::new("/usr/bin/dotfiles");
    let program = if installed.exists() {
        installed.to_path_buf()
    } else {
        std::env::current_exe().unwrap_or_else(|_| "dotfiles".into())
    };
    let e = Command::new(&program)
        .args(std::env::args_os().skip(1))
        .exec();
    eprintln!("couldn't start {}: {e}", program.display());
}

/// How a command ended, from its wait status: Ok if it exited with 0.
fn wait_status(status: i32) -> Result<(), String> {
    let signal = status & 0x7f;
    let code = (status >> 8) & 0xff;
    match (signal, code) {
        (0, 0) => Ok(()),
        (0, code) => Err(format!("exit code {code}")),
        (signal, _) => Err(format!("stopped by signal {signal}")),
    }
}

/// When the dotfiles can't be found: says why, instead of the window.
fn error_window(app: &adw::Application, why: &str) {
    let page = adw::StatusPage::builder()
        .icon_name("dialog-error-symbolic")
        .title("The dotfiles aren't here")
        .description(format!("{why}.\nSet them up first: see the README."))
        .build();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&page));
    adw::ApplicationWindow::builder()
        .application(app)
        .title("Dotfiles")
        .default_width(560)
        .default_height(420)
        .content(&view)
        .build()
        .present();
}

#[cfg(test)]
mod tests {
    use super::wait_status;

    #[test]
    fn wait_statuses() {
        assert_eq!(wait_status(0), Ok(()));
        assert_eq!(wait_status(1 << 8), Err("exit code 1".into()));
        assert_eq!(wait_status(2), Err("stopped by signal 2".into()));
    }
}
