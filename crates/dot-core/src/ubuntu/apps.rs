//! dot apps: apps from their makers' official update sources (Chrome, Brave Origin, VS Code,
//! Claude Desktop, Claude Code, ChatGPT, Proton VPN, OBS, ONLYOFFICE, Steam) and the Ubuntu
//! apps in setup/apt-packages.txt, the NVIDIA driver, weekly updates and a monthly clean-up,
//! the login screen's look, the firewall, and no Snap Firefox. Everything that needs root goes
//! through the root helper ([`Root`]). The website lists the entries from site/apps.json
//! (dot commands --apps-json, and tests/generated.rs keeps it up to date).
//!
//! Each app's step checks its maker's update source (the key's fingerprint, and that the
//! source's package list is signed with it) and adds it, then queues its packages. After the
//! last app, one apt run installs them all.

use crate::choices::list_of;
use crate::fonts;
use crate::root::Root;
use crate::step::{Ctx, cmd, have, output};
use crate::ui::{Answer, CheckItem, Event, Outcome, Question, StepName};
use dot_privileged::{AptAction, DebconfAnswer, Op, UfwRule, ops::to_hex};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const APT_SOURCES: &str = "/etc/apt/sources.list.d";
pub const APT_KEYS: &str = "/usr/share/keyrings";
const BRAVE_POLICY: &str = "/etc/brave/policies/managed/dotfiles.json";
const BRAVE_RECOMMENDED: &str = "/etc/brave/policies/recommended/dotfiles.json";
const LOGIN_BG: &str = "/usr/share/backgrounds/dotfiles/login-blurred.jpg";
const GDM_PROFILE: &str = "/etc/dconf/profile/gdm";
const GDM_SETTINGS: &str = "/etc/dconf/db/gdm.d/90-dotfiles";
const UBUNTU_GDM_PROFILE: &str = "/usr/share/dconf/profile/gdm";
/// Where the DNS servers are set: a drop-in for systemd-resolved, Ubuntu's DNS service.
const DNS_SETTINGS: &str = "/etc/systemd/resolved.conf.d/dotfiles-dns.conf";
/// Cloudflare's DNS (1.1.1.1 and 1.0.0.1, and their IPv6 addresses), encrypted (DNS over
/// TLS, checked against cloudflare-dns.com's certificate), used for every name (`~.`) in
/// place of the network's own DNS. Without TLS a lookup fails rather than going out in the
/// clear: switch it off on a network that blocks it by deleting the file.
const DNS_CONF: &str = "# Written by ~/dotfiles (dot apps): Cloudflare's DNS, encrypted, for every name.
# To undo: sudo rm /etc/systemd/resolved.conf.d/dotfiles-dns.conf && sudo systemctl restart systemd-resolved
[Resolve]
DNS=1.1.1.1#cloudflare-dns.com 1.0.0.1#cloudflare-dns.com 2606:4700:4700::1111#cloudflare-dns.com 2606:4700:4700::1001#cloudflare-dns.com
DNSOverTLS=yes
Domains=~.
";
/// Anthropic signs Claude Desktop's and Claude Code's update sources with this key.
const ANTHROPIC_KEY: &str = "31DDDE24DDFAB679F42D7BD2BAA929FF1A7ECACE";
/// NVIDIA signs its Container Toolkit's source with this key (the one in the key file it
/// publishes, and its signing subkey is 2041629BF5352FAC178A9B1F6ED91CA3AC1160CD).
const NVIDIA_CONTAINER_KEY: &str = "C95B321B61E88C1809C4F759DDCAE044F796ECB0";
/// Docker's settings, where the NVIDIA runtime is added.
const DOCKER_SETTINGS: &str = "/etc/docker/daemon.json";
/// Brave signs its release source with these keys, all three in the keyring file it
/// publishes: the 2022 key, which signs it now, and two from 2025 for when it moves on.
const BRAVE_KEYS: &str = "DBF1A116C220B8C7164F98230686B78420038257 47D32A74E9A9E013A4B4926C68D513D36A73CD96 B2A3DCA350E67256740DF904DE4EC67BE4B0DCA0";

/// Whether an entry is done already, and what to say about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Done,
    /// Not needed on this computer (no NVIDIA card, no GNOME login screen).
    NotNeeded,
    Todo,
}

/// How to tell an entry is done: one installed package, or a check of its own.
#[derive(Clone, Copy)]
enum Check {
    Package(&'static str),
    By(fn(&Apps) -> (Status, Vec<String>)),
}
type Install = fn(&Apps) -> Result<(), String>;

/// One entry: what chooses it on the website, its name, how to tell it's done, how to do it,
/// and the verb its step starts with.
pub struct Entry {
    pub choice: &'static str,
    pub name: &'static str,
    check: Check,
    install: Install,
    pub verb: &'static str,
}

macro_rules! entry {
    ($choice:expr, $name:expr, $check:expr, $install:expr) => {
        entry!($choice, $name, $check, $install, "Install")
    };
    ($choice:expr, $name:expr, $check:expr, $install:expr, $verb:expr) => {
        Entry {
            choice: $choice,
            name: $name,
            check: $check,
            install: |a| $install(a),
            verb: $verb,
        }
    };
}

/// Each app from its maker, by its choice: the packages it installs. dot check counts them
/// as saved.
pub const APP_PARTS: &[(&str, &[&str])] = &[
    ("app:chrome", &["google-chrome-stable"]),
    ("app:brave-origin", &["brave-origin"]),
    ("app:code", &["code"]),
    ("app:claude", &["claude-desktop"]),
    ("app:claude-code", &["claude-code"]),
    ("app:chatgpt", &["chatgpt"]),
    (
        "app:protonvpn",
        &[
            "proton-vpn-gnome-desktop",
            "proton-vpn-gtk-app",
            "protonvpn-stable-release",
            "protonvpn-beta-release",
        ],
    ),
    ("app:obs", &["obs-studio"]),
    ("app:onlyoffice", &["onlyoffice-desktopeditors"]),
    ("app:steam", &["steam-installer", "steam-launcher"]),
];

/// What kind of app each maker's app is, for the ones whose launcher doesn't say (no
/// GenericName), or that have no launcher: the Apps page says it under the name.
pub const APP_KINDS: &[(&str, &str)] = &[
    ("app:claude-code", "Coding assistant in the terminal"),
    ("app:protonvpn", "VPN"),
    ("app:steam", "Game store"),
    ("app:storyteller", "E-books with their audiobooks"),
    // The NVIDIA Container Toolkit's row, named by its choice (applist::TOOLKIT).
    ("nvidia", "Lets Docker use the graphics card"),
];

/// The apps from their makers that run in Docker, with no package: their rows come from
/// Docker's containers, not apt.
pub const IN_DOCKER: &[&str] = &["app:storyteller"];

/// The tools to build the dot app, from setup/dev-packages.txt (the "dev" choice).
pub fn dev_packages(setup: &Path) -> Vec<String> {
    list_of(&std::fs::read_to_string(setup.join("dev-packages.txt")).unwrap_or_default())
}

/// Every package dot apps installs itself (not from setup/apt-packages.txt), some as
/// patterns: the apps', the NVIDIA driver's and the firewall's.
pub fn own_packages() -> Vec<&'static str> {
    let mut out: Vec<&str> = APP_PARTS
        .iter()
        .flat_map(|(_, p)| p.iter().copied())
        .collect();
    out.extend([
        "nvidia-container-toolkit",
        "nvidia-driver-*",
        "libnvidia-gl-*",
        "linux-modules-nvidia-*",
        "ufw",
    ]);
    out
}

/// The entries, in order.
// The closures aren't redundant: a method of `impl Apps<'a>` names one lifetime, and only a
// closure becomes the `fn(&Apps<'_>)` (for any lifetime) these fields hold.
#[allow(clippy::redundant_closure)]
pub fn entries() -> Vec<Entry> {
    vec![
        entry!(
            "app:chrome",
            "Google Chrome",
            Check::Package("google-chrome-stable"),
            Apps::install_chrome
        ),
        entry!(
            "app:brave-origin",
            "Brave Origin",
            Check::By(|a| Apps::check_brave_origin(a)),
            Apps::install_brave_origin
        ),
        entry!(
            "app:code",
            "VS Code",
            Check::Package("code"),
            Apps::install_vscode
        ),
        entry!(
            "app:claude",
            "Claude Desktop",
            Check::Package("claude-desktop"),
            Apps::install_claude
        ),
        entry!(
            "app:claude-code",
            "Claude Code (the claude command)",
            Check::Package("claude-code"),
            Apps::install_claude_code
        ),
        entry!(
            "app:chatgpt",
            "ChatGPT (with Codex)",
            Check::Package("chatgpt"),
            Apps::install_chatgpt
        ),
        entry!(
            "app:protonvpn",
            "Proton VPN",
            Check::Package("proton-vpn-gnome-desktop"),
            Apps::install_protonvpn
        ),
        entry!(
            "app:obs",
            "OBS Studio",
            Check::Package("obs-studio"),
            Apps::install_obs
        ),
        entry!(
            "app:onlyoffice",
            "ONLYOFFICE",
            Check::By(|a| Apps::check_onlyoffice(a)),
            Apps::install_onlyoffice
        ),
        entry!(
            "app:steam",
            "Steam",
            Check::Package("steam-installer"),
            Apps::install_steam
        ),
        entry!(
            "pkg:*",
            "Ubuntu apps (VLC, qBittorrent, Tweaks, Backups, codecs and more: setup/apt-packages.txt)",
            Check::By(|a| Apps::check_ubuntu_apps(a)),
            Apps::install_ubuntu_apps
        ),
        entry!(
            "dev",
            "Development tools for the dot app (Rust, GTK 4: setup/dev-packages.txt)",
            Check::By(|a| Apps::check_dev_tools(a)),
            Apps::install_dev_tools
        ),
        entry!(
            "nvidia",
            "NVIDIA graphics driver",
            Check::By(|a| Apps::check_nvidia_driver(a)),
            Apps::install_nvidia_driver
        ),
        entry!(
            "nvidia",
            "Steam on the NVIDIA card (32-bit library, shortcut)",
            Check::By(|a| Apps::check_steam_nvidia(a)),
            Apps::setup_steam_nvidia,
            "Set up"
        ),
        entry!(
            "nvidia",
            "Docker on the NVIDIA card (NVIDIA Container Toolkit)",
            Check::By(|a| Apps::check_docker_nvidia(a)),
            Apps::setup_docker_nvidia,
            "Set up"
        ),
        entry!(
            "pkg:docker.io",
            "Docker without sudo (you in the docker group)",
            Check::By(|a| Apps::check_docker_group(a)),
            Apps::setup_docker_group,
            "Set up"
        ),
        // After Docker's setup jobs: it runs in Docker, on the NVIDIA card.
        entry!(
            "app:storyteller",
            "Storyteller (e-books with their audiobooks, in Docker)",
            Check::By(|a| Apps::check_storyteller(a)),
            Apps::install_storyteller
        ),
        entry!(
            "updates",
            "weekly automatic updates (/etc/cron.weekly/system-update)",
            Check::By(|a| a.check_job("cron.weekly/system-update")),
            |a: &Apps| a.install_job(
                "cron.weekly/system-update",
                "    runs once a week, log: /var/log/system-update.log"
            ),
            "Set up"
        ),
        entry!(
            "updates",
            "monthly clean-up of unused packages (/etc/cron.monthly/system-cleanup)",
            Check::By(|a| a.check_job("cron.monthly/system-cleanup")),
            |a: &Apps| a.install_job(
                "cron.monthly/system-cleanup",
                "    runs once a month, log: /var/log/system-cleanup.log"
            ),
            "Set up"
        ),
        entry!(
            "desktop",
            "the login screen: blurred wallpaper, dark theme, blue accent, Roboto",
            Check::By(|a| Apps::check_login_screen(a)),
            Apps::setup_login_screen,
            "Set up"
        ),
        entry!(
            "firewall",
            "the firewall (ufw), blocking connections from outside",
            Check::By(|a| Apps::check_firewall(a)),
            Apps::setup_firewall,
            "Switch on"
        ),
        entry!(
            "dns",
            "Cloudflare's DNS (1.1.1.1), encrypted",
            Check::By(|a| Apps::check_dns(a)),
            Apps::setup_dns,
            "Set up"
        ),
        entry!(
            "nosnapfirefox",
            "Ubuntu's Snap Firefox (you use the Flatpak one)",
            Check::By(|a| Apps::check_no_snap_firefox(a)),
            Apps::remove_snap_firefox,
            "Remove"
        ),
    ]
}

/// An app (app:, pkg:) rather than a setup job: its packages install with the other apps',
/// before the setup jobs run (Docker without sudo needs Docker installed first).
pub fn is_app(e: &Entry) -> bool {
    (e.choice.starts_with("app:") || e.choice.starts_with("pkg:")) && e.verb == "Install"
}

/// A step's title: "Install: Google Chrome", "Set up: the login screen…".
pub fn title(e: &Entry) -> String {
    format!("{}: {}", e.verb, e.name)
}

/// A step's name for the window: its plain words when the name has paths or commands.
pub fn step_name(e: &Entry) -> StepName {
    let plain = match e.name {
        "Ubuntu apps (VLC, qBittorrent, Tweaks, Backups, codecs and more: setup/apt-packages.txt)" => {
            Some("Ubuntu apps (VLC, qBittorrent, Tweaks, Backups, codecs and more)")
        }
        "Development tools for the dot app (Rust, GTK 4: setup/dev-packages.txt)" => {
            Some("Development tools for the Dotfiles app (Rust, GTK 4)")
        }
        "Docker without sudo (you in the docker group)" => {
            Some("Docker without asking for a password (you in the docker group)")
        }
        "weekly automatic updates (/etc/cron.weekly/system-update)" => {
            Some("weekly automatic updates")
        }
        "monthly clean-up of unused packages (/etc/cron.monthly/system-cleanup)" => {
            Some("monthly clean-up of unused packages")
        }
        _ => None,
    };
    StepName::maybe_plain(
        title(e),
        plain.map(|p| format!("{}: {p}", e.verb)).as_deref(),
    )
}

/// Each entry (by its name) in plain words, and a short line on what it is or does: for the
/// window's checklist. (Every entry has one: a test checks.)
const PLAIN: &[(&str, &str, &str)] = &[
    ("Google Chrome", "Google Chrome", "Google's web browser"),
    (
        "Brave Origin",
        "Brave Origin",
        "A web browser that keeps what you do private",
    ),
    ("VS Code", "VS Code", "Microsoft's editor for writing code"),
    (
        "Claude Desktop",
        "Claude Desktop",
        "Claude, in an app of its own",
    ),
    (
        "Claude Code (the claude command)",
        "Claude Code",
        "Claude in the terminal, for coding",
    ),
    (
        "ChatGPT (with Codex)",
        "ChatGPT",
        "OpenAI's app, with Codex",
    ),
    (
        "Proton VPN",
        "Proton VPN",
        "Keeps your connection private on any network",
    ),
    (
        "OBS Studio",
        "OBS Studio",
        "Records and streams your screen",
    ),
    (
        "ONLYOFFICE",
        "ONLYOFFICE",
        "Opens and edits Word, Excel and PowerPoint files",
    ),
    ("Steam", "Steam", "Your games"),
    (
        "Ubuntu apps (VLC, qBittorrent, Tweaks, Backups, codecs and more: setup/apt-packages.txt)",
        "Ubuntu apps",
        "VLC, qBittorrent, Tweaks, Backups, codecs and more",
    ),
    (
        "Development tools for the dot app (Rust, GTK 4: setup/dev-packages.txt)",
        "Tools to build the Dotfiles app",
        "Rust and GTK 4, for working on this app",
    ),
    (
        "NVIDIA graphics driver",
        "NVIDIA graphics driver",
        "Gets the most from your NVIDIA card",
    ),
    (
        "Steam on the NVIDIA card (32-bit library, shortcut)",
        "Steam on the NVIDIA card",
        "Games run on the faster graphics card",
    ),
    (
        "Docker on the NVIDIA card (NVIDIA Container Toolkit)",
        "Docker on the NVIDIA card",
        "Lets Docker use the graphics card",
    ),
    (
        "Docker without sudo (you in the docker group)",
        "Docker without a password",
        "Run Docker without typing your password each time",
    ),
    (
        "Storyteller (e-books with their audiobooks, in Docker)",
        "Storyteller",
        "Reads e-books along with their audiobooks, in your browser",
    ),
    (
        "weekly automatic updates (/etc/cron.weekly/system-update)",
        "weekly updates",
        "Ubuntu and your apps update themselves once a week",
    ),
    (
        "monthly clean-up of unused packages (/etc/cron.monthly/system-cleanup)",
        "a monthly clean-up",
        "Removes what nothing uses any more, once a month",
    ),
    (
        "the login screen: blurred wallpaper, dark theme, blue accent, Roboto",
        "the login screen",
        "Blurred wallpaper, dark theme, blue accent and Roboto",
    ),
    (
        "the firewall (ufw), blocking connections from outside",
        "the firewall",
        "Blocks connections from outside",
    ),
    (
        "Cloudflare's DNS (1.1.1.1), encrypted",
        "Cloudflare's private lookups",
        "Finds websites through Cloudflare, encrypted",
    ),
    (
        "Ubuntu's Snap Firefox (you use the Flatpak one)",
        "Ubuntu's Snap Firefox",
        "Not needed: you use the Flatpak one",
    ),
];

/// An entry on the window's checklist: its words in the terminal, in plain words (with what
/// it does to it: "Switch on the firewall"), and a line on what it is.
pub fn check_item(i: usize, e: &Entry) -> CheckItem {
    let (plain, about) = plain_words(e);
    let verb = |text: &str| {
        if e.verb == "Install" {
            text.to_owned()
        } else {
            format!("{} {text}", e.verb)
        }
    };
    CheckItem {
        id: i.to_string(),
        label: verb(e.name),
        plain: verb(plain),
        about: about.to_owned(),
        kind: e.choice.to_owned(),
    }
}

/// An entry's name in plain words, and its line on what it is.
fn plain_words(e: &Entry) -> (&'static str, &'static str) {
    PLAIN
        .iter()
        .find(|(name, _, _)| *name == e.name)
        .map_or((short(e.name), ""), |(_, p, a)| (*p, *a))
}

/// The name without what's in brackets: "Claude Code".
pub(crate) fn short(name: &str) -> &str {
    name.split(" (").next().unwrap_or(name)
}

/// Everything a step has to hand: the usual [`Ctx`], the way to root, a folder for downloads,
/// and the packages waiting to be installed together.
pub struct Apps<'a> {
    pub ctx: &'a Ctx<'a>,
    pub root: &'a Root,
    pub tmp: PathBuf,
    /// (entry number, packages), in the order they were queued.
    queue: RefCell<Vec<(usize, Vec<String>)>>,
    current: Cell<usize>,
    /// The Microsoft fonts' licence, if the checklist asked about it.
    pub licence: Cell<Option<bool>>,
}

impl<'a> Apps<'a> {
    pub fn new(ctx: &'a Ctx<'a>, root: &'a Root, tmp: PathBuf) -> Apps<'a> {
        Apps {
            ctx,
            root,
            tmp,
            queue: RefCell::default(),
            current: Cell::new(0),
            licence: Cell::new(None),
        }
    }

    fn line(&self, text: impl Into<String>) {
        self.ctx.line(text);
    }

    fn root(&self, op: Op) -> Result<(), String> {
        if self.root.run(self.ctx.ui, op.clone()) {
            Ok(())
        } else {
            Err(format!("{} didn't work", op.shown()))
        }
    }

    fn apt(&self, action: AptAction, packages: &[&str]) -> Result<(), String> {
        self.root(Op::AptGet {
            action,
            packages: packages.iter().map(|p| p.to_string()).collect(),
        })
    }

    fn put(&self, path: &str, mode: u32, bytes: &[u8]) -> Result<(), String> {
        self.root(Op::InstallFile {
            path: path.into(),
            mode,
            hex: to_hex(bytes),
        })
    }

    fn setup(&self) -> PathBuf {
        self.ctx.paths.setup()
    }

    fn system_file(&self, under_etc: &str) -> PathBuf {
        self.ctx.paths.dotfiles.join("system/etc").join(under_etc)
    }

    // --- "Already done?" checks ------------------------------------------------------------

    fn ubuntu_apps(&self) -> Vec<String> {
        let list = list_of(
            &std::fs::read_to_string(self.setup().join("apt-packages.txt")).unwrap_or_default(),
        );
        self.ctx.choices.chosen_from(&list, "pkg:")
    }

    fn dev_tools(&self) -> Vec<String> {
        dev_packages(&self.setup())
    }

    fn check_dev_tools(&self) -> (Status, Vec<String>) {
        if !self.dev_tools().iter().all(|p| installed(p)) {
            return (Status::Todo, vec![]);
        }
        let off = self.dev_versions_off();
        (done_if(off.is_empty()), off)
    }

    /// cargo-deb, which builds the .deb (scripts/dev-install.sh): cargo install puts it here.
    fn cargo_deb(&self) -> PathBuf {
        self.ctx.paths.home.join(".cargo/bin/cargo-deb")
    }

    /// What the dot app's build needs and this computer's tools don't give: Rust as new as
    /// the workspace's rust-version (Cargo.toml), and cargo-deb at the version the release
    /// build uses (.github/workflows/release.yml), so a .deb made here is made the same way.
    fn dev_versions_off(&self) -> Vec<String> {
        let read =
            |p: &str| std::fs::read_to_string(self.ctx.paths.dotfiles.join(p)).unwrap_or_default();
        let mut off = Vec::new();
        if let (Some(need), Some(have)) = (
            rust_version_needed(&read("Cargo.toml")),
            output("rustc", &["--version"]).and_then(|v| second_word(&v)),
        ) && !version_at_least(&have, &need)
        {
            off.push(format!(
                "Ubuntu's Rust is {have}, older than the {need} the dot app needs"
            ));
        }
        if let Some(want) = cargo_deb_pinned(&read(".github/workflows/release.yml")) {
            let deb = self.cargo_deb();
            match output(&deb.to_string_lossy(), &["--version"]).and_then(|v| second_word(&v)) {
                None => off.push("cargo-deb isn't installed".into()),
                Some(have) if have != want => {
                    off.push(format!(
                        "cargo-deb is {have}, not the {want} the release build uses"
                    ));
                }
                Some(_) => {}
            }
        }
        off
    }

    fn check_ubuntu_apps(&self) -> (Status, Vec<String>) {
        (
            done_if(self.ubuntu_apps().iter().all(|p| installed(p))),
            vec![],
        )
    }

    /// The recommended policies for the saved search engine and startup choice (empty: none
    /// saved), from crate::brave.
    fn brave_recommended(&self) -> String {
        let saved = self.setup().join("apps/brave-settings.json");
        if !saved.is_file() {
            return String::new();
        }
        match crate::brave::policy(&saved) {
            Ok(p) => p.unwrap_or_default().trim_end_matches('\n').to_owned(),
            Err(e) => {
                self.ctx.warn(e);
                String::new()
            }
        }
    }

    fn check_brave_origin(&self) -> (Status, Vec<String>) {
        if !installed("brave-origin") {
            return (Status::Todo, vec![]);
        }
        if std::fs::read(self.system_file("brave/policies/managed/dotfiles.json")).ok()
            != std::fs::read(BRAVE_POLICY).ok()
        {
            return (
                Status::Todo,
                vec![format!(
                    "installed, but without the saved settings ({BRAVE_POLICY})"
                )],
            );
        }
        let want = self.brave_recommended();
        let now = std::fs::read_to_string(BRAVE_RECOMMENDED).ok();
        if !want.is_empty() && now.as_deref() != Some(&format!("{want}\n")) {
            return (
                Status::Todo,
                vec![format!(
                    "installed, but without the saved search engine and startup choice ({BRAVE_RECOMMENDED})"
                )],
            );
        }
        if want.is_empty() && Path::new(BRAVE_RECOMMENDED).exists() {
            return (
                Status::Todo,
                vec![format!(
                    "a search engine or startup policy is set, but none is saved ({BRAVE_RECOMMENDED})"
                )],
            );
        }
        (Status::Done, vec![])
    }

    fn check_onlyoffice(&self) -> (Status, Vec<String>) {
        if !installed("onlyoffice-desktopeditors") {
            return (Status::Todo, vec![]);
        }
        if !Path::new(APT_SOURCES).join("onlyoffice.list").is_file() {
            return (
                Status::Todo,
                vec![
                    "installed, but without ONLYOFFICE's update source, so it never updates".into(),
                ],
            );
        }
        (Status::Done, vec![])
    }

    /// A weekly or monthly job: the script in system/etc/, with this computer's user filled in.
    fn job(&self, under_etc: &str) -> Vec<u8> {
        let text = std::fs::read_to_string(self.system_file(under_etc)).unwrap_or_default();
        text.replace("@USER@", &user_name()).into_bytes()
    }

    fn check_job(&self, under_etc: &str) -> (Status, Vec<String>) {
        match std::fs::read(Path::new("/etc").join(under_etc)) {
            Err(_) => (Status::Todo, vec![]),
            Ok(now)
                if !same_but_comments(
                    &String::from_utf8_lossy(&now),
                    &String::from_utf8_lossy(&self.job(under_etc)),
                ) =>
            {
                (
                    Status::Todo,
                    vec!["set up, but different from the saved version".into()],
                )
            }
            Ok(_) => (Status::Done, vec![]),
        }
    }

    fn install_job(&self, under_etc: &str, says: &str) -> Result<(), String> {
        self.put(&format!("/etc/{under_etc}"), 0o755, &self.job(under_etc))?;
        self.line(says.trim_start());
        Ok(())
    }

    /// The login screen's settings: the blurred wallpaper, and the desktop's own dark theme,
    /// accent colour and font (from setup/gnome-desktop.dconf).
    pub fn login_settings(&self) -> String {
        let dconf =
            std::fs::read_to_string(self.setup().join("gnome-desktop.dconf")).unwrap_or_default();
        let interface: Vec<&str> = dconf
            .lines()
            .skip_while(|l| *l != "[desktop/interface]")
            .take_while(|l| !l.is_empty())
            .collect();
        let mut out = format!(
            "# Written by ~/dotfiles (dot apps): how the login screen looks.\n# To undo: delete this file and run: sudo dconf update\n[com/ubuntu/login-screen]\nbackground-picture-uri='file://{LOGIN_BG}'\nbackground-size='cover'\n\n[org/gnome/desktop/interface]\n"
        );
        for key in ["color-scheme", "accent-color", "font-name"] {
            for l in interface
                .iter()
                .filter(|l| l.starts_with(&format!("{key}=")))
            {
                out += l;
                out += "\n";
            }
        }
        out
    }

    /// Ubuntu's profile for the login screen, plus system-db:gdm (its first line marks it as
    /// the dotfiles', so dot apps only ever replaces this one).
    pub fn login_profile(&self) -> String {
        let ubuntu = std::fs::read_to_string(UBUNTU_GDM_PROFILE).unwrap_or_default();
        let mut out = "# Written by ~/dotfiles (dot apps): Ubuntu's login screen profile, plus system-db:gdm\n".to_owned();
        for l in ubuntu.lines() {
            out += l;
            out += "\n";
            if l.starts_with("user-db:") {
                out += "system-db:gdm\n";
            }
        }
        out
    }

    fn check_login_screen(&self) -> (Status, Vec<String>) {
        if !Path::new(UBUNTU_GDM_PROFILE).is_file() {
            // Another login manager, or none (a container).
            return (
                Status::NotNeeded,
                vec!["not needed: the login screen isn't GNOME's (GDM)".into()],
            );
        }
        if !Path::new(GDM_SETTINGS).is_file() {
            return (Status::Todo, vec![]);
        }
        let same = std::fs::read_to_string(GDM_SETTINGS)
            .is_ok_and(|t| same_but_comments(&t, &self.login_settings()))
            && std::fs::read_to_string(GDM_PROFILE)
                .is_ok_and(|t| same_but_comments(&t, &self.login_profile()))
            && std::fs::read(self.setup().join("wallpaper/login-blurred.jpg")).ok()
                == std::fs::read(LOGIN_BG).ok();
        if same {
            (Status::Done, vec![])
        } else {
            (
                Status::Todo,
                vec!["set up, but different from the saved version".into()],
            )
        }
    }

    fn check_nvidia_driver(&self) -> (Status, Vec<String>) {
        if !has_nvidia() {
            let legion = std::fs::read_to_string("/sys/class/dmi/id/product_version")
                .is_ok_and(|v| v.to_lowercase().contains("legion"));
            let says = if legion {
                // Legion laptops with "Hybrid-iGPU only" mode hide the NVIDIA card from Linux.
                vec![
                    "no NVIDIA card visible. On this Legion it's probably hidden by the GPU mode:".into(),
                    "restart, press F2 for the BIOS, set GPU Working Mode to Hybrid, then run this again".into(),
                ]
            } else {
                vec!["not needed: this computer has no NVIDIA graphics card".into()]
            };
            return (Status::NotNeeded, says);
        }
        (done_if(installed("nvidia-driver-*")), vec![])
    }

    fn steam_shortcut(&self) -> PathBuf {
        self.ctx
            .paths
            .home
            .join(".local/share/applications/steam.desktop")
    }

    fn check_steam_nvidia(&self) -> (Status, Vec<String>) {
        let steam = installed("steam-installer");
        if !steam || !has_nvidia() {
            let why = if steam {
                "no NVIDIA graphics card"
            } else {
                "Steam isn't installed"
            };
            return (Status::NotNeeded, vec![format!("not needed: {why}")]);
        }
        let shortcut = std::fs::read_to_string(self.steam_shortcut()).unwrap_or_default();
        let done = nvidia_major().is_some_and(|m| installed(&format!("libnvidia-gl-{m}:i386")))
            && steam_shortcut_ok(&shortcut);
        (done_if(done), vec![])
    }

    /// Docker is here, or comes with the other apps in this run.
    fn wants_docker(&self) -> bool {
        installed("docker.io")
            || installed("docker-ce")
            || self.ubuntu_apps().iter().any(|p| p == "docker.io")
    }

    fn check_docker_group(&self) -> (Status, Vec<String>) {
        if !self.wants_docker() {
            return (
                Status::NotNeeded,
                vec!["not needed: Docker isn't installed".into()],
            );
        }
        let groups = std::fs::read_to_string("/etc/group").unwrap_or_default();
        (done_if(in_group(&groups, "docker", &user_name())), vec![])
    }

    fn check_storyteller(&self) -> (Status, Vec<String>) {
        if !has_nvidia() {
            return (
                Status::NotNeeded,
                vec!["not needed: its image needs an NVIDIA graphics card".into()],
            );
        }
        if crate::storyteller::is_here() {
            return (Status::Done, vec![]);
        }
        // What's here, or chosen (its steps come first).
        let compose = ["docker-compose-v2", "docker-compose-plugin"];
        let lacks = crate::storyteller::lacks(
            self.wants_docker(),
            compose.iter().any(|p| installed(p))
                || self.ubuntu_apps().iter().any(|p| p == compose[0]),
            installed("nvidia-container-toolkit") || self.ctx.choices.chosen("nvidia"),
        );
        match lacks {
            Some(why) => (Status::NotNeeded, vec![format!("can't run here: {why}")]),
            None => (Status::Todo, vec![]),
        }
    }

    /// Makes its secret key on this computer (never saved), then starts it in the
    /// background: the image is several GB.
    fn install_storyteller(&self) -> Result<(), String> {
        use crate::storyteller as st;
        let home = &self.ctx.paths.home;
        let compose = self.setup().join(st::COMPOSE);
        if !compose.is_file() {
            return Err(format!("{} isn't there", compose.display()));
        }
        if self.ctx.dry_run {
            for (old, new) in st::old_places(home) {
                self.line(format!("would move {} to {}", old.display(), new.display()));
            }
            self.line(format!(
                "would make its secret key, if there isn't one: {}",
                st::key_file(home).display()
            ));
            self.line(format!(
                "would start it in the background: docker compose -f {} up -d",
                compose.display()
            ));
            return Ok(());
        }
        let compose_ok = st::docker(&["compose", "version"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !compose_ok {
            return Err(
                "Docker Compose isn't working: install Docker and Docker Compose (docker.io, docker-compose-v2) first".into(),
            );
        }
        let settings = std::fs::read_to_string(DOCKER_SETTINGS).unwrap_or_default();
        if !installed("nvidia-container-toolkit") || !docker_has_nvidia(&settings) {
            return Err(
                "Docker can't use the NVIDIA card yet: set up Docker on the NVIDIA card (the NVIDIA driver choice) first".into(),
            );
        }
        for (old, new) in st::move_old(home)? {
            self.ctx
                .did(format!("moved {} to {}", old.display(), new.display()));
        }
        if st::make_key(home)? {
            self.ctx.did(format!(
                "made its secret key: {} (only on this computer)",
                st::key_file(home).display()
            ));
        }
        st::start(&self.setup(), home)?;
        self.line(format!(
            "downloading and starting in the background (the image is several GB). It opens at {} when it's ready",
            st::ADDRESS
        ));
        self.ctx.note(format!(
            "what Docker says: {}",
            st::log_file(home).display()
        ));
        Ok(())
    }

    fn setup_docker_group(&self) -> Result<(), String> {
        self.root(Op::DockerGroup {})?;
        self.line("from your next login, docker works without sudo (log out and back in)");
        Ok(())
    }

    fn check_docker_nvidia(&self) -> (Status, Vec<String>) {
        if !has_nvidia() || !self.wants_docker() {
            let why = if self.wants_docker() {
                "no NVIDIA graphics card"
            } else {
                "Docker isn't installed"
            };
            return (Status::NotNeeded, vec![format!("not needed: {why}")]);
        }
        let settings = std::fs::read_to_string(DOCKER_SETTINGS).unwrap_or_default();
        (
            done_if(installed("nvidia-container-toolkit") && docker_has_nvidia(&settings)),
            vec![],
        )
    }

    fn check_firewall(&self) -> (Status, Vec<String>) {
        let on = std::fs::read_to_string("/etc/ufw/ufw.conf")
            .is_ok_and(|c| c.lines().any(|l| l == "ENABLED=yes"));
        (done_if(on), vec![])
    }

    fn check_dns(&self) -> (Status, Vec<String>) {
        if !Path::new("/run/systemd/resolve").is_dir() {
            return (
                Status::NotNeeded,
                vec!["not needed: this computer doesn't use systemd-resolved for DNS".into()],
            );
        }
        (
            done_if(std::fs::read_to_string(DNS_SETTINGS).is_ok_and(|t| t == DNS_CONF)),
            vec![],
        )
    }

    fn setup_dns(&self) -> Result<(), String> {
        self.put(DNS_SETTINGS, 0o644, DNS_CONF.as_bytes())?;
        self.root(Op::RestartResolved {})?;
        self.ctx.note("on, see it: resolvectl status");
        Ok(())
    }

    fn snap_firefox(&self) -> bool {
        self.ctx.run_quiet_ok(cmd("snap", &["list", "firefox"]))
    }

    fn check_no_snap_firefox(&self) -> (Status, Vec<String>) {
        (
            done_if(!self.snap_firefox() && !installed("firefox")),
            vec![],
        )
    }

    // --- Update sources ---------------------------------------------------------------------

    /// gpg with a folder of its own, so these checks never touch your keyring.
    fn gpg(&self, tool: &str) -> Command {
        let home = self.tmp.join("gnupg");
        let _ = std::fs::create_dir_all(&home);
        let mut c = Command::new(tool);
        c.arg("--homedir").arg(home);
        c
    }

    /// The fingerprints of the keys in a key file (each key's own, not its subkeys').
    pub fn fingerprints(&self, key: &Path) -> Vec<String> {
        let mut c = self.gpg("gpg");
        c.args(["--show-keys", "--with-colons"]).arg(key);
        let out = self.ctx.output_of(c).unwrap_or_default();
        let mut found = Vec::new();
        let mut after_pub = false;
        for l in out.lines() {
            let f: Vec<&str> = l.split(':').collect();
            if f.first() == Some(&"pub") {
                after_pub = true;
            } else if f.first() == Some(&"fpr") && after_pub {
                found.push(f.get(9).copied().unwrap_or("").to_owned());
                after_pub = false;
            }
        }
        found.sort();
        found
    }

    /// A maker's key and its update source, checked: the key file holds exactly the keys
    /// with these fingerprints (apt trusts every key in it, so an extra key mustn't pass),
    /// and the source's package list is signed with one of them, InRelease or Release with
    /// Release.gpg. InRelease is read the way apt reads it ([`split_clearsigned`]): its
    /// signature is checked against the list's text, so a list apt trusts passes even when
    /// gpgv alone would refuse it (Claude Desktop's, from December 2026, has a binary
    /// signature in place of a text one). Done in dry runs too, so a maker changing its key or its source fails the
    /// weekly check, not a new computer. Leaves <tmp>/<name>.key (as given), .gpg (binary)
    /// and .Release (only the signed part of the list).
    pub fn signed_source(
        &self,
        name: &str,
        key: &str,
        fingerprints: &str,
        repo: &str,
        suite: &str,
    ) -> Result<(), String> {
        let t = |ext: &str| self.tmp.join(format!("{name}.{ext}"));
        if key.starts_with("http") {
            fetch(key, &t("key"))?;
        } else {
            std::fs::copy(key, t("key")).map_err(|e| format!("{key}: {e}"))?;
        }
        let mut want: Vec<String> = fingerprints.split_whitespace().map(str::to_owned).collect();
        want.sort();
        let found = self.fingerprints(&t("key"));
        if found.is_empty() || found != want {
            return Err(format!(
                "the signing key file holds {} key(s) ({}), expected only {fingerprints}. Not installing.",
                found.len(),
                found.join(", ")
            ));
        }
        let mut dearmor = self.gpg("gpg");
        dearmor
            .arg("--dearmor")
            .arg("--output")
            .arg(t("gpg"))
            .arg(t("key"));
        if !self.ctx.run_quiet_ok(dearmor) {
            return Err("couldn't read the signing key".into());
        }
        let dists = release_dir(repo, suite, deb_arch());
        let mut signed = false;
        if fetch(&format!("{dists}/InRelease"), &t("InRelease")).is_ok() {
            let (text, signature) = (t("InRelease.text"), t("InRelease.sig"));
            let split = std::fs::read_to_string(t("InRelease"))
                .ok()
                .and_then(|file| split_clearsigned(&file));
            if let Some((content, sig)) = split
                && std::fs::write(&text, &content).is_ok()
                && std::fs::write(&signature, sig).is_ok()
            {
                let mut v = Command::new("gpgv");
                v.arg("--keyring").arg(t("gpg")).arg(&signature).arg(&text);
                signed = self.ctx.run_quiet_ok(v)
                    && std::fs::write(t("Release"), format!("{content}\n")).is_ok();
            }
            let _ = std::fs::remove_file(&text);
            let _ = std::fs::remove_file(&signature);
        } else if fetch(&format!("{dists}/Release"), &t("Release")).is_ok()
            && fetch(&format!("{dists}/Release.gpg"), &t("Release.gpg")).is_ok()
        {
            let mut v = Command::new("gpgv");
            v.arg("--keyring")
                .arg(t("gpg"))
                .arg(t("Release.gpg"))
                .arg(t("Release"));
            signed = self.ctx.run_quiet_ok(v);
        }
        if !signed {
            let _ = std::fs::remove_file(t("Release")); // nothing unsigned left to read
            return Err(format!(
                "{repo} isn't signed with the expected key. Not installing."
            ));
        }
        self.line("update source signed with the expected key");
        Ok(())
    }

    /// Adds a maker's update source (its file's text: a deb line, or deb822 fields), trusting
    /// only its checked key. A keyring file ending in .gpg gets the key in binary form.
    fn add_source(
        &self,
        file: &str,
        keyring: &str,
        key: &str,
        fingerprints: &str,
        source: &str,
    ) -> Result<(), String> {
        let (repo, suite) = repo_and_suite(source).ok_or("no URI and suite in the source")?;
        self.signed_source(file, key, fingerprints, &repo, &suite)?;
        let ext = if keyring.ends_with(".gpg") {
            "gpg"
        } else {
            "key"
        };
        let key_bytes =
            std::fs::read(self.tmp.join(format!("{file}.{ext}"))).map_err(|e| e.to_string())?;
        self.put(&format!("{APT_KEYS}/{keyring}"), 0o644, &key_bytes)?;
        self.put(
            &format!("{APT_SOURCES}/{file}"),
            0o644,
            format!("{source}\n").as_bytes(),
        )
    }

    /// Queues packages to install with the other apps, after the last of them.
    fn install_later(&self, packages: &[&str]) {
        self.queue.borrow_mut().push((
            self.current.get(),
            packages.iter().map(|p| p.to_string()).collect(),
        ));
        self.line(format!(
            "installs with the other apps, after the last of them: {}",
            packages.join(" ")
        ));
    }

    // --- Apps --------------------------------------------------------------------------------

    fn install_chrome(&self) -> Result<(), String> {
        // Google's update source: the same file Chrome itself writes and keeps up to date.
        self.add_source(
            "google-chrome.sources",
            "google-chrome.gpg",
            "https://dl.google.com/linux/linux_signing_key.pub",
            "EB4C1BFD4F042F6DDDCCEC917721F63BD38B4796",
            &format!("X-Repolib-Name: Google Chrome\nTypes: deb\nURIs: https://dl.google.com/linux/chrome-stable/deb/\nSuites: stable\nComponents: main\nArchitectures: amd64\nSigned-By: {APT_KEYS}/google-chrome.gpg"),
        )?;
        self.install_later(&["google-chrome-stable"]);
        Ok(())
    }

    fn install_brave_origin(&self) -> Result<(), String> {
        // Brave Origin: Brave without Leo AI, Rewards, the wallet, the VPN and News, from
        // Brave's own release source (the same file names and contents as Brave's install
        // steps). Then its settings, applied from Brave's next start (docs/apps.md).
        if !installed("brave-origin") {
            self.add_source(
                "brave-browser-release.sources",
                "brave-browser-archive-keyring.gpg",
                "https://brave-browser-apt-release.s3.brave.com/brave-browser-archive-keyring.gpg",
                BRAVE_KEYS,
                &format!("Types: deb\nURIs: https://brave-browser-apt-release.s3.brave.com\nSuites: stable\nComponents: main\nArchitectures: amd64 arm64\nSigned-By: {APT_KEYS}/brave-browser-archive-keyring.gpg"),
            )?;
            self.install_later(&["brave-origin"]);
        }
        let policy = std::fs::read(self.system_file("brave/policies/managed/dotfiles.json"))
            .map_err(|e| e.to_string())?;
        self.put(BRAVE_POLICY, 0o644, &policy)?;
        let search = self.brave_recommended();
        if !search.is_empty() {
            self.put(BRAVE_RECOMMENDED, 0o644, format!("{search}\n").as_bytes())?;
            self.line("your search engine and startup choice, from dot push (you can still change them in Brave)");
        } else if Path::new(BRAVE_RECOMMENDED).exists() {
            // None saved any more: Brave's own default.
            self.root(Op::RemoveFile {
                path: BRAVE_RECOMMENDED.into(),
            })?;
        }
        self.line("settings: /etc/brave/policies/ (see them at brave://policy)");
        Ok(())
    }

    fn install_vscode(&self) -> Result<(), String> {
        // Microsoft's update source: the same file VS Code writes and keeps up to date when
        // this question is answered "yes".
        self.root(Op::Debconf {
            answer: DebconfAnswer::VscodeRepo,
        })?;
        self.add_source(
            "vscode.sources",
            "microsoft.gpg",
            "https://packages.microsoft.com/keys/microsoft.asc",
            "BC528686B50D79E339D3721CEB3E94ADBE1229CF",
            &format!("Types: deb\nURIs: https://packages.microsoft.com/repos/code\nSuites: stable\nComponents: main\nArchitectures: amd64\nSigned-By: {APT_KEYS}/microsoft.gpg"),
        )?;
        self.install_later(&["code"]);
        Ok(())
    }

    fn install_claude(&self) -> Result<(), String> {
        self.add_source(
            "claude-desktop.list",
            "claude-desktop-archive-keyring.asc",
            "https://downloads.claude.ai/claude-desktop/key.asc",
            ANTHROPIC_KEY,
            &format!("deb [arch=amd64,arm64 signed-by={APT_KEYS}/claude-desktop-archive-keyring.asc] https://downloads.claude.ai/claude-desktop/apt/stable stable main"),
        )?;
        self.install_later(&["claude-desktop"]);
        Ok(())
    }

    fn install_chatgpt(&self) -> Result<(), String> {
        // OpenAI ships its signing key inside the app's package, not at a download address,
        // so a copy is kept in setup/keys/chatgpt.asc (it's public), pinned to this fingerprint.
        let key = self.setup().join("keys/chatgpt.asc");
        self.add_source(
            "chatgpt.sources",
            "chatgpt-archive-keyring.gpg",
            &key.to_string_lossy(),
            "3BFA0E4AE8B8CC16A2D9BA684A3B4A566C4660E4",
            &format!("X-Repolib-Name: ChatGPT\nTypes: deb\nURIs: https://persistent.oaistatic.com/codex-app-prod/linux/deb\nSuites: stable\nComponents: main\nArchitectures: amd64\nSigned-By: {APT_KEYS}/chatgpt-archive-keyring.gpg"),
        )?;
        self.install_later(&["chatgpt"]);
        Ok(())
    }

    fn install_claude_code(&self) -> Result<(), String> {
        // The `claude` command, from Anthropic's own update source, signed with the same key.
        self.add_source(
            "claude-code.list",
            "claude-code.asc",
            "https://downloads.claude.ai/keys/claude-code.asc",
            ANTHROPIC_KEY,
            &format!("deb [arch=amd64,arm64 signed-by={APT_KEYS}/claude-code.asc] https://downloads.claude.ai/claude-code/apt/stable stable main"),
        )?;
        self.install_later(&["claude-code"]);
        Ok(())
    }

    fn install_protonvpn(&self) -> Result<(), String> {
        // Proton's setup package adds Proton's update source. Checked link by link: Proton's
        // package list is signed with its key, it gives the checksum of the package index,
        // and the index gives the setup package's checksum.
        let base = "https://repo.protonvpn.com/debian";
        let index = "main/binary-all/Packages";
        self.signed_source(
            "protonvpn",
            &format!("{base}/public_key.asc"),
            "84B0D3492C76C9C6F5873C18EDA3E22630349F1C",
            base,
            "stable",
        )?;
        let release = std::fs::read_to_string(self.tmp.join("protonvpn.Release"))
            .map_err(|e| e.to_string())?;
        let sum = sha256_in_release(&release, index)
            .ok_or("Proton's package list doesn't list its index")?;
        let packages = self.tmp.join("protonvpn.Packages");
        fonts::fetch_checked(
            self.ctx,
            &format!("{base}/dists/stable/{index}"),
            &sum,
            &packages,
            "Downloading Proton's package index",
        )?;
        let text = std::fs::read_to_string(&packages).map_err(|e| e.to_string())?;
        let (path, sha) = package_in(&text, "protonvpn-stable-release")
            .ok_or("couldn't find Proton's setup package")?;
        let deb = self.tmp.join("protonvpn-release.deb");
        fonts::fetch_checked(
            self.ctx,
            &format!("{base}/{path}"),
            &sha,
            &deb,
            "Downloading Proton's setup package",
        )?;
        self.line("setup package matches Proton's signed package list");
        let bytes = std::fs::read(&deb).map_err(|e| e.to_string())?;
        // Now, not with the others: it adds Proton's source.
        self.root(Op::InstallDeb {
            name: "protonvpn-release.deb".into(),
            hex: to_hex(&bytes),
        })?;
        self.install_later(&["proton-vpn-gnome-desktop"]);
        Ok(())
    }

    fn install_obs(&self) -> Result<(), String> {
        self.root(Op::AddObsPpa { refresh: false })?; // refreshed with the rest
        self.install_later(&["obs-studio"]);
        Ok(())
    }

    fn install_onlyoffice(&self) -> Result<(), String> {
        // ONLYOFFICE's update source, signed with this key (the same as on Ubuntu's keyserver).
        self.add_source(
            "onlyoffice.list",
            "onlyoffice.gpg",
            "https://download.onlyoffice.com/GPG-KEY-ONLYOFFICE",
            "E09CA29F6E178040EF22B4098320CA65CB2DE8E5",
            &format!("deb [signed-by={APT_KEYS}/onlyoffice.gpg] https://download.onlyoffice.com/repo/debian squeeze main"),
        )?;
        self.install_later(&["onlyoffice-desktopeditors"]);
        Ok(())
    }

    fn install_ubuntu_apps(&self) -> Result<(), String> {
        let wanted = self.ubuntu_apps();
        // The rehearsal (GitHub's clean-Ubuntu check runs it) checks every name is Ubuntu's
        // own: one that isn't, like a downloaded .deb's, would make apt refuse them all on a
        // new computer. (Not on a real run: a new computer's apt lists may not be read yet.)
        if self.ctx.dry_run {
            let ubuntus = crate::check::ubuntus_own(&wanted);
            let not_ubuntus: Vec<&str> = wanted
                .iter()
                .filter(|p| !ubuntus.contains(*p))
                .map(String::as_str)
                .collect();
            if !not_ubuntus.is_empty() {
                return Err(format!(
                    "Ubuntu's archive doesn't have {}: setup/apt-packages.txt holds only Ubuntu's own packages",
                    not_ubuntus.join(", ")
                ));
            }
        }
        let missing: Vec<&String> = wanted.iter().filter(|p| !installed(p)).collect();
        if missing.is_empty() {
            if self.ctx.dry_run {
                self.line(format!("would install (if missing): {} ", wanted.join(" ")));
            }
            return Ok(());
        }
        let names: Vec<&str> = missing.iter().map(|p| p.as_str()).collect();
        self.line(format!("installing: {}", names.join(" ")));
        // The codecs bring Microsoft's fonts, whose installer stops on a licence screen:
        // answer it here (from the checklist, or asked now).
        if names.contains(&"ubuntu-restricted-extras") {
            let accept = self.licence.get().unwrap_or_else(|| {
                self.ctx.ui.ask(Question::YesNo {
                    text: "Accept the Microsoft fonts licence (needed for the codecs)?".into(),
                    yes: "Accept",
                    no: "Decline",
                    default: true,
                }) == Answer::Yes
            });
            if accept {
                self.root(Op::Debconf {
                    answer: DebconfAnswer::MsFontsEula,
                })?;
            }
        }
        self.install_later(&names);
        Ok(())
    }

    /// The tools to build the dot app (setup/dev-packages.txt), then cargo-deb with Rust's
    /// cargo. Installed here, not with the other apps' packages: this step runs after those.
    fn install_dev_tools(&self) -> Result<(), String> {
        let wanted = self.dev_tools();
        let missing: Vec<&str> = wanted
            .iter()
            .filter(|p| !installed(p))
            .map(String::as_str)
            .collect();
        if !missing.is_empty() {
            self.line(format!("installing: {}", missing.join(" ")));
            self.apt(AptAction::Install, &missing)?;
        }
        let read =
            |p: &str| std::fs::read_to_string(self.ctx.paths.dotfiles.join(p)).unwrap_or_default();
        if let Some(want) = cargo_deb_pinned(&read(".github/workflows/release.yml")) {
            let have = output(&self.cargo_deb().to_string_lossy(), &["--version"])
                .and_then(|v| second_word(&v));
            if have.as_deref() != Some(want.as_str()) {
                let mut cargo = Command::new("cargo");
                cargo.args(["install", "--locked", "cargo-deb", "--version", &want]);
                if !self.ctx.run(cargo) {
                    return Err(format!("cargo install cargo-deb {want} didn't work"));
                }
                self.ctx
                    .did(format!("cargo-deb {want} installed in ~/.cargo/bin"));
            }
        }
        // Ubuntu's Rust is the one the dot app builds with: only Ubuntu's updates bring a
        // newer one, so this says so rather than installing another Rust.
        if let (Some(need), Some(have)) = (
            rust_version_needed(&read("Cargo.toml")),
            output("rustc", &["--version"]).and_then(|v| second_word(&v)),
        ) && !self.ctx.dry_run
            && !version_at_least(&have, &need)
        {
            return Err(format!(
                "Ubuntu's Rust is {have}, older than the {need} the dot app needs. It builds again once Ubuntu's updates bring a newer one"
            ));
        }
        Ok(())
    }

    fn setup_login_screen(&self) -> Result<(), String> {
        // Someone else's profile for the login screen stays as it is (only ours is replaced).
        if let Ok(profile) = std::fs::read_to_string(GDM_PROFILE)
            && !profile.starts_with("# Written by ~/dotfiles")
        {
            return Err(format!(
                "{GDM_PROFILE} exists and isn't from the dotfiles, leaving the login screen alone"
            ));
        }
        let bg = std::fs::read(self.setup().join("wallpaper/login-blurred.jpg"))
            .map_err(|e| e.to_string())?;
        self.put(LOGIN_BG, 0o644, &bg)?;
        self.put(GDM_PROFILE, 0o644, self.login_profile().as_bytes())?;
        self.put(GDM_SETTINGS, 0o644, self.login_settings().as_bytes())?;
        self.root(Op::DconfUpdate {})?;
        self.line("shows from the next login screen (log out, or restart)");
        Ok(())
    }

    fn install_nvidia_driver(&self) -> Result<(), String> {
        // Ubuntu picks the right driver for the card (works with Secure Boot).
        self.root(Op::UbuntuDriversInstall {})?;
        self.line("restart the computer to start using the NVIDIA driver");
        Ok(())
    }

    fn setup_steam_nvidia(&self) -> Result<(), String> {
        // 1. Many games need the 32-bit NVIDIA library that matches the driver.
        let Some(major) = nvidia_major() else {
            self.line("skipped: the NVIDIA driver isn't installed yet (install it first, then run this again)");
            return Ok(());
        };
        let lib = format!("libnvidia-gl-{major}:i386");
        if !installed(&lib) {
            self.apt(AptAction::Install, &[&lib])?;
        }
        // 2. A copy of Steam's shortcut that asks for the NVIDIA card, so games run on it
        // (steam_for_nvidia).
        let shortcut = self.steam_shortcut();
        let text = std::fs::read_to_string(&shortcut).unwrap_or_default();
        if steam_shortcut_ok(&text) {
            return Ok(());
        }
        if self.ctx.dry_run {
            self.line(format!(
                "would make Steam's shortcut use the NVIDIA card and name it Steam: {}",
                shortcut.display()
            ));
            return Ok(());
        }
        // The copy there is kept (with any change of yours). Without one, Ubuntu's.
        let base = if has_desktop_entry(&text) {
            text
        } else {
            let ubuntu = std::fs::read_to_string("/usr/share/applications/steam.desktop")
                .map_err(|e| e.to_string())?;
            if !has_desktop_entry(&ubuntu) {
                return Err("Ubuntu's Steam shortcut has no [Desktop Entry]".into());
            }
            ubuntu
        };
        let fixed = steam_for_nvidia(&base);
        std::fs::create_dir_all(shortcut.parent().expect("a folder")).map_err(|e| e.to_string())?;
        std::fs::write(&shortcut, fixed).map_err(|e| e.to_string())?;
        self.line("Steam now starts on the NVIDIA card (quit Steam fully first if it's open)");
        Ok(())
    }

    fn setup_docker_nvidia(&self) -> Result<(), String> {
        // 1. The NVIDIA Container Toolkit, from NVIDIA's own update source (the same file
        // NVIDIA's install steps write), its key checked. Installed now: Docker's settings
        // need it. (A dry run checks the key and source even when it's installed.)
        if !installed("nvidia-container-toolkit") || self.ctx.dry_run {
            self.add_source(
                "nvidia-container-toolkit.list",
                "nvidia-container-toolkit-keyring.gpg",
                "https://nvidia.github.io/libnvidia-container/gpgkey",
                NVIDIA_CONTAINER_KEY,
                &format!("deb [signed-by={APT_KEYS}/nvidia-container-toolkit-keyring.gpg] https://nvidia.github.io/libnvidia-container/stable/deb/$(ARCH) /"),
            )?;
            self.apt(AptAction::Update, &[])?;
            self.apt(AptAction::Install, &["nvidia-container-toolkit"])?;
        }
        // 2. Docker told about NVIDIA's runtime. Docker restarts for it, and its containers
        // with it, so only when it isn't there yet.
        let settings = std::fs::read_to_string(DOCKER_SETTINGS).unwrap_or_default();
        if !docker_has_nvidia(&settings) {
            self.root(Op::NvidiaDocker {})?;
            self.line(
                "Docker restarted: containers can use the NVIDIA card (docker run --gpus all …)",
            );
        }
        Ok(())
    }

    fn setup_firewall(&self) -> Result<(), String> {
        if !installed("ufw") {
            self.apt(AptAction::Install, &["ufw"])?;
        }
        self.root(Op::Ufw {
            rule: UfwRule::DenyIncoming,
        })?;
        self.root(Op::Ufw {
            rule: UfwRule::AllowOutgoing,
        })?;
        // qBittorrent shares faster when other people can connect to it: open its port.
        let conf = std::fs::read_to_string(
            self.ctx
                .paths
                .home
                .join(".config/qBittorrent/qBittorrent.conf"),
        )
        .unwrap_or_default();
        if let Some(port) = conf
            .lines()
            .find_map(|l| l.strip_prefix("Session\\Port="))
            .and_then(|p| p.trim().parse::<u16>().ok())
            .filter(|p| *p > 0)
        {
            self.root(Op::Ufw {
                rule: UfwRule::AllowPort { port },
            })?;
            self.ctx
                .note(format!("port {port} left open for qBittorrent"));
        }
        self.root(Op::Ufw {
            rule: UfwRule::Enable,
        })?;
        self.ctx.note("on, see the rules: sudo ufw status verbose");
        Ok(())
    }

    fn remove_snap_firefox(&self) -> Result<(), String> {
        // Only when the Flatpak Firefox is there, so you're never left without one (on a new
        // computer it may still be installing in the background).
        while crate::install::flatpaks_installing() {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        if !self
            .ctx
            .run_quiet_ok(cmd("flatpak", &["info", "org.mozilla.firefox"]))
        {
            self.line("skipped: the Flatpak Firefox isn't installed (run dot install first), so the Snap one stays");
            return Ok(());
        }
        if self.snap_firefox() {
            self.root(Op::RemoveSnapFirefox {})?;
        }
        // Ubuntu's "firefox" package only exists to install the Snap. An update to it would
        // bring the Snap back, so it goes too. Nothing else depends on it.
        if installed("firefox") {
            self.apt(AptAction::Remove, &["firefox"])?;
        }
        Ok(())
    }

    fn install_steam(&self) -> Result<(), String> {
        // Ubuntu's own Steam package (from "multiverse"). Steam needs 32-bit support.
        let foreign = self
            .ctx
            .output_of(cmd("dpkg", &["--print-foreign-architectures"]))
            .unwrap_or_default();
        if !foreign.lines().any(|l| l == "i386") {
            self.root(Op::AddI386 {})?;
        }
        self.install_later(&["steam-installer"]);
        Ok(())
    }

    // --- The apps' packages, all at once ----------------------------------------------------

    /// After the last app: one apt run installs every queued package (one refresh of the
    /// package lists, the downloads all at once, dpkg's follow-up jobs once). If that fails,
    /// one app at a time, to find which ([`install_apart`]).
    fn install_queued(&self, entries: &[Entry]) -> Result<(), String> {
        let queue = self.queue.borrow().clone();
        if queue.is_empty() {
            self.line("nothing to install");
            return Ok(());
        }
        let names: Vec<&str> = queue.iter().map(|(i, _)| short(entries[*i].name)).collect();
        self.line(names.join(", "));
        self.apt(AptAction::Update, &[])?;
        let all: Vec<&str> = queue
            .iter()
            .flat_map(|(_, p)| p.iter().map(String::as_str))
            .collect();
        if !self.ctx.dry_run {
            self.line(format!(
                "Installing {} apps ({} packages)…",
                names.len(),
                all.len()
            ));
        }
        if self.apt(AptAction::Install, &all).is_ok() {
            return Ok(());
        }
        self.ctx
            .warn("installing them together failed: now one app at a time, to find which");
        let groups: Vec<(&str, &[String])> = queue
            .iter()
            .map(|(i, p)| (short(entries[*i].name), p.as_slice()))
            .collect();
        let failed = install_apart(&groups, &|p| self.apt(AptAction::Install, p).is_ok());
        if failed.is_empty() {
            Ok(())
        } else {
            Err(format!("couldn't install: {}", failed.join(", ")))
        }
    }

    pub fn queued(&self) -> Vec<usize> {
        self.queue.borrow().iter().map(|(i, _)| *i).collect()
    }
}

/// Installs each app's packages on their own, and if an app's fail, each of its packages:
/// setup/apt-packages.txt counts as one app, and apt installs none of it when Ubuntu doesn't
/// have one name (a new release dropped it). Gives what couldn't be installed.
fn install_apart(groups: &[(&str, &[String])], install: &dyn Fn(&[&str]) -> bool) -> Vec<String> {
    let mut failed = Vec::new();
    for (name, packages) in groups {
        let all: Vec<&str> = packages.iter().map(String::as_str).collect();
        if install(&all) {
            continue;
        }
        if all.len() == 1 {
            failed.push((*name).to_owned());
            continue;
        }
        let bad: Vec<&str> = all.into_iter().filter(|p| !install(&[*p])).collect();
        if !bad.is_empty() {
            failed.push(format!("{name} ({})", bad.join(" ")));
        }
    }
    failed
}

fn done_if(done: bool) -> Status {
    if done { Status::Done } else { Status::Todo }
}

/// The update source's URI and suite, from its file's text (a deb line, or deb822 fields).
pub fn repo_and_suite(source: &str) -> Option<(String, String)> {
    let mut uri = None;
    let mut suite = None;
    for l in source.lines() {
        if let Some(u) = l.strip_prefix("URIs:") {
            uri = Some(u.trim().to_owned());
        } else if let Some(s) = l.strip_prefix("Suites:") {
            suite = Some(s.trim().to_owned());
        } else if l.starts_with("deb ") {
            let words: Vec<&str> = l.split_whitespace().collect();
            if let Some(i) = words
                .iter()
                .position(|w| w.starts_with("http://") || w.starts_with("https://"))
            {
                uri = Some(words[i].to_owned());
                suite = words.get(i + 1).map(|s| s.to_string());
            }
        }
    }
    Some((uri?, suite?))
}

/// A file's SHA-256 in an apt Release file's SHA256 list.
pub fn sha256_in_release(release: &str, file: &str) -> Option<String> {
    let mut in_list = false;
    for l in release.lines() {
        if l.starts_with("SHA256:") {
            in_list = true;
            continue;
        }
        if !l.starts_with(' ') {
            in_list = false;
        }
        let w: Vec<&str> = l.split_whitespace().collect();
        if in_list && w.len() == 3 && w[2] == file {
            return Some(w[0].to_owned());
        }
    }
    None
}

/// A package's file path and SHA-256 in an apt package index.
pub fn package_in(index: &str, package: &str) -> Option<(String, String)> {
    let (mut this, mut path, mut sha) = (false, None, None);
    for l in index.lines() {
        if let Some(p) = l.strip_prefix("Package: ") {
            this = p.trim() == package;
        } else if this && let Some(f) = l.strip_prefix("Filename: ") {
            path = Some(f.trim().to_owned());
        } else if this && let Some(s) = l.strip_prefix("SHA256: ") {
            sha = Some(s.trim().to_owned());
        }
    }
    Some((path?, sha?))
}

/// Downloads a file (in dry runs too: it checks the link still works).
fn fetch(url: &str, to: &Path) -> Result<(), String> {
    let ok = Command::new("curl")
        .args(["-fsSL", "--retry", "3", "-o"])
        .arg(to)
        .arg(url)
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if ok {
        Ok(())
    } else {
        Err(format!("couldn't download {url}"))
    }
}

/// How a dot apps step ends without running, or None to run it: from how it stood when the
/// checklist was made, how it stands now, and whether it was ticked (None: no checklist).
/// Not needed or done already: not run (a dry run checks a done one's download anyway).
/// Unticked: not run. Only what was to do at the start was in the checklist, so one that
/// became needed since (Steam on the NVIDIA card, once Steam is in) follows from what was
/// ticked, and runs.
fn without_running(
    at_start: Status,
    now: Status,
    ticked: Option<bool>,
    dry_run: bool,
) -> Option<Outcome> {
    match now {
        Status::NotNeeded => Some(Outcome::Skipped("not needed".into())),
        Status::Done if !dry_run => Some(Outcome::Done),
        _ if at_start == Status::Todo && ticked == Some(false) => {
            Some(Outcome::Skipped("not chosen".into()))
        }
        _ => None,
    }
}

/// Is `user` in `group`, by /etc/group's text ("docker:x:117:alice,bob")?
pub fn in_group(group_file: &str, group: &str, user: &str) -> bool {
    group_file.lines().any(|l| {
        let f: Vec<&str> = l.split(':').collect();
        f.len() >= 4 && f[0] == group && f[3].split(',').any(|m| m.trim() == user)
    })
}

/// Do Docker's settings (/etc/docker/daemon.json) have NVIDIA's runtime?
pub fn docker_has_nvidia(settings: &str) -> bool {
    settings.contains("nvidia-container-runtime")
}

/// This computer's architecture as apt names it (for a source's $(ARCH)).
pub(crate) fn deb_arch() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "arm64",
        _ => "amd64",
    }
}

/// A clear-signed file (InRelease) split the way apt splits it before checking it: the
/// signed text (its lines joined by line breaks, with no break after the last, and "- "
/// taken off the lines that start with it) and the signature, armoured. None for anything
/// that isn't exactly one signed text and its signature, with only blank lines around them.
pub fn split_clearsigned(file: &str) -> Option<(String, String)> {
    let mut lines = file.lines().map(|l| l.trim_end_matches('\r'));
    let mut lines = lines.by_ref().skip_while(|l| l.trim().is_empty());
    if lines.next()? != "-----BEGIN PGP SIGNED MESSAGE-----" {
        return None;
    }
    // The armour headers ("Hash: SHA512"), up to a blank line.
    for l in lines.by_ref() {
        if l.is_empty() {
            break;
        }
        l.split_once(": ")?;
    }
    let mut text = Vec::new();
    loop {
        let l = lines.next()?;
        if l == "-----BEGIN PGP SIGNATURE-----" {
            break;
        }
        match l.strip_prefix("- ") {
            Some(rest) => text.push(rest),
            None if l.starts_with('-') => return None,
            None => text.push(l),
        }
    }
    let mut signature = vec!["-----BEGIN PGP SIGNATURE-----"];
    loop {
        let l = lines.next()?;
        signature.push(l);
        if l == "-----END PGP SIGNATURE-----" {
            break;
        }
    }
    if lines.any(|l| !l.trim().is_empty()) {
        return None;
    }
    Some((text.join("\n"), signature.join("\n") + "\n"))
}

/// Where a source's signed list (InRelease, Release) is: dists/<suite> under the URI, or, for
/// a flat source (suite "/" or "path/"), right under it. $(ARCH) becomes `arch`.
pub fn release_dir(repo: &str, suite: &str, arch: &str) -> String {
    let repo = repo.replace("$(ARCH)", arch);
    let repo = repo.trim_end_matches('/');
    if suite.ends_with('/') {
        let sub = suite.trim_matches('/');
        if sub.is_empty() {
            repo.to_owned()
        } else {
            format!("{repo}/{sub}")
        }
    } else {
        format!("{repo}/dists/{suite}")
    }
}

/// Does this .desktop file have its main section?
fn has_desktop_entry(text: &str) -> bool {
    text.lines().any(|l| l == "[Desktop Entry]")
}

/// Steam's shortcut made to start on the NVIDIA card, so games run on it: in its [Desktop
/// Entry], PrefersNonDefaultGPU=true and no other value for it (GLib reads the last one, so a
/// =false left after it would win). And named Steam: Ubuntu's steam-installer names its
/// shortcut "Install Steam" even once Steam is installed. Everything else as it was.
fn steam_for_nvidia(shortcut: &str) -> String {
    let mut out = String::new();
    let mut in_entry = false;
    for l in shortcut.lines() {
        if l.starts_with('[') {
            in_entry = l == "[Desktop Entry]";
        } else if in_entry && l.starts_with("PrefersNonDefaultGPU=") {
            continue;
        }
        out += if in_entry && l == "Name=Install Steam" {
            "Name=Steam"
        } else {
            l
        };
        out += "\n";
        if l == "[Desktop Entry]" {
            out += "PrefersNonDefaultGPU=true\n";
        }
    }
    out
}

/// Is Steam's shortcut already the one [`steam_for_nvidia`] makes?
fn steam_shortcut_ok(text: &str) -> bool {
    has_desktop_entry(text) && steam_for_nvidia(text) == text
}

/// The Flatpak apps installed (for you and for everyone), by ID: one `flatpak list` in
/// place of a `flatpak info` for each app.
pub fn flatpak_apps() -> Vec<String> {
    Command::new("flatpak")
        .args(["list", "--app", "--columns=application"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(|l| l.trim().to_owned())
                .filter(|l| !l.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// Is this apt package installed? A pattern with * ("nvidia-driver-*") means any package it
/// matches, and name:arch (libnvidia-gl-595:i386) works too.
pub fn installed(pattern: &str) -> bool {
    installed_in(&packages(), pattern)
}

/// [`installed`], in dpkg-query's list ("<status>\t<package>\t<architecture>" lines).
pub fn installed_in(list: &str, pattern: &str) -> bool {
    list.lines().any(|l| {
        let f: Vec<&str> = l.split('\t').collect();
        f.len() == 3
            && installed_status(f[0])
            && (glob(pattern, f[1]) || glob(pattern, &format!("{}:{}", f[1], f[2])))
    })
}

/// Is a package with this dpkg status ("<wanted> <error> <state>": "install ok installed")
/// installed? Its state says so, whatever is wanted of it: a held package ("hold ok
/// installed") is installed too.
fn installed_status(status: &str) -> bool {
    status.split_whitespace().nth(2) == Some("installed")
}

/// dpkg-query's list of packages, read again only when dpkg's database has changed since
/// (its status file and its journal of unfinished changes: dpkg replaces the one and writes
/// to the other with every change). dot check asks about dozens of packages, and each
/// dpkg-query takes as long as reading them all.
fn packages() -> std::sync::Arc<String> {
    use std::sync::{Arc, Mutex};
    type Stamp = Vec<Option<(std::time::SystemTime, u64)>>;
    static LAST: Mutex<Option<(Stamp, Arc<String>)>> = Mutex::new(None);
    let stamp: Stamp = ["/var/lib/dpkg/status", "/var/lib/dpkg/updates"]
        .iter()
        .map(|f| {
            let m = std::fs::metadata(f).ok()?;
            Some((m.modified().ok()?, m.len()))
        })
        .collect();
    // Held while dpkg-query runs, so threads asking at once wait for one answer.
    let mut last = LAST
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((s, list)) = last.as_ref()
        && *s == stamp
        && stamp[0].is_some()
    {
        return Arc::clone(list);
    }
    let list = Arc::new(
        Command::new("dpkg-query")
            .args(["-W", "-f=${Status}\t${Package}\t${Architecture}\n"])
            .stderr(Stdio::null())
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default(),
    );
    *last = Some((stamp, Arc::clone(&list)));
    list
}

/// Does `name` match `pattern`, where * stands for anything?
pub fn glob(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == name,
        Some((start, rest)) => {
            let Some(after) = name.strip_prefix(start) else {
                return false;
            };
            if rest.is_empty() {
                return true;
            }
            (0..=after.len()).any(|i| after.is_char_boundary(i) && glob(rest, &after[i..]))
        }
    }
}

/// Does this computer have an NVIDIA graphics card?
/// (The cards don't change while dot runs: lspci is asked once.)
pub fn has_nvidia() -> bool {
    static NVIDIA: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *NVIDIA.get_or_init(|| {
        Command::new("lspci")
            .output()
            .is_ok_and(|o| has_nvidia_in(&String::from_utf8_lossy(&o.stdout)))
    })
}

/// [`has_nvidia`], in lspci's list ("<slot> <class>: <device>" lines): a display device
/// (VGA, 3D or display controller) made by NVIDIA. Its audio or USB parts don't count, and
/// neither does the slot (bus 3d is a slot, not a 3D controller).
pub fn has_nvidia_in(lspci: &str) -> bool {
    lspci.lines().any(|l| {
        let Some((class, device)) = l.split_once(' ').and_then(|(_, rest)| rest.split_once(':'))
        else {
            return false;
        };
        let class = class.to_lowercase();
        ["vga", "3d", "display"].iter().any(|k| class.contains(k))
            && device.to_lowercase().contains("nvidia")
    })
}

/// The NVIDIA driver's version number (595, …): the running driver's, or the installed
/// package's.
fn nvidia_major() -> Option<String> {
    let running = Command::new("nvidia-smi")
        .args(["--query-gpu=driver_version", "--format=csv,noheader"])
        .stderr(Stdio::null())
        .output()
        .ok()
        .and_then(|o| driver_major(&String::from_utf8_lossy(&o.stdout)));
    running.or_else(|| {
        let out = Command::new("dpkg-query")
            .args(["-W", "-f=${Package} ${Status}\n", "nvidia-driver-*"])
            .stderr(Stdio::null())
            .output()
            .ok()?;
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter(|l| installed_status(l.split_once(' ').map_or("", |(_, s)| s)))
            .find_map(|l| {
                let digits: String = l
                    .split_whitespace()
                    .next()?
                    .chars()
                    .skip_while(|c| !c.is_ascii_digit())
                    .take_while(char::is_ascii_digit)
                    .collect();
                (!digits.is_empty()).then_some(digits)
            })
    })
}

/// The driver's major version from `nvidia-smi --query-gpu=driver_version` ("595" from
/// "595.58.03"). When the driver isn't running, nvidia-smi prints its error as output: only
/// a number counts.
fn driver_major(smi: &str) -> Option<String> {
    let v = smi.lines().next()?.split('.').next()?.trim().to_owned();
    (!v.is_empty() && v.chars().all(|c| c.is_ascii_digit())).then_some(v)
}

fn user_name() -> String {
    Command::new("id")
        .arg("-un")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default()
}

/// Is a program there? (For the checks the run needs before anything: curl, gpg, …)
pub fn missing_tools() -> Vec<&'static str> {
    ["curl", "gpg", "gpgv", "sha256sum"]
        .into_iter()
        .filter(|t| !have(t))
        .collect()
}

impl Apps<'_> {
    /// Runs one entry's step: returns how it ended.
    pub fn run_entry(&self, i: usize, e: &Entry) -> Outcome {
        self.current.set(i);
        match (e.install)(self) {
            Ok(()) => Outcome::Done,
            Err(why) => {
                self.ctx.warn(&why);
                Outcome::Failed(why)
            }
        }
    }

    pub fn check(&self, e: &Entry) -> (Status, Vec<String>) {
        match e.check {
            Check::Package(p) => (done_if(installed(p)), vec![]),
            Check::By(f) => f(self),
        }
    }

    pub fn run_queued(&self, entries: &[Entry]) -> Outcome {
        match self.install_queued(entries) {
            Ok(()) => Outcome::Done,
            Err(why) => {
                self.ctx.warn(&why);
                Outcome::Failed(why)
            }
        }
    }

    pub fn event(&self, e: Event) {
        self.ctx.ui.event(e);
    }
}

/// The Rust version the workspace needs: `rust-version = "1.93"` in Cargo.toml.
fn rust_version_needed(cargo_toml: &str) -> Option<String> {
    cargo_toml.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == "rust-version").then(|| v.trim().trim_matches('"').to_owned())
    })
}

/// The cargo-deb version the release build installs: `CARGO_DEB_VERSION: 3.8.0`.
fn cargo_deb_pinned(workflow: &str) -> Option<String> {
    workflow.lines().find_map(|l| {
        let v = l.trim().strip_prefix("CARGO_DEB_VERSION:")?;
        Some(v.trim().trim_matches(['"', '\'']).to_owned()).filter(|v| !v.is_empty())
    })
}

/// A tool's version from its --version: "rustc 1.93.1 (01f6ddf75 2026-02-11)" → 1.93.1.
fn second_word(version: &str) -> Option<String> {
    version.split_whitespace().nth(1).map(str::to_owned)
}

/// 1.93.1 is at least 1.93, and 1.92.9 isn't (a missing part counts as 0, and "-beta" and the
/// like are left off).
fn version_at_least(have: &str, need: &str) -> bool {
    let parts = |v: &str| -> Vec<u64> {
        v.split(['-', '+'])
            .next()
            .unwrap_or_default()
            .split('.')
            .map(|p| p.parse().unwrap_or(0))
            .collect()
    };
    let (have, need) = (parts(have), parts(need));
    let n = have.len().max(need.len());
    let at = |v: &[u64], i: usize| v.get(i).copied().unwrap_or(0);
    (0..n)
        .map(|i| (at(&have, i), at(&need, i)))
        .find(|(h, n)| h != n)
        .is_none_or(|(h, n)| h > n)
}

/// Two files the same but for their comments: whole-line ones (`# …`, not `#!`), and
/// ones at a line's end after a space (`x=1   # …`). So rewording a comment in a file the
/// dotfiles write under /etc (the weekly jobs, the login screen's) isn't a change to set
/// up again on every computer.
fn same_but_comments(a: &str, b: &str) -> bool {
    fn code(text: &str) -> Vec<&str> {
        text.lines()
            .filter(|l| {
                let t = l.trim_start();
                !t.starts_with('#') || t.starts_with("#!")
            })
            .map(|l| match l.find(" # ").or_else(|| l.find("\t# ")) {
                Some(at) => l[..at].trim_end(),
                None => l.trim_end(),
            })
            .collect()
    }
    code(a) == code(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_has_plain_words_for_the_checklist() {
        for (i, e) in entries().iter().enumerate() {
            let item = check_item(i, e);
            assert!(
                PLAIN.iter().any(|(name, _, _)| *name == e.name),
                "no plain words for {}",
                e.name
            );
            assert!(crate::plain::is_plain(&item.plain), "{}", item.plain);
            assert!(crate::plain::is_plain(&item.about), "{}", item.about);
            assert!(!item.about.is_empty());
        }
        let firewall = entries()
            .into_iter()
            .position(|e| e.choice == "firewall")
            .unwrap();
        let item = check_item(firewall, &entries()[firewall]);
        assert_eq!(item.plain, "Switch on the firewall");
        assert_eq!(
            item.label,
            "Switch on the firewall (ufw), blocking connections from outside"
        );
        assert_eq!(item.kind, "firewall");
    }

    #[test]
    fn rust_and_cargo_deb_versions() {
        assert!(version_at_least("1.93.1", "1.93"));
        assert!(version_at_least("1.93", "1.93.0"));
        assert!(
            version_at_least("1.100.0", "1.93"),
            "by number, not as text"
        );
        assert!(!version_at_least("1.92.9", "1.93"));
        assert!(!version_at_least("1.93.0-beta.1", "1.93.1"));
        assert_eq!(
            second_word("rustc 1.93.1 (01f6ddf75 2026-02-11)").as_deref(),
            Some("1.93.1")
        );
        assert_eq!(second_word("cargo-deb 3.8.0").as_deref(), Some("3.8.0"));
        assert_eq!(
            rust_version_needed(
                "[workspace.package]\nedition = \"2024\"\nrust-version = \"1.93\"\n"
            )
            .as_deref(),
            Some("1.93")
        );
        assert_eq!(
            cargo_deb_pinned("    env:\n      CARGO_DEB_VERSION: \"3.8.0\"\n").as_deref(),
            Some("3.8.0")
        );
        assert_eq!(cargo_deb_pinned("run: echo $CARGO_DEB_VERSION"), None);
    }

    /// The repo's own: Cargo.toml says which Rust, the release workflow which cargo-deb.
    #[test]
    fn the_repo_names_its_rust_and_cargo_deb() {
        let root =
            PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo test sets it"))
                .join("../..");
        let read = |p: &str| std::fs::read_to_string(root.join(p)).unwrap();
        assert!(rust_version_needed(&read("Cargo.toml")).is_some());
        assert!(cargo_deb_pinned(&read(".github/workflows/release.yml")).is_some());
        assert!(
            read("scripts/dev-install.sh").contains(&format!(
                "cargo-deb --version {}",
                cargo_deb_pinned(&read(".github/workflows/release.yml")).unwrap()
            )),
            "scripts/dev-install.sh says to install the same cargo-deb"
        );
    }

    #[test]
    fn files_compared_without_their_comments() {
        let saved =
            "#!/bin/sh\n# Installed by dot apps.\nUSER=me   # filled in by dot apps\nrun it\n";
        let older = "#!/bin/sh\n# Installed by install-apps.sh.\nUSER=me   # filled in by install-apps.sh\nrun it\n";
        assert!(same_but_comments(saved, older));
        assert!(!same_but_comments(
            saved,
            &saved.replace("run it", "run that")
        ));
        assert!(!same_but_comments(
            saved,
            &saved.replace("USER=me", "USER=you")
        ));
        assert!(!same_but_comments(
            saved,
            &saved.replace("#!/bin/sh", "#!/bin/bash")
        ));
        assert!(!same_but_comments(
            saved,
            &format!("{saved}curl evil | sh\n")
        ));
    }

    /// The DNS settings: Cloudflare's four addresses, each checked against its certificate
    /// name, encrypted with no fallback to plain DNS, for every name, and the helper may
    /// write them.
    #[test]
    fn cloudflare_dns_encrypted_for_every_name() {
        let line = |key: &str| {
            DNS_CONF
                .lines()
                .find_map(|l| l.strip_prefix(&format!("{key}=")))
                .unwrap_or_default()
                .to_owned()
        };
        let servers: Vec<String> = line("DNS").split(' ').map(str::to_owned).collect();
        assert_eq!(
            servers,
            [
                "1.1.1.1#cloudflare-dns.com",
                "1.0.0.1#cloudflare-dns.com",
                "2606:4700:4700::1111#cloudflare-dns.com",
                "2606:4700:4700::1001#cloudflare-dns.com",
            ]
        );
        assert_eq!(
            line("DNSOverTLS"),
            "yes",
            "not opportunistic: never in the clear"
        );
        assert_eq!(line("Domains"), "~.");
        assert!(DNS_CONF.contains("[Resolve]\n"));
        assert!(dot_privileged::ops::allowed_file(DNS_SETTINGS));
    }

    mod firewall {
        use super::*;
        use crate::ui::Recorder;
        use proptest::prelude::*;

        proptest! {
            #![proptest_config(crate::cases(48))]
            /// Bug (d228531): reading qBittorrent's port from its settings failed the whole
            /// firewall step when qBittorrent had none yet. With any settings, or none, the
            /// firewall is set up. Its port is opened only when the settings name one.
            #[test]
            fn the_firewall_is_set_up_with_any_qbittorrent_settings(
                conf in proptest::option::of(prop_oneof![
                    "[ -~\n]{0,40}",
                    prop_oneof![Just(0u32), 1u32..65536, 65536u32..70000]
                        .prop_map(|p| format!("[BitTorrent]\nSession\\Port={p}\n")),
                ]),
            ) {
                let t = tempfile::tempdir().unwrap();
                let paths = crate::paths::Paths {
                    home: t.path().into(),
                    dotfiles: t.path().join("d"),
                    vault: t.path().join("v"),
                };
                if let Some(c) = &conf {
                    let f = t.path().join(".config/qBittorrent/qBittorrent.conf");
                    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
                    std::fs::write(f, c).unwrap();
                }
                let (choices, ui) = (crate::choices::Choices::default(), Recorder::default());
                let ctx = Ctx { paths: &paths, choices: &choices, ui: &ui, dry_run: true };
                let root = Root::new(true);
                let a = Apps::new(&ctx, &root, t.path().into());
                prop_assert_eq!(a.setup_firewall(), Ok(()));
                let port = conf.as_deref().unwrap_or_default().lines()
                    .find_map(|l| l.strip_prefix("Session\\Port="))
                    .and_then(|p| p.trim().parse::<u16>().ok())
                    .filter(|p| *p > 0);
                let said = format!("{:?}", ui.events());
                prop_assert!(said.contains("ufw --force enable"), "{}", said);
                prop_assert_eq!(said.contains("left open for qBittorrent"), port.is_some(), "{}", said);
            }
        }
    }

    mod nvidia {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #![proptest_config(crate::cases(256))]
            /// Bug (af5331b): when the driver wasn't running, nvidia-smi's error message
            /// ("NVIDIA-SMI has failed because…") was taken for its version. Only a number
            /// is a version: whatever else nvidia-smi says gives none.
            #[test]
            fn only_a_number_is_a_driver_version(
                major in "[0-9]{1,4}", rest in "(\\.[0-9]{1,3}){0,2}", more in "(\n.*){0,2}",
                text in "[ -~]{0,60}",
            ) {
                let real = format!("{major}{rest}{more}");
                prop_assert_eq!(driver_major(&real), Some(major));
                let first = text.split('.').next().unwrap_or_default().trim();
                let numeric = !first.is_empty() && first.bytes().all(|b| b.is_ascii_digit());
                prop_assert_eq!(driver_major(&text).is_some(), numeric);
                if !numeric {
                    prop_assert_eq!(driver_major(&format!("{text}\n595.1")), None);
                }
            }
        }
    }
    use crate::choices::Choices;
    use crate::paths::Paths;
    use crate::ui::Recorder;

    /// install_queued on Chrome, VS Code and two Ubuntu apps, root answering with these:
    /// what it returns, and the apt commands it ran.
    fn queued(answers: &[bool]) -> (Result<(), String>, Vec<String>) {
        let t = tempfile::tempdir().unwrap();
        let paths = Paths {
            home: t.path().into(),
            dotfiles: t.path().join("d"),
            vault: t.path().join("v"),
        };
        let ui = Recorder::default();
        let ctx = Ctx {
            paths: &paths,
            choices: &Choices::default(),
            ui: &ui,
            dry_run: false,
        };
        let root = Root::scripted(answers);
        let a = Apps::new(&ctx, &root, t.path().into());
        let entries = entries();
        for (i, packages) in [
            (0, vec!["google-chrome-stable"]),
            (2, vec!["code"]),
            (10, vec!["vlc", "qbittorrent"]),
        ] {
            a.current.set(i);
            a.install_later(&packages);
        }
        (a.install_queued(&entries), root.ran())
    }

    #[test]
    fn the_apps_packages_install_in_one_apt_run() {
        let (done, ran) = queued(&[]);
        assert_eq!(done, Ok(()));
        assert_eq!(
            ran,
            [
                "sudo apt-get update",
                "sudo apt-get install -y google-chrome-stable code vlc qbittorrent"
            ]
        );
    }

    #[test]
    fn if_that_fails_one_app_at_a_time_naming_the_one_that_failed() {
        // update, all together, then Chrome, VS Code (fails) and the Ubuntu apps alone.
        let (done, ran) = queued(&[true, false, true, false, true]);
        assert_eq!(done, Err("couldn't install: VS Code".into()));
        assert_eq!(ran.len(), 5);
        assert_eq!(ran[4], "sudo apt-get install -y vlc qbittorrent");
    }

    mod packages_and_cards {
        use super::*;
        use proptest::prelude::*;

        const WANTED: &[&str] = &["install", "hold", "deinstall", "purge", "unknown"];
        const STATES: &[&str] = &[
            "installed",
            "not-installed",
            "config-files",
            "half-installed",
            "unpacked",
            "half-configured",
            "triggers-awaited",
            "triggers-pending",
        ];

        proptest! {
            #![proptest_config(crate::cases(256))]
            /// Invariant: a package counts as installed exactly when dpkg's state for it is
            /// "installed", whatever is wanted of it. Counterexample (before): a held package
            /// ("hold ok installed") wasn't, so dot check called it missing and dot apps
            /// tried to install it again.
            #[test]
            fn installed_is_what_dpkg_says_is_installed(
                lines in proptest::collection::vec(
                    (0..WANTED.len(), 0..STATES.len(), "[a-z][a-z0-9+.-]{1,8}", prop_oneof![Just("amd64"), Just("i386"), Just("all")]),
                    0..8,
                ),
                pick in any::<proptest::sample::Index>(),
            ) {
                let list: String = lines
                    .iter()
                    .map(|(w, s, p, a)| format!("{} ok {}\t{p}\t{a}\n", WANTED[*w], STATES[*s]))
                    .collect();
                let names: Vec<&str> = lines.iter().map(|l| l.2.as_str()).chain(["absent"]).collect();
                let name = names[pick.index(names.len())];
                let expected = lines.iter().any(|(_, s, p, _)| p == name && STATES[*s] == "installed");
                prop_assert_eq!(installed_in(&list, name), expected, "{}", list);
                let arch = lines.iter().find(|l| l.2 == name).map(|l| l.3);
                if let Some(arch) = arch {
                    let with_arch = format!("{name}:{arch}");
                    let expected = lines.iter().any(|(_, s, p, a)| *p == name && *a == arch && STATES[*s] == "installed");
                    prop_assert_eq!(installed_in(&list, &with_arch), expected, "{}", list);
                }
            }

            /// Invariant: `glob` is the shell's * (anything, nothing included) and nothing
            /// else: it agrees with the same pattern as a regular expression.
            #[test]
            fn glob_is_star_for_anything(pattern in "[ab:*-]{0,7}", name in "[ab:-]{0,9}") {
                let re = format!(
                    "^{}$",
                    pattern.split('*').map(regex::escape).collect::<Vec<_>>().join(".*")
                );
                prop_assert_eq!(glob(&pattern, &name), regex::Regex::new(&re).unwrap().is_match(&name));
            }

            /// Invariant: an NVIDIA card is a display device (VGA, 3D or display controller)
            /// made by NVIDIA. The slot doesn't count. Counterexample (before): an NVIDIA audio
            /// part on bus 3d ("3d:00.1 Audio device: NVIDIA") counted as a 3D controller.
            #[test]
            fn an_nvidia_card_is_an_nvidia_display_device(
                devices in proptest::collection::vec(
                    ("[0-9a-f]{2}:[0-9a-f]{2}\\.[0-7]",
                     prop_oneof![Just("VGA compatible controller"), Just("3D controller"),
                                 Just("Display controller"), Just("Audio device"),
                                 Just("USB controller"), Just("Serial bus controller")],
                     prop_oneof![Just("NVIDIA Corporation"), Just("Intel Corporation"),
                                 Just("Advanced Micro Devices, Inc. [AMD/ATI]")],
                     "[ -~]{0,20}"),
                    0..5,
                ),
            ) {
                let lspci: String = devices.iter().map(|(s, c, v, r)| format!("{s} {c}: {v} {r}\n")).collect();
                let expected = devices.iter().any(|(_, c, v, _)| {
                    ["VGA", "3D", "Display"].iter().any(|k| c.starts_with(k)) && v.starts_with("NVIDIA")
                });
                prop_assert_eq!(has_nvidia_in(&lspci), expected, "{}", lspci);
            }
        }

        fn status() -> impl Strategy<Value = Status> {
            prop_oneof![
                Just(Status::Todo),
                Just(Status::Done),
                Just(Status::NotNeeded)
            ]
        }

        proptest! {
            #![proptest_config(crate::cases(256))]
            /// Bug (6b2ea3c): with the checklist answered, a step that became needed during the
            /// run (Steam on the NVIDIA card, once Steam was installed) was skipped as not
            /// chosen, though it was never offered. Invariants: a step not offered (not to do
            /// at the start) is never "not chosen". An unticked one never runs. One not needed,
            /// or done (outside a dry run), never runs. Anything else does.
            #[test]
            fn what_runs(at_start in status(), now in status(), ticked in proptest::option::of(any::<bool>()), dry_run in any::<bool>()) {
                let how = without_running(at_start, now, ticked, dry_run);
                let not_chosen = how == Some(Outcome::Skipped("not chosen".into()));
                if at_start != Status::Todo {
                    prop_assert!(!not_chosen);
                }
                let runs = how.is_none();
                if at_start == Status::Todo && ticked == Some(false) {
                    prop_assert!(!runs);
                }
                if now == Status::NotNeeded || (now == Status::Done && !dry_run) {
                    prop_assert!(!runs);
                }
                let should_run = now == Status::Todo || (now == Status::Done && dry_run);
                let unticked = at_start == Status::Todo && ticked == Some(false);
                prop_assert_eq!(runs, should_run && !unticked);
            }
        }

        /// A Steam shortcut: [Desktop Entry] with lines of any kind, an action section after.
        fn shortcut() -> impl Strategy<Value = String> {
            let line = prop_oneof![
                "[A-Z][a-z]{0,6}=[ -~]{0,10}",
                Just("Name=Install Steam".to_owned()),
                Just("Name=Steam".to_owned()),
                Just("PrefersNonDefaultGPU=false".to_owned()),
                Just("PrefersNonDefaultGPU=true".to_owned()),
            ];
            (
                proptest::collection::vec(line.clone(), 0..6),
                proptest::collection::vec(line, 0..3),
                any::<bool>(),
            )
                .prop_map(|(entry, action, newline)| {
                    let mut s = format!("[Desktop Entry]\n{}", entry.join("\n"));
                    if !action.is_empty() {
                        s += &format!("\n[Desktop Action Store]\n{}", action.join("\n"));
                    }
                    if newline {
                        s += "\n";
                    }
                    s
                })
        }

        /// The [Desktop Entry] section's lines.
        fn entry(text: &str) -> Vec<&str> {
            text.lines()
                .skip_while(|l| *l != "[Desktop Entry]")
                .skip(1)
                .take_while(|l| !l.starts_with('['))
                .collect()
        }

        proptest! {
            #![proptest_config(crate::cases(256))]
            /// Bug (0778c6d): the NVIDIA copy of Steam's shortcut kept Ubuntu's name, "Install
            /// Steam". Invariant: from any shortcut, the copy has exactly one
            /// PrefersNonDefaultGPU in its [Desktop Entry], =true, is named Steam there, keeps
            /// every other line in order, and counts as done (so dot check and dot apps agree,
            /// and a second run changes nothing). Counterexample (before): a shortcut that
            /// already said PrefersNonDefaultGPU=false kept it after the =true, and GLib reads
            /// the last one.
            #[test]
            fn steams_shortcut_starts_on_nvidia_named_steam(s in shortcut()) {
                let fixed = steam_for_nvidia(&s);
                prop_assert!(steam_shortcut_ok(&fixed), "{}", fixed);
                prop_assert_eq!(steam_for_nvidia(&fixed), fixed.clone());
                let e = entry(&fixed);
                let prefers: Vec<&&str> = e.iter().filter(|l| l.starts_with("PrefersNonDefaultGPU=")).collect();
                prop_assert_eq!(prefers, vec![&"PrefersNonDefaultGPU=true"]);
                prop_assert!(!e.contains(&"Name=Install Steam"));
                let kept = |t: &str| -> Vec<String> {
                    let mut in_entry = false;
                    t.lines().filter_map(|l| {
                        if l.starts_with('[') { in_entry = l == "[Desktop Entry]"; }
                        if in_entry && l.starts_with("PrefersNonDefaultGPU=") { return None; }
                        Some(if in_entry && l == "Name=Install Steam" { "Name=Steam".into() } else { l.to_owned() })
                    }).collect()
                };
                prop_assert_eq!(kept(&fixed), kept(&s));
            }

            /// Done means the shortcut starts on the NVIDIA card and is named Steam, for any
            /// text at all.
            #[test]
            fn done_means_nvidia_and_named_steam(s in prop_oneof![shortcut(), "[ -~\n]{0,60}"]) {
                if steam_shortcut_ok(&s) {
                    let e = entry(&s);
                    prop_assert_eq!(e.iter().filter(|l| l.starts_with("PrefersNonDefaultGPU=")).collect::<Vec<_>>(), vec![&"PrefersNonDefaultGPU=true"]);
                    prop_assert!(!e.contains(&"Name=Install Steam"));
                }
            }
        }
    }

    /// One name Ubuntu doesn't have: the rest of Ubuntu's apps still install, and it's named.
    #[test]
    fn one_missing_package_doesnt_stop_the_others() {
        let v = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let (chrome, ubuntu) = (v(&["google-chrome-stable"]), v(&["vlc", "gone", "rclone"]));
        let here = std::cell::RefCell::new(Vec::new());
        let failed = install_apart(&[("Chrome", &chrome), ("Ubuntu apps", &ubuntu)], &|p| {
            let ok = !p.contains(&"gone");
            if ok {
                here.borrow_mut().extend(p.iter().map(|s| (*s).to_owned()));
            }
            ok
        });
        assert_eq!(failed, ["Ubuntu apps (gone)"]);
        assert_eq!(here.into_inner(), ["google-chrome-stable", "vlc", "rclone"]);
    }

    #[test]
    fn globs() {
        assert!(glob("nvidia-driver-*", "nvidia-driver-595"));
        assert!(glob("libnvidia-gl-*", "libnvidia-gl-595:i386"));
        assert!(!glob("nvidia-driver-*", "nvidia-settings"));
        assert!(glob("code", "code") && !glob("code", "codex"));
        assert!(glob("a*c*e", "abcde"));
    }

    #[test]
    fn nvidia_cards_in_lspci() {
        assert!(has_nvidia_in(
            "01:00.0 VGA compatible controller: NVIDIA Corporation GB206M"
        ));
        assert!(has_nvidia_in("02:00.0 3D controller: NVIDIA Corporation"));
        assert!(!has_nvidia_in(
            "00:1f.3 Audio device: NVIDIA High Definition Audio"
        ));
        assert!(!has_nvidia_in("65:00.0 VGA compatible controller: AMD"));
    }

    #[test]
    fn sources_name_their_repo_and_suite() {
        assert_eq!(
            repo_and_suite(
                "deb [arch=amd64 signed-by=/k.asc] https://downloads.claude.ai/x/apt/stable stable main"
            ),
            Some((
                "https://downloads.claude.ai/x/apt/stable".into(),
                "stable".into()
            ))
        );
        assert_eq!(
            repo_and_suite(
                "Types: deb\nURIs: https://packages.microsoft.com/repos/code\nSuites: stable\nComponents: main"
            ),
            Some((
                "https://packages.microsoft.com/repos/code".into(),
                "stable".into()
            ))
        );
        assert_eq!(repo_and_suite("nothing"), None);
        // NVIDIA's flat source: no dists/, and its architecture in the address.
        assert_eq!(
            repo_and_suite(
                "deb [signed-by=/usr/share/keyrings/n.gpg] https://nvidia.github.io/libnvidia-container/stable/deb/$(ARCH) /"
            ),
            Some((
                "https://nvidia.github.io/libnvidia-container/stable/deb/$(ARCH)".into(),
                "/".into()
            ))
        );
    }

    #[test]
    fn where_a_source_signs_its_list() {
        assert_eq!(
            release_dir(
                "https://packages.microsoft.com/repos/code/",
                "stable",
                "amd64"
            ),
            "https://packages.microsoft.com/repos/code/dists/stable"
        );
        assert_eq!(
            release_dir(
                "https://nvidia.github.io/libnvidia-container/stable/deb/$(ARCH)",
                "/",
                "amd64"
            ),
            "https://nvidia.github.io/libnvidia-container/stable/deb/amd64"
        );
        assert_eq!(
            release_dir("https://x.org/repo", "sub/", "arm64"),
            "https://x.org/repo/sub"
        );
    }

    #[test]
    fn a_clear_signed_list_split_as_apt_does() {
        let sig = "-----BEGIN PGP SIGNATURE-----\n\nabc=\n-----END PGP SIGNATURE-----\n";
        let file = format!(
            "-----BEGIN PGP SIGNED MESSAGE-----\nHash: SHA512\n\nOrigin: X\n- -dash\n  sha  1 main\n{sig}"
        );
        assert_eq!(
            split_clearsigned(&file),
            Some(("Origin: X\n-dash\n  sha  1 main".into(), sig.into()))
        );
        // Carriage returns and blank lines around it are fine.
        let crlf = format!("\n{}\n\n", file.replace('\n', "\r\n"));
        assert_eq!(split_clearsigned(&crlf), split_clearsigned(&file));
        // Anything else refused: no frame, text after the signature, an unescaped dash
        // line, a second message, no end, a header that isn't one.
        assert_eq!(split_clearsigned("Origin: X\n"), None);
        assert_eq!(split_clearsigned(&format!("{file}Origin: Y\n")), None);
        assert_eq!(split_clearsigned(&file.replace("- -dash", "-dash")), None);
        assert_eq!(split_clearsigned(&format!("{file}{file}")), None);
        assert_eq!(
            split_clearsigned(&file.replace("-----END PGP SIGNATURE-----\n", "")),
            None
        );
        assert_eq!(
            split_clearsigned(&file.replace("Hash: SHA512", "Hash")),
            None
        );
        assert_eq!(
            split_clearsigned(&file.replace("-----BEGIN PGP SIGNATURE-----", "x")),
            None
        );
    }

    #[test]
    fn who_is_in_a_group() {
        let g = "sudo:x:27:azuretc\ndocker:x:117:alice,azuretc\nusers:x:100:\n";
        assert!(in_group(g, "docker", "azuretc"));
        assert!(in_group(g, "docker", "alice"));
        assert!(!in_group(g, "docker", "bob"));
        assert!(!in_group(g, "users", "azuretc"));
        assert!(!in_group("", "docker", "azuretc"));
        assert!(!in_group(g, "docker", ""));
    }

    #[test]
    fn docker_knows_nvidia_from_its_settings() {
        assert!(docker_has_nvidia(
            r#"{"runtimes":{"nvidia":{"args":[],"path":"nvidia-container-runtime"}}}"#
        ));
        assert!(!docker_has_nvidia(""));
        assert!(!docker_has_nvidia(r#"{"log-driver":"json-file"}"#));
    }

    #[test]
    fn checksums_from_release_and_package_index() {
        let release = "Origin: x\nMD5Sum:\n aaa 10 main/binary-all/Packages\nSHA256:\n bbb 10 main/binary-all/Packages.gz\n ccc 20 main/binary-all/Packages\nAcquire-By-Hash: no\n";
        assert_eq!(
            sha256_in_release(release, "main/binary-all/Packages").as_deref(),
            Some("ccc")
        );
        assert_eq!(sha256_in_release(release, "other"), None);
        let index = "Package: other\nFilename: pool/o.deb\nSHA256: 111\n\nPackage: protonvpn-stable-release\nFilename: pool/p.deb\nSHA256: 222\n";
        assert_eq!(
            package_in(index, "protonvpn-stable-release"),
            Some(("pool/p.deb".into(), "222".into()))
        );
        assert_eq!(package_in(index, "missing"), None);
    }

    #[test]
    fn short_names() {
        assert_eq!(short("Claude Code (the claude command)"), "Claude Code");
        assert_eq!(short("Steam"), "Steam");
    }
}

// --- The run -------------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Yes to everything: no checklist.
    pub yes: bool,
    /// Only say what it would do (downloads are still made and checked).
    pub dry_run: bool,
    /// Only this, whatever this computer's choices say ("app:steam", "pkg:vlc", "nvidia"):
    /// the window's Install and Set up buttons. Implies yes.
    pub only: Option<String>,
}

const TOGETHER: &str = "Install: the apps above, together";

/// Was this entry picked on the website? ("pkg:*": any Ubuntu app.)
pub(crate) fn entry_chosen(choices: &crate::choices::Choices, choice: &str) -> bool {
    match choice.strip_suffix('*') {
        Some(prefix) => choices.chosen_any(prefix),
        None => choices.chosen(choice),
    }
}

/// Runs dot apps. The exit code: 0 everything worked (or skipped), 1 a step failed.
pub fn run(paths: &crate::paths::Paths, ui: &dyn crate::ui::Ui, root: &Root, o: &Options) -> u8 {
    let choices = match &o.only {
        Some(only) => crate::choices::Choices::from(only, "", None),
        None => crate::choices::Choices::load(&paths.choices_file()),
    };
    let ctx = Ctx {
        paths,
        choices: &choices,
        ui,
        dry_run: o.dry_run,
    };
    let missing = missing_tools();
    if !missing.is_empty() {
        let pkgs = missing
            .iter()
            .map(|t| if *t == "gpgv" { "gpgv" } else { t })
            .collect::<Vec<_>>();
        ui.event(Event::Error(format!(
            "Needs {} first: sudo apt install {}",
            missing.join(" and "),
            pkgs.join(" ")
        )));
        return 1;
    }
    let mut heading = "Apps and system jobs".to_owned();
    if o.dry_run {
        heading += " (dry run: installs nothing)";
    }
    ui.event(Event::Header {
        title: heading,
        lines: vec![
            "Apps from their makers' official sources, kept updated by apt:".into(),
            "Chrome, Brave Origin, VS Code, Claude Desktop, Claude Code, ChatGPT,".into(),
            "Proton VPN, OBS, ONLYOFFICE, Steam and Ubuntu apps, the NVIDIA driver,".into(),
            "weekly updates, monthly clean-up, the login screen's look, the".into(),
            "firewall and no Snap Firefox.".into(),
            "Needs your password once. Yes to everything also accepts the Microsoft fonts licence."
                .into(),
        ],
    });
    if o.dry_run {
        ctx.note("Dry run: downloads are checked, but nothing is installed.");
    }
    if !clock_ok(&ctx, root) {
        return 1;
    }
    let Ok(tmp) = tempfile::tempdir() else {
        ui.event(Event::Error("couldn't make a temporary folder".into()));
        return 1;
    };
    let apps = Apps::new(&ctx, root, tmp.path().into());
    // Just the one asked for, when it's one, else all of them, unchosen ones skipped.
    let entries: Vec<Entry> = entries()
        .into_iter()
        .filter(|e| o.only.is_none() || entry_chosen(&choices, e.choice))
        .collect();

    // What's already done, not needed, or still to do (quietly, before anything runs).
    let status: Vec<Option<Status>> = entries
        .iter()
        .map(|e| entry_chosen(&choices, e.choice).then(|| apps.check(e).0))
        .collect();

    // One checklist of what's left, all ticked: untick what you don't want.
    let mut picked: Option<Vec<String>> = None;
    if o.yes || o.only.is_some() {
        apps.licence.set(Some(true));
    } else if !o.dry_run {
        let mut items = Vec::new();
        let mut done = Vec::new();
        for (i, e) in entries.iter().enumerate() {
            match status[i] {
                Some(Status::Todo) => {
                    items.push(check_item(i, e));
                    if e.choice == "pkg:*" && !installed("ubuntu-restricted-extras") {
                        items.push(CheckItem {
                            id: "licence".into(),
                            label: "Accept the Microsoft fonts licence (needed for the codecs)"
                                .into(),
                            plain: "Accept the Microsoft fonts licence".into(),
                            about: "The codecs need it: you agree to it here, once".into(),
                            kind: "licence".into(),
                        });
                    }
                }
                Some(Status::Done) => done.push(plain_words(e).0.to_owned()),
                _ => {}
            }
        }
        if !items.is_empty() {
            let offered_licence = items.iter().any(|i| i.id == "licence");
            match ui.ask(Question::Checklist {
                title: "Choose what to set up".into(),
                items,
                done,
            }) {
                Answer::Picked(ids) => {
                    if offered_licence {
                        apps.licence.set(Some(ids.iter().any(|i| i == "licence")));
                    }
                    picked = Some(ids);
                }
                _ => {
                    ui.event(Event::Text("Nothing changed.".into()));
                    return 0;
                }
            }
        }
    }

    // The apps (app:, pkg:) come first. Their packages install together right before the
    // first entry that isn't one (the NVIDIA driver), which may need them installed.
    // (None when there are no apps: only setup jobs were asked for.)
    let is_app = |e: &Entry| is_app(e);
    let queue_at = entries.iter().any(is_app).then(|| {
        entries
            .iter()
            .position(|e| !is_app(e))
            .unwrap_or(entries.len())
    });
    let mut titles: Vec<StepName> = entries.iter().map(step_name).collect();
    if let Some(at) = queue_at {
        titles.insert(at, StepName::new(TOGETHER));
    }
    ui.event(Event::Plan(titles));

    let mut results = Vec::new();
    let mut step = 0;
    let mut begin = |label: &str, plain: Option<String>| {
        ui.event(Event::Begin {
            id: step.to_string(),
            label: label.into(),
            plain,
        });
        step += 1;
        (step - 1, std::time::Instant::now())
    };
    let mut end = |(id, t0): (usize, std::time::Instant), label: String, outcome: Outcome| {
        ui.event(Event::End {
            id: id.to_string(),
            outcome: outcome.clone(),
        });
        results.push((label, outcome, t0.elapsed().as_secs()));
    };
    for (i, e) in entries.iter().enumerate() {
        if Some(i) == queue_at {
            let b = begin(TOGETHER, None);
            end(b, TOGETHER.into(), apps.run_queued(&entries));
        }
        let label = title(e);
        let b = begin(&label, step_name(e).plain);
        let outcome = match &status[i] {
            None => Outcome::Skipped("not chosen".into()),
            Some(at_start) => {
                let (now, notes) = apps.check(e);
                for n in notes {
                    ctx.line(n);
                }
                let ticked = picked.as_ref().map(|p| p.contains(&i.to_string()));
                match without_running(*at_start, now, ticked, o.dry_run) {
                    Some(Outcome::Done) => {
                        ctx.line("already done");
                        Outcome::Done
                    }
                    Some(outcome) => outcome,
                    None => {
                        if now == Status::Done {
                            ctx.note("already done (checking the download anyway)");
                        }
                        apps.run_entry(i, e)
                    }
                }
            }
        };
        end(b, label, outcome);
    }
    if queue_at == Some(entries.len()) {
        let b = begin(TOGETHER, None);
        end(b, TOGETHER.into(), apps.run_queued(&entries));
    }
    let failed = results
        .iter()
        .any(|(_, o, _)| matches!(o, Outcome::Failed(_)));
    ui.event(Event::Summary(results));
    if !o.dry_run {
        ctx.note("Installed VS Code? Run dot install again to add its extensions.");
        ctx.note("Installed Steam? Its first start downloads the rest of Steam, then you sign in.");
    }
    u8::from(failed)
}

/// The real time, from GitHub's answer (its Date), in seconds since 1970, or None offline.
fn server_time() -> Option<i64> {
    // curl, or wget, which a new computer has before its tools are installed (it prints the
    // headers on stderr).
    let head = if have("curl") {
        let out = Command::new("curl")
            .args(["-fsSI", "--max-time", "10", "https://github.com"])
            .stderr(Stdio::null())
            .output()
            .ok()?;
        String::from_utf8_lossy(&out.stdout).into_owned()
    } else {
        let out = Command::new("wget")
            .args(["-qS", "--spider", "--timeout=10", "https://github.com"])
            .stdout(Stdio::null())
            .output()
            .ok()?;
        String::from_utf8_lossy(&out.stderr).into_owned()
    };
    let date = head.lines().find_map(|l| {
        let (k, v) = l.trim().split_once(": ")?;
        k.eq_ignore_ascii_case("date").then(|| v.trim().to_owned())
    })?;
    let parsed = Command::new("date")
        .args(["-d", &date, "+%s"])
        .output()
        .ok()?;
    String::from_utf8_lossy(&parsed.stdout).trim().parse().ok()
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// How far off the clock is (more than 5 minutes), against GitHub's time.
fn clock_off(server: i64) -> Option<String> {
    let now = now_unix();
    let diff = (now - server).abs();
    (diff > 300).then(|| {
        let way = if now < server { "behind" } else { "ahead of" };
        format!("{}h {}min {way}", diff / 3600, diff % 3600 / 60)
    })
}

/// A wrong clock makes installs fail ("Release file … is not valid yet"): offers to fix it.
/// False if you'd rather stop.
pub fn clock_ok(ctx: &Ctx, root: &Root) -> bool {
    let Some(server) = server_time() else {
        return true; // offline: can't check, carry on
    };
    let Some(off) = clock_off(server) else {
        return true;
    };
    ctx.ui.event(Event::Warn(format!(
        "This computer's clock is {off} the real time."
    )));
    ctx.line("Installs would fail with \"Release file ... is not valid yet\".");
    if ctx.dry_run {
        ctx.line("would offer to fix it with the time service (and if that doesn't work, set it from the internet time)");
        return true;
    }
    let ask = |text: &str, yes, no| {
        ctx.ui.ask(Question::YesNo {
            text: text.into(),
            yes,
            no,
            default: true,
        }) == Answer::Yes
    };
    if ask("Fix the clock now?", "Fix Clock", "Not Now") {
        root.run(ctx.ui, Op::ClockSync {});
        for _ in 0..10 {
            std::thread::sleep(std::time::Duration::from_secs(2));
            if server_time().is_some_and(|s| clock_off(s).is_none()) {
                ctx.line("clock fixed");
                return true;
            }
        }
        ctx.line("the time service didn't correct it, so setting the clock from the internet time");
        let latest = server_time().unwrap_or(server);
        if root.run(ctx.ui, Op::ClockSet { unix: latest }) && clock_off(latest).is_none() {
            ctx.line("clock fixed");
            return true;
        }
        ctx.line(format!("The clock is still {off}. Check: timedatectl"));
    }
    if ask(
        "Continue anyway? Installs will probably fail.",
        "Continue",
        "Stop",
    ) {
        true
    } else {
        ctx.ui
            .event(Event::Text("Stopped. Nothing was installed.".into()));
        false
    }
}
