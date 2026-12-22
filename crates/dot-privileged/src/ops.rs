//! The things the root helper does, each checked before it's done, and how: a short list of
//! commands (and file writes) for each, made by [`plan`] without running anything, so the
//! tests can check exactly what runs as root.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// One thing the helper can do as root. Every variant is a struct, even one without
/// fields (`Ping {}`): serde ignores unknown fields on a unit variant, deny_unknown_fields
/// or not, and the helper must refuse a request with a field it doesn't know.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Op {
    /// Answers with Pong: the helper is running, and as which user.
    Ping {},
    /// apt-get, never stopping to ask: config files you changed are kept, and it waits for
    /// another update (Ubuntu's automatic ones) to finish first.
    AptGet {
        action: AptAction,
        packages: Vec<String>,
    },
    /// Installs a .deb file the app downloaded and checked (Proton's setup package), as
    /// apt-get install ./<name>.
    InstallDeb { name: String, hex: String },
    /// Puts a file (its bytes, as hex) at one of the places in [`allowed_file`], made by and
    /// for root, mode 644 (755 for the weekly and monthly jobs).
    InstallFile {
        path: String,
        mode: u32,
        hex: String,
    },
    /// Removes one of the files in [`allowed_file`].
    RemoveFile { path: String },
    /// Answers one of the questions a package asks while it installs.
    Debconf { answer: DebconfAnswer },
    /// Compiles the system's dconf settings (the login screen's look).
    DconfUpdate {},
    /// The firewall (ufw).
    Ufw { rule: UfwRule },
    /// Removes Ubuntu's Snap Firefox (the Flatpak one is used instead).
    RemoveSnapFirefox {},
    /// Ubuntu picks and installs the right NVIDIA driver.
    UbuntuDriversInstall {},
    /// 32-bit packages, which Steam needs.
    AddI386 {},
    /// OBS Studio's own update source (a PPA). `refresh`: refresh the package lists now
    /// (after an Ubuntu upgrade, which is how a PPA that doesn't support the new release yet
    /// shows up), and without, they're refreshed with the other apps.
    AddObsPpa { refresh: bool },
    /// Asks the time service to correct the clock now.
    ClockSync {},
    /// Sets the clock (seconds since 1970), when the time service didn't correct it.
    ClockSet { unix: i64 },
    /// Refreshes the list of firmware updates (BIOS, SSD, devices).
    FirmwareRefresh {},
    /// Installs the firmware updates there are ("nothing to update" counts as done). Only
    /// on charger power: the app checks first.
    FirmwareUpdate {},
    /// Flathub, where the Flatpak apps come from.
    AddFlathub {},
    /// Restarts the computer (once apt is free: it refuses while something installs).
    Reboot {},
    /// Lets Docker use the NVIDIA card: the NVIDIA Container Toolkit adds its runtime to
    /// Docker's settings (/etc/docker/daemon.json), then Docker restarts to read them.
    NvidiaDocker {},
    /// Lets you use Docker without sudo: adds you (the user who started the helper, as
    /// pkexec or sudo says, never a name in the request) to the docker group.
    DockerGroup {},
    /// Removes a snap you installed (never snapd, or a base or core snap).
    RemoveSnap { name: String },
    /// Restarts the DNS service (systemd-resolved), so it reads its settings again (the
    /// DNS servers in /etc/systemd/resolved.conf.d/dotfiles-dns.conf).
    RestartResolved {},
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AptAction {
    Update,
    /// Every installed package to its newest version (after an Ubuntu upgrade).
    FullUpgrade,
    Install,
    Remove,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DebconfAnswer {
    /// VS Code's package adds Microsoft's update source itself.
    VscodeRepo,
    /// The Microsoft fonts' licence, which the codecs need: accepted.
    MsFontsEula,
}

impl DebconfAnswer {
    pub fn line(self) -> &'static str {
        match self {
            DebconfAnswer::VscodeRepo => "code code/add-microsoft-repo boolean true",
            DebconfAnswer::MsFontsEula => {
                "ttf-mscorefonts-installer msttcorefonts/accepted-mscorefonts-eula select true"
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum UfwRule {
    DenyIncoming,
    AllowOutgoing,
    /// Opens a port (qBittorrent's), with a comment saying whose.
    AllowPort {
        port: u16,
    },
    Enable,
}

/// The files the helper may write or remove: these exact ones, and apt's update sources
/// and keys by name.
const ALLOWED_FILES: &[&str] = &[
    "/etc/brave/policies/managed/dotfiles.json",
    "/etc/brave/policies/recommended/dotfiles.json",
    "/etc/cron.weekly/system-update",
    "/etc/cron.monthly/system-cleanup",
    "/usr/share/backgrounds/dotfiles/login-blurred.jpg",
    "/etc/dconf/profile/gdm",
    "/etc/dconf/db/gdm.d/90-dotfiles",
    "/etc/systemd/resolved.conf.d/dotfiles-dns.conf",
];
/// The weekly and monthly jobs are programs (mode 755), and every other file is 644.
const PROGRAMS: &[&str] = &[
    "/etc/cron.weekly/system-update",
    "/etc/cron.monthly/system-cleanup",
];

/// May the helper write or remove this file? One of [`ALLOWED_FILES`], or an update source
/// in /etc/apt/sources.list.d (.list, .sources) or a key in /usr/share/keyrings (.gpg, .asc),
/// with a plain name.
pub fn allowed_file(path: &str) -> bool {
    if ALLOWED_FILES.contains(&path) {
        return true;
    }
    let in_dir = |dir: &str, ends: &[&str]| {
        path.strip_prefix(dir)
            .is_some_and(|name| plain_name(name) && ends.iter().any(|e| name.ends_with(e)))
    };
    in_dir("/etc/apt/sources.list.d/", &[".list", ".sources"])
        || in_dir("/usr/share/keyrings/", &[".gpg", ".asc"])
}

/// A file name of lowercase letters, digits and . _ -, not starting with a dot (so no
/// "..", no folders).
fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "._-".contains(c))
}

/// A snap's name: 2 to 40 lowercase letters, digits and hyphens, with a letter, and no
/// hyphen at either end or two together.
pub fn snap_name(name: &str) -> bool {
    (2..=40).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && name.chars().any(|c| c.is_ascii_lowercase())
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--")
}

/// A Debian package name (and an architecture: libnvidia-gl-595:i386), never an option.
pub fn package_name(name: &str) -> bool {
    let (pkg, arch) = match name.split_once(':') {
        Some((p, a)) => (p, Some(a)),
        None => (name, None),
    };
    let mut chars = pkg.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && pkg.len() >= 2
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "+.-".contains(c))
        && arch.is_none_or(|a| {
            !a.is_empty()
                && a.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

impl Op {
    /// Is it something the helper does, with names and paths it accepts? Err says why not.
    pub fn check(&self) -> Result<(), String> {
        match self {
            Op::AptGet { action, packages } => {
                if matches!(action, AptAction::Update | AptAction::FullUpgrade) {
                    return if packages.is_empty() {
                        Ok(())
                    } else {
                        Err("apt-get update and full-upgrade take no packages".into())
                    };
                }
                if packages.is_empty() || packages.len() > 300 {
                    return Err("apt-get needs between 1 and 300 packages".into());
                }
                match packages.iter().find(|p| !package_name(p)) {
                    Some(bad) => Err(format!("not a package name: {bad:?}")),
                    None => Ok(()),
                }
            }
            Op::InstallDeb { name, hex } => {
                if !(plain_name(name) && name.ends_with(".deb")) {
                    return Err(format!("not a .deb file name: {name:?}"));
                }
                from_hex(hex).map(|_| ())
            }
            Op::InstallFile { path, mode, hex } => {
                if !allowed_file(path) {
                    return Err(format!("not a file the helper may write: {path}"));
                }
                let want = if PROGRAMS.contains(&path.as_str()) {
                    0o755
                } else {
                    0o644
                };
                if *mode != want {
                    return Err(format!("{path} must be mode {want:o}, not {mode:o}"));
                }
                from_hex(hex).map(|_| ())
            }
            Op::RemoveFile { path } => {
                if allowed_file(path) {
                    Ok(())
                } else {
                    Err(format!("not a file the helper may remove: {path}"))
                }
            }
            Op::Ufw {
                rule: UfwRule::AllowPort { port: 0 },
            } => Err("port 0 isn't a port".into()),
            Op::RemoveSnap { name } if !snap_name(name) => {
                Err(format!("not a snap name: {name:?}"))
            }
            Op::RemoveSnap { name }
                if name == "snapd" || name == "bare" || name.starts_with("core") =>
            {
                Err(format!("{name} is part of the system's snaps"))
            }
            // 2020 to 2100: a clock set outside that is surely a mistake.
            Op::ClockSet { unix } if !(1_577_836_800..4_102_444_800).contains(unix) => {
                Err(format!("not a time to set the clock to: {unix}"))
            }
            _ => Ok(()),
        }
    }

    /// The command as you'd type it with sudo, for dry runs ("would run: sudo apt-get …").
    pub fn shown(&self) -> String {
        let apt = "sudo apt-get";
        match self {
            Op::Ping {} => "ping".into(),
            Op::AptGet {
                action: AptAction::Update,
                ..
            } => format!("{apt} update"),
            // As the bash scripts wrote it (GitHub's checks look for this line).
            Op::AptGet {
                action: AptAction::FullUpgrade,
                ..
            } => format!("{apt} -y full-upgrade"),
            Op::AptGet { action, packages } => {
                let verb = if *action == AptAction::Install {
                    "install"
                } else {
                    "remove"
                };
                format!("{apt} {verb} -y {}", packages.join(" "))
            }
            Op::InstallDeb { name, .. } => format!("{apt} install -y ./{name}"),
            Op::InstallFile { path, mode, .. } => format!("sudo install -D -m {mode:o} {path}"),
            Op::RemoveFile { path } => format!("sudo rm -f {path}"),
            Op::Debconf { answer } => format!("sudo debconf-set-selections ({})", answer.line()),
            Op::DconfUpdate {} => "sudo dconf update".into(),
            Op::Ufw { rule } => format!("sudo ufw {}", ufw_args(*rule).join(" ")),
            Op::RemoveSnapFirefox {} => "sudo snap remove firefox".into(),
            Op::UbuntuDriversInstall {} => "sudo ubuntu-drivers install".into(),
            Op::AddI386 {} => "sudo dpkg --add-architecture i386".into(),
            Op::AddObsPpa { refresh } => {
                format!("sudo add-apt-repository {}", obs_ppa(*refresh).join(" "))
            }
            Op::ClockSync {} => "sudo chronyc -a makestep".into(),
            Op::ClockSet { unix } => format!("sudo date -s @{unix}"),
            Op::FirmwareRefresh {} => "sudo fwupdmgr refresh --force".into(),
            Op::FirmwareUpdate {} => "sudo fwupdmgr update --assume-yes --no-reboot-check".into(),
            Op::AddFlathub {} => {
                format!("sudo flatpak remote-add --if-not-exists flathub {FLATHUB}")
            }
            Op::Reboot {} => "sudo reboot".into(),
            Op::NvidiaDocker {} => {
                "sudo nvidia-ctk runtime configure --runtime=docker && sudo systemctl restart docker"
                    .into()
            }
            Op::DockerGroup {} => "sudo usermod -aG docker $USER".into(),
            Op::RemoveSnap { name } => format!("sudo snap remove {name}"),
            Op::RestartResolved {} => "sudo systemctl restart systemd-resolved".into(),
        }
    }
}

/// Where Flathub's description is.
const FLATHUB: &str = "https://dl.flathub.org/repo/flathub.flatpakrepo";

/// add-apt-repository's arguments for OBS's PPA: -n leaves the refresh to later.
fn obs_ppa(refresh: bool) -> Vec<&'static str> {
    let mut args = vec!["-y"];
    if !refresh {
        args.push("-n");
    }
    args.push("ppa:obsproject/obs-studio");
    args
}

fn ufw_args(rule: UfwRule) -> Vec<String> {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect();
    match rule {
        UfwRule::DenyIncoming => s(&["default", "deny", "incoming"]),
        UfwRule::AllowOutgoing => s(&["default", "allow", "outgoing"]),
        UfwRule::AllowPort { port } => vec![
            "allow".into(),
            port.to_string(),
            "comment".into(),
            "qBittorrent".into(),
        ],
        UfwRule::Enable => s(&["--force", "enable"]),
    }
}

/// One thing the helper does for an op.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Waits while another program uses apt (up to 15 minutes).
    WaitForApt,
    /// Runs a program (from the system's own folders), with these settings and input.
    Run {
        program: &'static str,
        args: Vec<String>,
        env: Vec<(&'static str, &'static str)>,
        input: Option<String>,
    },
    /// Writes a file, made with its folders by root, then given its mode.
    Write {
        path: PathBuf,
        mode: u32,
        bytes: Vec<u8>,
    },
    /// Removes a file, if it's there.
    Remove { path: PathBuf },
    /// Waits a few seconds (for the clock service).
    Sleep { secs: u64 },
}

/// The settings apt runs with: never asks, keeps config files you changed, and waits up to
/// 5 minutes if something else starts using apt in between.
const APT_OPTIONS: &[&str] = &[
    "-o",
    "DPkg::Lock::Timeout=300",
    "-o",
    "Dpkg::Options::=--force-confdef",
    "-o",
    "Dpkg::Options::=--force-confold",
];

fn run(program: &'static str, args: &[&str]) -> Action {
    Action::Run {
        program,
        args: args.iter().map(|a| a.to_string()).collect(),
        env: Vec::new(),
        input: None,
    }
}

fn apt(args: Vec<String>) -> Vec<Action> {
    let mut all: Vec<String> = APT_OPTIONS.iter().map(|o| o.to_string()).collect();
    all.extend(args);
    vec![
        Action::WaitForApt,
        Action::Run {
            program: "apt-get",
            args: all,
            env: vec![("DEBIAN_FRONTEND", "noninteractive")],
            input: None,
        },
    ]
}

/// What the helper does for a (checked) op, in order. `scratch`: a folder of the helper's
/// own, for a .deb to install. `has_chrony`: whether the clock is kept by chrony (Ubuntu
/// 25.10 and later), else systemd-timesyncd.
/// The user who started the helper, by login name, from pkexec's PKEXEC_UID or sudo's
/// SUDO_UID (each set by that program, not by you) and /etc/passwd. None for root, or when
/// neither says.
pub fn caller(pkexec_uid: Option<&str>, sudo_uid: Option<&str>, passwd: &str) -> Option<String> {
    let uid: u32 = pkexec_uid.or(sudo_uid)?.trim().parse().ok()?;
    if uid == 0 {
        return None;
    }
    passwd.lines().find_map(|l| {
        let f: Vec<&str> = l.split(':').collect();
        (f.len() >= 3 && f[2].parse() == Ok(uid) && user_name(f[0])).then(|| f[0].to_owned())
    })
}

/// A login name, as Ubuntu and GNOME let you make one: a letter or _, then letters, digits,
/// _, - and dots.
fn user_name(name: &str) -> bool {
    let mut c = name.chars();
    c.next()
        .is_some_and(|f| f.is_ascii_alphabetic() || f == '_')
        && name.len() <= 32
        && c.all(|ch| ch.is_ascii_alphanumeric() || "_-.".contains(ch))
}

/// What the helper does for a request: `caller` is the user who started it ([`caller`]).
pub fn plan(
    op: &Op,
    scratch: &Path,
    has_chrony: bool,
    caller: Option<&str>,
) -> Result<Vec<Action>, String> {
    op.check()?;
    Ok(match op {
        Op::Ping {} => Vec::new(),
        Op::AptGet { action, packages } => {
            let mut args = vec![
                match action {
                    AptAction::Update => "update",
                    AptAction::FullUpgrade => "full-upgrade",
                    AptAction::Install => "install",
                    AptAction::Remove => "remove",
                }
                .to_string(),
            ];
            if *action == AptAction::FullUpgrade {
                args.push("-y".into());
            } else if *action != AptAction::Update {
                args.push("-y".into());
                // "--": nothing after it is taken as an option (the names are checked too).
                args.push("--".into());
                args.extend(packages.iter().cloned());
            }
            apt(args)
        }
        Op::InstallDeb { name, hex } => {
            let path = scratch.join(name);
            let mut actions = vec![Action::Write {
                path: path.clone(),
                mode: 0o644,
                bytes: from_hex(hex)?,
            }];
            actions.extend(apt(vec![
                "install".into(),
                "-y".into(),
                path.to_string_lossy().into_owned(),
            ]));
            actions.push(Action::Remove { path });
            actions
        }
        Op::InstallFile { path, mode, hex } => vec![Action::Write {
            path: path.into(),
            mode: *mode,
            bytes: from_hex(hex)?,
        }],
        Op::RemoveFile { path } => vec![Action::Remove { path: path.into() }],
        Op::Debconf { answer } => vec![Action::Run {
            program: "debconf-set-selections",
            args: Vec::new(),
            env: Vec::new(),
            input: Some(format!("{}\n", answer.line())),
        }],
        Op::DconfUpdate {} => vec![run("dconf", &["update"])],
        Op::Ufw { rule } => vec![Action::Run {
            program: "ufw",
            args: ufw_args(*rule),
            env: Vec::new(),
            input: None,
        }],
        Op::RemoveSnapFirefox {} => vec![run("snap", &["remove", "firefox"])],
        Op::UbuntuDriversInstall {} => {
            vec![Action::WaitForApt, run("ubuntu-drivers", &["install"])]
        }
        Op::AddI386 {} => vec![run("dpkg", &["--add-architecture", "i386"])],
        Op::AddObsPpa { refresh } => vec![
            Action::WaitForApt,
            run("add-apt-repository", &obs_ppa(*refresh)),
        ],
        // chrony: "makestep" jumps straight to the right time instead of slowly adjusting.
        Op::ClockSync {} if has_chrony => vec![
            run("chronyc", &["-a", "burst", "4/4"]),
            Action::Sleep { secs: 5 },
            run("chronyc", &["-a", "makestep"]),
        ],
        Op::ClockSync {} => vec![run("systemctl", &["restart", "systemd-timesyncd"])],
        Op::ClockSet { unix } => vec![run("date", &["-s", &format!("@{unix}")])],
        Op::FirmwareRefresh {} => vec![run("fwupdmgr", &["refresh", "--force"])],
        // fwupdmgr's exit code 2 means "nothing to update": that's done too.
        Op::FirmwareUpdate {} => vec![run(
            "sh",
            &[
                "-c",
                "fwupdmgr update --assume-yes --no-reboot-check; c=$?; [ \"$c\" = 2 ] && exit 0; exit \"$c\"",
            ],
        )],
        Op::AddFlathub {} => vec![run(
            "flatpak",
            &["remote-add", "--if-not-exists", "flathub", FLATHUB],
        )],
        Op::Reboot {} => vec![Action::WaitForApt, run("reboot", &[])],
        Op::NvidiaDocker {} => vec![
            run("nvidia-ctk", &["runtime", "configure", "--runtime=docker"]),
            run("systemctl", &["restart", "docker"]),
        ],
        Op::RemoveSnap { name } => vec![run("snap", &["remove", name])],
        Op::RestartResolved {} => vec![run("systemctl", &["restart", "systemd-resolved"])],
        Op::DockerGroup {} => match caller {
            Some(user) if user_name(user) => vec![run("usermod", &["-aG", "docker", user])],
            _ => return Err(
                "no user to add to the docker group: the helper wasn't started by pkexec or sudo"
                    .into(),
            ),
        },
    })
}

/// Bytes as hex, for files sent in a request (JSON has no bytes).
pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// [`to_hex`]'s bytes back: hex digits only, two to a byte (u8::from_str_radix alone would
/// take "+f" too).
pub fn from_hex(hex: &str) -> Result<Vec<u8>, String> {
    if !hex.len().is_multiple_of(2) {
        return Err("hex of odd length".into());
    }
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("not hex".into());
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| {
            hex.get(i..i + 2)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
                .ok_or_else(|| "not hex".to_string())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn install(packages: &[&str]) -> Op {
        Op::AptGet {
            action: AptAction::Install,
            packages: packages.iter().map(|p| p.to_string()).collect(),
        }
    }

    #[test]
    fn package_names() {
        for good in [
            "code",
            "google-chrome-stable",
            "libnvidia-gl-595:i386",
            "g++",
            "fonts-roboto",
            "7zip",
        ] {
            assert!(package_name(good), "{good}");
        }
        for bad in [
            "",
            "a",
            "-o",
            "--allow-unauthenticated",
            "Code",
            "x y",
            "a;b",
            "../x",
            "x:",
            "x:I386",
            "x/y",
            "nvidia-*",
        ] {
            assert!(!package_name(bad), "{bad}");
        }
    }

    mod invariants {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #![proptest_config(ProptestConfig { cases: 512, failure_persistence: None, ..ProptestConfig::default() })]
            /// Invariant: a file's bytes go to the helper and come back as they were, and
            /// only to_hex's own text is taken as hex. Counterexample (before): "+f" was read
            /// as the byte 15.
            #[test]
            fn hex_reads_back_and_only_hex_is_read(bytes in proptest::collection::vec(any::<u8>(), 0..64), text in "[0-9a-fA-F+ -]{0,8}") {
                prop_assert_eq!(from_hex(&to_hex(&bytes)), Ok(bytes));
                if let Ok(b) = from_hex(&text) {
                    prop_assert_eq!(to_hex(&b), text.to_lowercase());
                }
            }

            /// Invariant: a package name the helper accepts is a Debian package name (and an
            /// architecture), so never an option for apt-get and never anything else.
            #[test]
            fn package_names_are_debians(name in "[a-zA-Z0-9+.:_ -]{0,12}") {
                let debian = regex::Regex::new(r"^[a-z0-9][a-z0-9+.-]+(:[a-z0-9]+)?$").unwrap();
                prop_assert_eq!(package_name(&name), debian.is_match(&name));
            }

            /// Invariant: the helper writes or removes only the files it names, or a plain
            /// name directly in apt's sources or keys folder, never a path that climbs out of
            /// them or goes into a folder inside them.
            #[test]
            fn files_stay_where_they_belong(
                dir in prop_oneof![
                    Just("/etc/apt/sources.list.d/"), Just("/usr/share/keyrings/"),
                    Just("/etc/apt/"), Just("/etc/cron.weekly/"), Just("/"),
                ],
                parts in proptest::collection::vec(prop_oneof![
                    Just("..".to_owned()), Just(".".to_owned()), Just(String::new()),
                    Just("sources.list.d".to_owned()), Just("system-update".to_owned()),
                    "[a-z._-]{1,6}(\\.list|\\.sources|\\.gpg|\\.asc)?",
                ], 1..4),
            ) {
                let path = format!("{dir}{}", parts.join("/"));
                if !allowed_file(&path) {
                    return Ok(());
                }
                if ALLOWED_FILES.contains(&path.as_str()) {
                    return Ok(());
                }
                let (dir, name) = path.rsplit_once('/').unwrap();
                prop_assert!(dir == "/etc/apt/sources.list.d" || dir == "/usr/share/keyrings", "{}", path);
                prop_assert!(!name.starts_with('.') && !name.is_empty(), "{}", path);
                prop_assert!(!path.contains("/../") && !path.contains("/./") && !path.contains("//"), "{}", path);
            }
        }
    }

    #[test]
    fn only_these_files() {
        for good in [
            "/etc/apt/sources.list.d/vscode.sources",
            "/etc/apt/sources.list.d/claude-desktop.list",
            "/usr/share/keyrings/microsoft.gpg",
            "/usr/share/keyrings/claude-code.asc",
            "/etc/cron.weekly/system-update",
            "/etc/dconf/db/gdm.d/90-dotfiles",
        ] {
            assert!(allowed_file(good), "{good}");
        }
        for bad in [
            "/etc/passwd",
            "/etc/sudoers.d/x.list",
            "/etc/apt/sources.list.d/../../sudoers.list",
            "/etc/apt/sources.list.d/sub/x.list",
            "/etc/apt/sources.list.d/.hidden.list",
            "/etc/apt/sources.list.d/x.conf",
            "/usr/share/keyrings/x.list",
            "/etc/apt/sources.list",
            "/etc/cron.weekly/other",
            "etc/cron.weekly/system-update",
        ] {
            assert!(!allowed_file(bad), "{bad}");
        }
    }

    #[test]
    fn checks_refuse_what_isnt_allowed() {
        assert!(install(&["code", "vlc"]).check().is_ok());
        assert!(install(&[]).check().is_err());
        assert!(
            install(&["code", "-o", "APT::Get::AllowUnauthenticated=1"])
                .check()
                .is_err()
        );
        let update_with = Op::AptGet {
            action: AptAction::Update,
            packages: vec!["x1".into()],
        };
        assert!(update_with.check().is_err());
        let file = |path: &str, mode: u32| Op::InstallFile {
            path: path.into(),
            mode,
            hex: to_hex(b"x"),
        };
        assert!(
            file("/etc/cron.weekly/system-update", 0o755)
                .check()
                .is_ok()
        );
        assert!(
            file("/etc/cron.weekly/system-update", 0o644)
                .check()
                .is_err()
        );
        assert!(file("/usr/share/keyrings/k.gpg", 0o755).check().is_err());
        assert!(file("/usr/share/keyrings/k.gpg", 0o4755).check().is_err());
        assert!(file("/etc/shadow", 0o644).check().is_err());
        let bad_hex = Op::InstallFile {
            path: "/usr/share/keyrings/k.gpg".into(),
            mode: 0o644,
            hex: "zz".into(),
        };
        assert!(bad_hex.check().is_err());
        let deb = |name: &str| Op::InstallDeb {
            name: name.into(),
            hex: to_hex(b"!<arch>"),
        };
        assert!(deb("protonvpn-stable-release.deb").check().is_ok());
        assert!(deb("../x.deb").check().is_err());
        assert!(deb("x.sh").check().is_err());
        assert!(
            Op::Ufw {
                rule: UfwRule::AllowPort { port: 0 }
            }
            .check()
            .is_err()
        );
        assert!(Op::ClockSet { unix: 0 }.check().is_err());
        assert!(
            Op::ClockSet {
                unix: 1_796_300_000
            }
            .check()
            .is_ok()
        );
    }

    #[test]
    fn unknown_answers_and_rules_are_refused_on_the_wire() {
        let parse = |s: &str| serde_json::from_str::<Op>(s);
        assert!(parse(r#"{"op":"debconf","answer":"vscode_repo"}"#).is_ok());
        assert!(parse(r#"{"op":"debconf","answer":"anything else"}"#).is_err());
        assert!(parse(r#"{"op":"ufw","rule":{"allow_port":{"port":6881}}}"#).is_ok());
        assert!(parse(r#"{"op":"ufw","rule":"reset"}"#).is_err());
        assert!(parse(r#"{"op":"apt_get","action":"purge","packages":["x1"]}"#).is_err());
        assert!(
            parse(r#"{"op":"apt_get","action":"install","packages":["x1"],"options":["-o"]}"#)
                .is_err()
        );
    }

    /// One of each op. The match makes a new variant a compile error here until it has an
    /// arm, and the arm's number must then be in `every_op` (checked below).
    fn every_op() -> Vec<Op> {
        vec![
            Op::Ping {},
            install(&["x1"]),
            Op::InstallDeb {
                name: "x".into(),
                hex: "00".into(),
            },
            Op::InstallFile {
                path: ALLOWED_FILES[0].into(),
                mode: 0o644,
                hex: "00".into(),
            },
            Op::RemoveFile {
                path: ALLOWED_FILES[0].into(),
            },
            Op::Debconf {
                answer: DebconfAnswer::VscodeRepo,
            },
            Op::DconfUpdate {},
            Op::Ufw {
                rule: UfwRule::Enable,
            },
            Op::RemoveSnapFirefox {},
            Op::UbuntuDriversInstall {},
            Op::AddI386 {},
            Op::AddObsPpa { refresh: false },
            Op::ClockSync {},
            Op::ClockSet { unix: 0 },
            Op::FirmwareRefresh {},
            Op::FirmwareUpdate {},
            Op::AddFlathub {},
            Op::Reboot {},
            Op::NvidiaDocker {},
            Op::DockerGroup {},
            Op::RemoveSnap {
                name: "docker".into(),
            },
            Op::RestartResolved {},
        ]
    }
    fn variant_number(op: &Op) -> usize {
        match op {
            Op::Ping {} => 0,
            Op::AptGet { .. } => 1,
            Op::InstallDeb { .. } => 2,
            Op::InstallFile { .. } => 3,
            Op::RemoveFile { .. } => 4,
            Op::Debconf { .. } => 5,
            Op::DconfUpdate {} => 6,
            Op::Ufw { .. } => 7,
            Op::RemoveSnapFirefox {} => 8,
            Op::UbuntuDriversInstall {} => 9,
            Op::AddI386 {} => 10,
            Op::AddObsPpa { .. } => 11,
            Op::ClockSync {} => 12,
            Op::ClockSet { .. } => 13,
            Op::FirmwareRefresh {} => 14,
            Op::FirmwareUpdate {} => 15,
            Op::AddFlathub {} => 16,
            Op::Reboot {} => 17,
            Op::NvidiaDocker {} => 18,
            Op::DockerGroup {} => 19,
            Op::RemoveSnap { .. } => 20,
            Op::RestartResolved {} => 21,
        }
    }

    /// Why every variant is a struct (`Ping {}`, never `Ping`): serde ignores unknown fields
    /// on a unit variant, deny_unknown_fields or not. A unit variant fails here.
    #[test]
    fn every_op_refuses_a_field_it_does_not_know() {
        let ops = every_op();
        let mut numbers: Vec<usize> = ops.iter().map(variant_number).collect();
        numbers.sort_unstable();
        let last = numbers.last().copied().unwrap_or_default();
        assert_eq!(
            numbers,
            (0..=last).collect::<Vec<_>>(),
            "every_op lacks a variant"
        );
        for op in ops {
            let mut wire = serde_json::to_value(&op).unwrap();
            assert_eq!(serde_json::from_value::<Op>(wire.clone()).unwrap(), op);
            wire.as_object_mut()
                .expect("an op is a JSON object")
                .insert("unknown_field".into(), true.into());
            assert!(
                serde_json::from_value::<Op>(wire.clone()).is_err(),
                "accepted an unknown field: {wire}"
            );
        }
    }

    mod unknown_fields {
        use super::*;
        use proptest::prelude::*;
        use serde_json::Value;

        /// Every op, and every firewall rule (the one part of an op that's an object of
        /// its own).
        fn ops() -> Vec<Op> {
            let mut ops = every_op();
            for rule in [
                UfwRule::DenyIncoming,
                UfwRule::AllowOutgoing,
                UfwRule::AllowPort { port: 6881 },
            ] {
                ops.push(Op::Ufw { rule });
            }
            ops
        }

        /// The JSON objects in a value, by path (each key or index on the way).
        fn objects(v: &Value, path: Vec<String>, out: &mut Vec<Vec<String>>) {
            match v {
                Value::Object(o) => {
                    out.push(path.clone());
                    for (k, x) in o {
                        let mut p = path.clone();
                        p.push(k.clone());
                        objects(x, p, out);
                    }
                }
                Value::Array(a) => {
                    for (i, x) in a.iter().enumerate() {
                        let mut p = path.clone();
                        p.push(i.to_string());
                        objects(x, p, out);
                    }
                }
                _ => {}
            }
        }

        fn at<'a>(v: &'a mut Value, path: &[String]) -> &'a mut Value {
            path.iter().fold(v, |v, k| match v {
                Value::Array(a) => &mut a[k.parse::<usize>().unwrap()],
                _ => &mut v[k.as_str()],
            })
        }

        proptest! {
            #![proptest_config(ProptestConfig { cases: 512, failure_persistence: None, ..ProptestConfig::default() })]
            /// The helper refuses a request with a field it doesn't know, wherever in the
            /// request it is (not only at the top: in a firewall rule too), and reads every
            /// op it's sent back as the same op.
            #[test]
            fn a_field_it_doesnt_know_is_refused_anywhere(
                which in any::<proptest::sample::Index>(),
                place in any::<proptest::sample::Index>(),
                name in "[a-z_]{1,12}",
                value in prop_oneof![Just(Value::Null), Just(Value::Bool(true)), Just(Value::from(1)), Just(Value::from("x"))],
            ) {
                let ops = ops();
                let op = which.get(&ops);
                let wire = serde_json::to_value(op).unwrap();
                prop_assert_eq!(&serde_json::from_value::<Op>(wire.clone()).unwrap(), op);
                let mut places = Vec::new();
                objects(&wire, Vec::new(), &mut places);
                let path = place.get(&places);
                let mut bad = wire.clone();
                let object = at(&mut bad, path).as_object_mut().unwrap();
                prop_assume!(!object.contains_key(&name));
                object.insert(name, value);
                prop_assert!(serde_json::from_value::<Op>(bad.clone()).is_err(), "accepted: {}", bad);
            }
        }
    }

    #[test]
    fn apt_waits_for_other_updates_never_asks_and_ends_options() {
        let actions = plan(&install(&["code"]), Path::new("/s"), false, None).unwrap();
        assert_eq!(actions[0], Action::WaitForApt);
        let Action::Run {
            program, args, env, ..
        } = &actions[1]
        else {
            panic!("{actions:?}")
        };
        assert_eq!(*program, "apt-get");
        assert_eq!(env, &[("DEBIAN_FRONTEND", "noninteractive")]);
        assert_eq!(
            args.join(" "),
            "-o DPkg::Lock::Timeout=300 -o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold install -y -- code"
        );
    }

    #[test]
    fn a_deb_is_written_to_the_helpers_own_folder_installed_then_removed() {
        let op = Op::InstallDeb {
            name: "p.deb".into(),
            hex: to_hex(b"deb"),
        };
        let actions = plan(&op, Path::new("/run/dot-helper"), false, None).unwrap();
        assert_eq!(
            actions[0],
            Action::Write {
                path: "/run/dot-helper/p.deb".into(),
                mode: 0o644,
                bytes: b"deb".to_vec()
            }
        );
        assert!(
            matches!(&actions[2], Action::Run { args, .. } if args.last().unwrap() == "/run/dot-helper/p.deb")
        );
        assert_eq!(
            actions[3],
            Action::Remove {
                path: "/run/dot-helper/p.deb".into()
            }
        );
    }

    #[test]
    fn a_refused_op_has_no_plan() {
        assert!(
            plan(
                &Op::RemoveFile {
                    path: "/etc/passwd".into()
                },
                Path::new("/s"),
                false,
                None
            )
            .is_err()
        );
    }

    #[test]
    fn full_upgrade_takes_no_packages_and_never_asks() {
        let up = Op::AptGet {
            action: AptAction::FullUpgrade,
            packages: vec![],
        };
        assert_eq!(up.shown(), "sudo apt-get -y full-upgrade");
        let Action::Run { args, .. } = &plan(&up, Path::new("/s"), false, None).unwrap()[1] else {
            panic!()
        };
        assert_eq!(&args[args.len() - 2..], ["full-upgrade", "-y"]);
        let with = Op::AptGet {
            action: AptAction::FullUpgrade,
            packages: vec!["code".into()],
        };
        assert!(with.check().is_err());
    }

    #[test]
    fn obs_ppa_refreshes_only_when_asked() {
        assert_eq!(
            Op::AddObsPpa { refresh: false }.shown(),
            "sudo add-apt-repository -y -n ppa:obsproject/obs-studio"
        );
        assert_eq!(
            Op::AddObsPpa { refresh: true }.shown(),
            "sudo add-apt-repository -y ppa:obsproject/obs-studio"
        );
    }

    #[test]
    fn firmware_flathub_and_restart() {
        assert_eq!(
            Op::AddFlathub {}.shown(),
            "sudo flatpak remote-add --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo"
        );
        let reboot = plan(&Op::Reboot {}, Path::new("/s"), false, None).unwrap();
        assert_eq!(reboot[0], Action::WaitForApt); // apt refuses a restart while it installs
        // "Nothing to update" (exit code 2) is done, not failed.
        let fw = plan(&Op::FirmwareUpdate {}, Path::new("/s"), false, None).unwrap();
        let Action::Run { program, args, .. } = &fw[0] else {
            panic!()
        };
        assert_eq!(*program, "sh");
        assert!(args[1].contains("[ \"$c\" = 2 ] && exit 0"));
    }

    /// Docker on the NVIDIA card: NVIDIA's own tool writes Docker's settings, then Docker
    /// restarts to read them, and nothing else.
    #[test]
    fn docker_gets_the_nvidia_runtime() {
        let p = plan(&Op::NvidiaDocker {}, Path::new("/s"), false, None).unwrap();
        let runs: Vec<(&str, Vec<String>)> = p
            .iter()
            .map(|a| match a {
                Action::Run { program, args, .. } => (*program, args.clone()),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            runs,
            [
                (
                    "nvidia-ctk",
                    vec![
                        "runtime".into(),
                        "configure".into(),
                        "--runtime=docker".into()
                    ]
                ),
                ("systemctl", vec!["restart".into(), "docker".into()])
            ]
        );
        assert!(
            Op::NvidiaDocker {}
                .shown()
                .starts_with("sudo nvidia-ctk runtime configure")
        );
    }

    /// Only the user who started the helper joins the docker group, as pkexec or sudo name
    /// them, never root, and nobody when neither says.
    #[test]
    fn the_docker_group_takes_only_the_caller() {
        let users = "root:x:0:0:root:/root:/bin/bash\nazuretc:x:1000:1000::/home/azuretc:/bin/bash\nbad:x:1001:1001::/:/bin/sh\n";
        assert_eq!(
            caller(Some("1000"), None, users).as_deref(),
            Some("azuretc")
        );
        assert_eq!(
            caller(None, Some("1000"), users).as_deref(),
            Some("azuretc")
        );
        assert_eq!(
            caller(Some("1000"), Some("1001"), users).as_deref(),
            Some("azuretc")
        );
        let others = "Jo.Smith:x:1002:1002::/:/bin/sh\n-rm:x:1003:1003::/:/bin/sh\n";
        assert_eq!(
            caller(Some("1002"), None, others).as_deref(),
            Some("Jo.Smith")
        );
        assert_eq!(caller(Some("1003"), None, others), None);
        assert_eq!(caller(Some("0"), None, users), None);
        assert_eq!(caller(None, None, users), None);
        assert_eq!(caller(Some("4242"), None, users), None);
        assert_eq!(caller(Some("-1"), None, users), None);
        let p = plan(&Op::DockerGroup {}, Path::new("/s"), false, Some("azuretc")).unwrap();
        let Action::Run { program, args, .. } = &p[0] else {
            panic!()
        };
        assert_eq!(
            (*program, args.join(" ")),
            ("usermod", "-aG docker azuretc".into())
        );
        assert!(plan(&Op::DockerGroup {}, Path::new("/s"), false, None).is_err());
        assert!(plan(&Op::DockerGroup {}, Path::new("/s"), false, Some("-o")).is_err());
        // The request names nobody: a user in it is refused.
        assert!(serde_json::from_str::<Op>(r#"{"op":"docker_group","user":"eve"}"#).is_err());
    }

    /// A snap you installed can go, never snapd or a base or core snap, and never something
    /// that isn't a snap's name.
    #[test]
    fn which_snaps_can_be_removed() {
        let ok = Op::RemoveSnap {
            name: "docker".into(),
        };
        assert!(ok.check().is_ok());
        assert_eq!(ok.shown(), "sudo snap remove docker");
        for bad in [
            "snapd", "core22", "bare", "--purge", "-x", "a", "Docker", "a b", "x--y", "",
        ] {
            assert!(
                Op::RemoveSnap { name: bad.into() }.check().is_err(),
                "{bad} was allowed"
            );
        }
    }

    #[test]
    fn dry_runs_show_sudo_commands() {
        assert_eq!(
            install(&["code", "vlc"]).shown(),
            "sudo apt-get install -y code vlc"
        );
        assert_eq!(
            Op::Ufw {
                rule: UfwRule::AllowPort { port: 6881 }
            }
            .shown(),
            "sudo ufw allow 6881 comment qBittorrent"
        );
    }

    #[test]
    fn hex_both_ways() {
        let bytes = [0u8, 1, 0x7f, 0xff];
        assert_eq!(from_hex(&to_hex(&bytes)).unwrap(), bytes);
        assert!(from_hex("abc").is_err());
    }
}
