//! Reading what a program writes: for the root helper, and for the app itself.

use std::io::{BufRead, BufReader, Read};

/// A program's output, line by line, until it closes it. Whatever it writes: a character that
/// isn't UTF-8 (a package's old Latin-1 message) becomes a question mark. Stopping there instead
/// would close its output, and the next thing it wrote would kill it (apt, halfway through).
pub fn output_lines(from: impl Read) -> impl Iterator<Item = String> {
    BufReader::new(from)
        .split(b'\n')
        .map_while(Result::ok)
        .map(|l| String::from_utf8_lossy(l.strip_suffix(b"\r").unwrap_or(&l)).into_owned())
}
