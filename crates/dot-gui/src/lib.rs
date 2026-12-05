//! The dot app's window: where the dotfiles and the notes stand against GitHub (with a
//! button on the one that needs saving or updating), and dot's commands as rows. Push, pull, install, apps and
//! upgrade have pages of their own; the others (check, ssh, vm) run in a terminal
//! inside the window, with their own questions and progress, until they get one too.

use adw::prelude::*;
use dot_core::commands;
use dot_core::paths::Paths;
use dot_core::repo::{self, Status};
use gtk::{gio, glib};
use std::cell::{Cell, RefCell};
use std::process::{Command, Stdio};
use std::rc::Rc;
use vte4::prelude::*;

mod apps_page;
mod native;
mod words;

/// The app's ID: the .desktop file, the icon and GNOME's window grouping use it.
pub const APP_ID: &str = "io.github.ronaldo_kwan.Dotfiles";

/// One of the window's actions: its name (win.<name>), its keys, and what it does.
type WindowAction = (&'static str, &'static [&'static str], fn(&Rc<Ui>));

/// How long to wait for GitHub when the window opens, in seconds.
const FETCH_TIMEOUT: u32 = 5;

/// Opens the window, and returns when it's closed.
pub fn run() -> std::process::ExitCode {
    let app = adw::Application::builder().application_id(APP_ID).build();
    // The window's state, kept here for as long as the app runs: its buttons and pages only
    // hold weak references to it, so without this one it would be gone as soon as the
    // window opened, and every button would do nothing.
    let kept: RefCell<Option<Rc<Ui>>> = RefCell::default();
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
    std::process::ExitCode::from(code.get())
}

struct Ui {
    window: adw::ApplicationWindow,
    nav: adw::NavigationView,
    toasts: adw::ToastOverlay,
    paths: Paths,
    status: adw::PreferencesGroup,
    status_rows: RefCell<Vec<adw::ActionRow>>,
    checking: adw::Spinner,
    /// A command is running in the terminal page.
    running: Cell<bool>,
    /// The Apps page's state, while it's open (its buttons only hold weak references).
    apps_page: RefCell<Option<Rc<apps_page::AppsPage>>>,
}

impl Ui {
    fn new(app: &adw::Application, paths: Paths) -> Rc<Ui> {
        let nav = adw::NavigationView::new();
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&nav));
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Dotfiles")
            .default_width(720)
            .default_height(680)
            .content(&toasts)
            .build();
        let status = adw::PreferencesGroup::builder()
            .title("This Computer")
            .build();
        let checking = adw::Spinner::new();
        checking.set_tooltip_text(Some("Asking GitHub what's new…"));
        status.set_header_suffix(Some(&checking));
        let ui = Rc::new(Ui {
            window,
            nav,
            toasts,
            paths,
            status,
            status_rows: RefCell::default(),
            checking,
            running: Cell::new(false),
            apps_page: RefCell::default(),
        });
        ui.nav.add(&ui.home_page());
        ui.add_actions(app);
        // Back from a command: what it changed (a push, say) shows at once.
        ui.nav.connect_popped(glib::clone!(
            #[weak(rename_to = ui)]
            ui,
            move |_, _| ui.refresh(false)
        ));
        ui.window.connect_close_request(glib::clone!(
            #[weak(rename_to = ui)]
            ui,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_| ui.close_request()
        ));
        ui.refresh(true);
        ui
    }

    /// The window's actions, and their keys: refresh (Ctrl+R), the keyboard shortcuts
    /// (Ctrl+?), about, close (Ctrl+W) and quit (Ctrl+Q; both ask first while a command
    /// runs).
    fn add_actions(self: &Rc<Self>, app: &adw::Application) {
        let actions: [WindowAction; 4] = [
            ("refresh", &["<Control>r", "F5"], |ui| {
                // (Only the home page shows where things stand.)
                if ui.nav.visible_page_tag().as_deref() == Some("home") {
                    ui.refresh(true);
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

    fn shortcuts(&self) {
        let section = adw::ShortcutsSection::new(None);
        for (title, keys) in [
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
            .website("https://github.com/ronaldo-kwan/dotfiles")
            .issue_url("https://github.com/ronaldo-kwan/dotfiles/issues")
            .license_type(gtk::License::MitX11)
            .comments("Keeps this computer's settings, apps and notes saved on GitHub, and sets up a new one the same way.")
            .build()
            .present(Some(&self.window));
    }

    /// The first page: where things stand, and the commands by group.
    fn home_page(self: &Rc<Self>) -> adw::NavigationPage {
        let page = adw::PreferencesPage::new();
        page.add(&self.status);
        for (id, title) in commands::GROUPS {
            let in_window: Vec<_> = commands::in_group(id)
                .filter(|c| !c.label.is_empty())
                .collect();
            if in_window.is_empty() {
                continue;
            }
            let group = adw::PreferencesGroup::builder()
                .title(words::title(title))
                .build();
            for c in in_window {
                let row = adw::ActionRow::builder()
                    .title(words::title(c.label))
                    .subtitle(c.what)
                    .activatable(true)
                    .build();
                let icon = if c.name == "edit" {
                    "adw-external-link-symbolic"
                } else {
                    "go-next-symbolic"
                };
                row.add_suffix(&gtk::Image::from_icon_name(icon));
                let name = c.name;
                row.connect_activated(glib::clone!(
                    #[weak(rename_to = ui)]
                    self,
                    move |_| ui.start(name)
                ));
                group.add(&row);
            }
            page.add(&group);
        }
        let refresh = gtk::Button::builder()
            .icon_name("view-refresh-symbolic")
            .tooltip_text("Ask GitHub Again")
            .action_name("win.refresh")
            .build();
        let menu = gio::Menu::new();
        menu.append(Some("_Keyboard Shortcuts"), Some("win.shortcuts"));
        menu.append(Some("_About Dotfiles"), Some("win.about"));
        let menu = gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .tooltip_text("Main Menu")
            .menu_model(&menu)
            .primary(true)
            .build();
        let header = adw::HeaderBar::new();
        header.pack_start(&refresh);
        header.pack_end(&menu);
        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.set_content(Some(&page));
        adw::NavigationPage::builder()
            .title("Dotfiles")
            .tag("home")
            .child(&view)
            .build()
    }

    /// Reads where the repos stand again, first asking GitHub what's new if `fetch`.
    fn refresh(self: &Rc<Self>, fetch: bool) {
        self.checking.set_visible(fetch);
        let paths = self.paths.clone();
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = ui)]
            self,
            async move {
                let statuses = gio::spawn_blocking(move || {
                    if fetch {
                        repo::fetch(&repo::repos(&paths), FETCH_TIMEOUT);
                    }
                    repo::statuses(&paths)
                })
                .await
                .unwrap_or_default();
                ui.checking.set_visible(false);
                ui.show_statuses(&statuses);
            }
        ));
    }

    /// A row for each repo: what it is, where it stands, and on the one that needs it most
    /// (getting changes comes before saving), the button that does it.
    fn show_statuses(self: &Rc<Self>, statuses: &[Status]) {
        for row in self.status_rows.borrow_mut().drain(..) {
            self.status.remove(&row);
        }
        let next = repo::next_step(statuses);
        for s in statuses {
            let name = if s.dir == self.paths.vault {
                "Notes"
            } else {
                "Dotfiles"
            };
            let row = adw::ActionRow::builder()
                .title(name)
                .subtitle(words::sentence(&s.summary()))
                .tooltip_text(self.paths.tilde(&s.dir))
                .build();
            let (icon, class) = if s.is_saved() {
                ("object-select-symbolic", "success")
            } else {
                ("dialog-warning-symbolic", "warning")
            };
            let image = gtk::Image::from_icon_name(icon);
            image.add_css_class(class);
            row.add_prefix(&image);
            if let Some(step) = s.next_step().filter(|&step| step == next) {
                let label = commands::find(step).map_or(step, |c| c.label);
                let button = gtk::Button::builder()
                    .label(words::title(label))
                    .valign(gtk::Align::Center)
                    .css_classes(["suggested-action"])
                    .build();
                button.connect_clicked(glib::clone!(
                    #[weak(rename_to = ui)]
                    self,
                    move |_| ui.start(step)
                ));
                row.add_suffix(&button);
            }
            self.status.add(&row);
            self.status_rows.borrow_mut().push(row);
        }
    }

    /// Runs one of dot's commands: VS Code for edit, the window's own page for push and
    /// pull, else the command in a terminal page.
    fn start(self: &Rc<Self>, name: &'static str) {
        if self.running.get() {
            return;
        }
        match name {
            "edit" => self.edit(),
            "push" => self.start_native(native::Kind::Push),
            "pull" => self.start_native(native::Kind::Pull),
            "install" => self.start_native(native::Kind::Install),
            "apps" => self.open_apps(),
            "upgrade" => self.start_native(native::Kind::Upgrade),
            "check" => self.start_native(native::Kind::Check),
            _ => self.start_terminal(name, Vec::new()),
        }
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

    /// Runs `dot <name> <args>` in a terminal page: for the commands that ask in a terminal
    /// (dot ssh: ssh-keygen's passphrase, gh's sign-in), or are still bash scripts, with
    /// their own questions and progress. It's this app, run again in the terminal.
    fn start_terminal(self: &Rc<Self>, name: &'static str, args: Vec<String>) {
        if self.running.get() {
            return;
        }
        let dot = std::env::current_exe().unwrap_or_else(|_| "dotfiles".into());
        let title = commands::find(name)
            .map(|c| c.label)
            .filter(|l| !l.is_empty())
            .map_or_else(|| format!("dot {name}"), words::title);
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
            .title(&title)
            .child(&view)
            .can_pop(false)
            .build();
        self.nav.push(&page);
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
                let text = match outcome {
                    Ok(()) => "Done".to_owned(),
                    Err(why) => format!("Didn't finish: {why}"),
                };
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
        let dot = dot.to_string_lossy().into_owned();
        let env = format!("DOTFILES={dir}");
        terminal.spawn_async(
            vte4::PtyFlags::DEFAULT,
            Some(&dir),
            &[
                &[dot.as_str(), name][..],
                &args.iter().map(String::as_str).collect::<Vec<_>>(),
            ]
            .concat(),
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
                        terminal.feed(format!("couldn't start dot {name}: {e}\r\n").as_bytes());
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
