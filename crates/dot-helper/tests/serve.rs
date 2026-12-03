//! The built helper, started the way the app starts it (without pkexec, so as you).

use dot_privileged::{Client, Event, Op};
use std::process::Command;

const HELPER: &str = env!("CARGO_BIN_EXE_dot-helper");

#[test]
fn answers_ping_as_the_user_it_runs_as() {
    let mut command = Command::new(HELPER);
    command.arg("--serve");
    let mut client = Client::spawn(command).unwrap();
    let mut before = Vec::new();
    let last = client
        .request(&Op::Ping {}, |e| before.push(e.clone()))
        .unwrap();
    assert_eq!(last, Event::Exit { code: 0 });
    let my_uid = std::fs::metadata("/proc/self").map(|m| {
        use std::os::unix::fs::MetadataExt;
        m.uid()
    });
    assert_eq!(
        before,
        vec![Event::Pong {
            version: env!("CARGO_PKG_VERSION").into(),
            uid: my_uid.unwrap()
        }]
    );
    // A second request on the same helper works too: it stays up until its input closes.
    assert_eq!(
        client.request(&Op::Ping {}, |_| {}).unwrap(),
        Event::Exit { code: 0 }
    );
}

#[test]
fn without_serve_it_does_nothing_and_exits_2() {
    let out = Command::new(HELPER).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
}

#[test]
fn a_helper_that_never_starts_is_an_error_not_a_hang() {
    // What the app sees when the password dialog is cancelled: pkexec exits at once.
    let client = Client::spawn(Command::new("true"));
    let err = client.unwrap().request(&Op::Ping {}, |_| {}).unwrap_err();
    assert!(
        matches!(
            err.kind(),
            std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::BrokenPipe
        ),
        "{err}"
    );
}
