//! dot-helper: the dot app's root helper. The .deb installs it as
//! /usr/libexec/dotfiles/dot-helper, and the app starts it with
//! `pkexec /usr/libexec/dotfiles/dot-helper --serve`. It reads requests on stdin until that
//! closes (see the dot-privileged crate for what it accepts).

use std::io;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args != ["--serve"] {
        eprintln!("usage: dot-helper --serve");
        eprintln!("The dot app starts this through pkexec, and sends it requests on stdin.");
        return ExitCode::from(2);
    }
    match dot_privileged::serve(io::stdin().lock(), io::stdout().lock(), effective_uid()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("dot-helper: {err}");
            ExitCode::FAILURE
        }
    }
}

/// The user this runs as (0 under pkexec), from /proc/self/status, so it needs no libc
/// calls. u32::MAX if that can't be read.
fn effective_uid() -> u32 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            // "Uid:	<real>	<effective>	<saved>	<filesystem>"
            let line = status.lines().find(|l| l.starts_with("Uid:"))?;
            line.split_whitespace().nth(2)?.parse().ok()
        })
        .unwrap_or(u32::MAX)
}
