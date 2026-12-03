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
    match dot_privileged::serve(
        io::stdin().lock(),
        io::stdout().lock(),
        dot_privileged::effective_uid(),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("dot-helper: {err}");
            ExitCode::FAILURE
        }
    }
}
