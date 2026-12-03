//! What the dot app may ask its root helper (`dot-helper`) to do, and how they talk.
//!
//! The app starts `pkexec /usr/libexec/dotfiles/dot-helper --serve` once, the first time a
//! step needs root, so GNOME asks for the password once per run. They then talk in lines
//! of JSON: the app writes one [`Op`] per line on the helper's stdin, and the helper
//! answers with [`Event`]s on its stdout, the last of them a final one ([`Event::is_final`]).
//! The helper stops when its stdin closes, that is when the app quits.
//!
//! [`Op`] is a closed list, and there is no "run this command": the helper only does what is
//! written here, and checks every name and path it is given before it does it. That limits
//! what a bug can do as root. (It doesn't stop a program already running as you: adding an
//! apt source is as good as root anyway, the same as sudo's few minutes without a password.)
//! For now the list is only [`Op::Ping`]; the rest come with the commands that need them.

use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

/// Where the .deb installs the helper. It must be owned by root and live outside your home
/// folder, so nothing running as you can swap it, and the polkit policy names this path.
pub const HELPER_PATH: &str = "/usr/libexec/dotfiles/dot-helper";

/// The longest request line the helper reads (1 MiB: room for a file to install).
pub const MAX_REQUEST: usize = 1 << 20;

/// One thing the helper can do as root. Every variant is a struct, even one without
/// fields (`Ping {}`): serde ignores unknown fields on a unit variant, deny_unknown_fields
/// or not, and the helper must refuse a request with a field it doesn't know.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Op {
    /// Answers with [`Event::Pong`]: the helper is running, and as which user.
    Ping {},
}

/// What the helper sends back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    /// The answer to [`Op::Ping`]: the helper's version and user ID (0 for root).
    Pong { version: String, uid: u32 },
    /// One line of a command's output.
    Output { line: String },
    /// Final: the request finished, with this exit code (0 when it worked).
    Exit { code: i32 },
    /// Final: the helper didn't do the request, and why.
    Refused { reason: String },
}

impl Event {
    /// Is this the last event of a request?
    pub fn is_final(&self) -> bool {
        matches!(self, Event::Exit { .. } | Event::Refused { .. })
    }
}

/// The helper's side: reads requests from `input` until it closes, does each one, and
/// writes what happened to `output`. `uid` is the helper's own user ID, for [`Op::Ping`].
/// Requests it can't read are refused, and it carries on with the next line. Only a line
/// longer than [`MAX_REQUEST`] stops it, since the rest of that line can't be trusted.
pub fn serve<R: BufRead, W: Write>(mut input: R, mut output: W, uid: u32) -> io::Result<()> {
    let mut line = Vec::new();
    loop {
        line.clear();
        let read = (&mut input)
            .take(MAX_REQUEST as u64 + 1)
            .read_until(b'\n', &mut line)?;
        if read == 0 {
            return Ok(());
        }
        if line.len() > MAX_REQUEST {
            let reason = format!("request longer than {MAX_REQUEST} bytes");
            return send(&mut output, &Event::Refused { reason });
        }
        let request = line.trim_ascii();
        if request.is_empty() {
            continue;
        }
        match serde_json::from_slice::<Op>(request) {
            Ok(op) => run(&op, uid, &mut |event| send(&mut output, &event))?,
            Err(err) => {
                let reason = format!("not a request this helper knows: {err}");
                send(&mut output, &Event::Refused { reason })?;
            }
        }
    }
}

/// Does one request, sending each event to `emit`; the last one is always final.
fn run(op: &Op, uid: u32, emit: &mut dyn FnMut(Event) -> io::Result<()>) -> io::Result<()> {
    match op {
        Op::Ping {} => {
            emit(Event::Pong {
                version: env!("CARGO_PKG_VERSION").to_owned(),
                uid,
            })?;
            emit(Event::Exit { code: 0 })
        }
    }
}

fn send<W: Write>(output: &mut W, event: &Event) -> io::Result<()> {
    serde_json::to_writer(&mut *output, event)?;
    output.write_all(b"\n")?;
    output.flush()
}

/// The app's side: a running helper to send requests to.
pub struct Client {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
}

impl Client {
    /// Starts the helper with `command` (for example `pkexec HELPER_PATH --serve`). Its
    /// stdin and stdout are for the requests; its stderr goes where the app's goes.
    pub fn spawn(mut command: Command) -> io::Result<Self> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let stdin = child.stdin.take();
        let stdout = BufReader::new(child.stdout.take().expect("stdout is piped"));
        Ok(Self {
            child,
            stdin,
            stdout,
        })
    }

    /// Sends one request, passes each event before the last to `on_event`, and returns the
    /// last (final) one. An error if the helper stops first, for example when the password
    /// dialog was cancelled (pkexec then exits without starting it).
    pub fn request(&mut self, op: &Op, mut on_event: impl FnMut(&Event)) -> io::Result<Event> {
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| io::Error::other("the helper's input is closed"))?;
        serde_json::to_writer(&mut *stdin, op)?;
        stdin.write_all(b"\n")?;
        stdin.flush()?;
        let mut line = String::new();
        loop {
            line.clear();
            if self.stdout.read_line(&mut line)? == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "the helper stopped before it answered",
                ));
            }
            let event: Event = serde_json::from_str(line.trim_end())
                .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
            if event.is_final() {
                return Ok(event);
            }
            on_event(&event);
        }
    }
}

impl Drop for Client {
    /// Closes the helper's input, so it stops, and waits for it.
    fn drop(&mut self) {
        drop(self.stdin.take());
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the helper's side on `input`, and returns the events it wrote.
    fn serve_str(input: &str) -> Vec<Event> {
        let mut out = Vec::new();
        serve(input.as_bytes(), &mut out, 1000).unwrap();
        String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    fn refused(events: &[Event]) -> bool {
        matches!(events, [Event::Refused { .. }])
    }

    #[test]
    fn ping_answers_with_version_and_uid_then_exit() {
        assert_eq!(
            serve_str("{\"op\":\"ping\"}\n"),
            vec![
                Event::Pong {
                    version: env!("CARGO_PKG_VERSION").into(),
                    uid: 1000
                },
                Event::Exit { code: 0 },
            ]
        );
    }

    #[test]
    fn the_wire_format_stays_the_same() {
        // The app and an installed helper can come from different builds, so the names
        // on the wire are fixed: snake_case, tagged with "op" and "event".
        assert_eq!(
            serde_json::to_string(&Op::Ping {}).unwrap(),
            r#"{"op":"ping"}"#
        );
        assert_eq!(
            serde_json::to_string(&Event::Exit { code: 3 }).unwrap(),
            r#"{"event":"exit","code":3}"#
        );
    }

    #[test]
    fn unknown_ops_extra_fields_and_junk_are_refused() {
        assert!(refused(&serve_str(r#"{"op":"run","cmd":"rm -rf /"}"#)));
        assert!(refused(&serve_str(r#"{"op":"ping","as":"root"}"#)));
        assert!(refused(&serve_str("ping")));
    }

    #[test]
    fn carries_on_after_a_refused_request_and_skips_blank_lines() {
        let events = serve_str("junk\n\n   \n{\"op\":\"ping\"}\n");
        assert_eq!(events.len(), 3);
        assert!(matches!(events[0], Event::Refused { .. }));
        assert!(matches!(events[1], Event::Pong { .. }));
    }

    #[test]
    fn a_last_line_without_a_newline_still_counts() {
        assert_eq!(serve_str(r#"{"op":"ping"}"#).len(), 2);
    }

    #[test]
    fn stops_at_a_request_that_is_too_long() {
        let long = format!("{}\n{{\"op\":\"ping\"}}\n", "x".repeat(MAX_REQUEST + 10));
        assert!(refused(&serve_str(&long)));
    }

    #[test]
    fn only_exit_and_refused_are_final() {
        assert!(Event::Exit { code: 0 }.is_final());
        assert!(Event::Refused { reason: "x".into() }.is_final());
        assert!(!Event::Output { line: "x".into() }.is_final());
        assert!(
            !Event::Pong {
                version: "x".into(),
                uid: 0
            }
            .is_final()
        );
    }
}
