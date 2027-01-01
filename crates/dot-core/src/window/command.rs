//! The kinds of command the window has pages of its own for.

#[derive(Clone)]
pub enum Kind {
    Push,
    Pull,
    Install,
    /// dot apps: everything still to do, as a checklist, or, from the Apps page, just this
    /// ("app:steam", "pkg:vlc", "nvidia"), without asking.
    Apps(Option<String>),
    Upgrade,
    /// Only the apps' update sources switched back on (dot upgrade --sources-only): the
    /// Health page's button after an Ubuntu upgrade.
    Sources,
    /// The health check's fixes, asking before each (dot check --fix): Health's "Fix N…".
    Fix,
}

impl Kind {
    /// The command's name: "push", "check".
    pub fn name(&self) -> &'static str {
        match self {
            Kind::Push => "push",
            Kind::Pull => "pull",
            Kind::Install => "install",
            Kind::Apps(_) => "apps",
            Kind::Upgrade | Kind::Sources => "upgrade",
            Kind::Fix => "check",
        }
    }
}
