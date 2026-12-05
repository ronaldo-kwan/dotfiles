//! What every test that runs the app shares. The guard test (`safe_env.rs`) fails if a
//! test starts the app any other way.

use std::process::Command;

/// The app, unable to touch this computer's desktop whatever a command does: settings in a
/// store of their own, no session bus (so no dconf or GNOME Shell either), and no screen (so
/// `dot` with no arguments doesn't open a window). Once a test ran the real `dot check
/// --fix` without these and pointed the wallpaper at a temporary file.
pub fn dot() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_dot"));
    command
        .env("GSETTINGS_BACKEND", "memory")
        .env_remove("DBUS_SESSION_BUS_ADDRESS")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("DISPLAY");
    command
}
