//! Colours in a terminal, the same as bin/lib.sh's: Catppuccin Mocha where the terminal
//! has true colour, the 8 basic colours otherwise, and none in pipes, logs, with NO_COLOR or
//! TERM=dumb.

use std::io::IsTerminal;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Style {
    pub b: &'static str,
    pub n: &'static str,
    pub acc: &'static str,
    pub ok: &'static str,
    pub err: &'static str,
    pub warn: &'static str,
    pub dim: &'static str,
}

impl Style {
    /// No colours.
    pub const PLAIN: Style = Style {
        b: "",
        n: "",
        acc: "",
        ok: "",
        err: "",
        warn: "",
        dim: "",
    };

    /// Colours for stdout, if it's a terminal that wants them.
    pub fn for_stdout() -> Style {
        let env = |k: &str| std::env::var(k).unwrap_or_default();
        Style::choose(
            std::io::stdout().is_terminal(),
            !env("NO_COLOR").is_empty(),
            &env("TERM"),
            &env("COLORTERM"),
        )
    }

    /// Which colours, from whether stdout is a terminal, NO_COLOR, TERM and COLORTERM.
    pub fn choose(tty: bool, no_color: bool, term: &str, colorterm: &str) -> Style {
        if !tty || no_color || term.is_empty() || term == "dumb" {
            return Style::PLAIN;
        }
        if colorterm.contains("truecolor") || colorterm.contains("24bit") {
            // Catppuccin Mocha: mauve, green, red, yellow, overlay
            Style {
                b: "\x1b[1m",
                n: "\x1b[0m",
                acc: "\x1b[38;2;203;166;247m",
                ok: "\x1b[38;2;166;227;161m",
                err: "\x1b[38;2;243;139;168m",
                warn: "\x1b[38;2;249;226;175m",
                dim: "\x1b[38;2;127;132;156m",
            }
        } else {
            Style {
                b: "\x1b[1m",
                n: "\x1b[0m",
                acc: "\x1b[35m",
                ok: "\x1b[32m",
                err: "\x1b[31m",
                warn: "\x1b[33m",
                dim: "\x1b[2m",
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_in_pipes_with_no_color_and_dumb_terminals() {
        assert_eq!(Style::choose(false, false, "xterm", ""), Style::PLAIN);
        assert_eq!(Style::choose(true, true, "xterm", ""), Style::PLAIN);
        assert_eq!(Style::choose(true, false, "dumb", ""), Style::PLAIN);
        assert_eq!(Style::choose(true, false, "", ""), Style::PLAIN);
    }

    #[test]
    fn true_colour_when_the_terminal_says_so() {
        assert!(
            Style::choose(true, false, "xterm", "truecolor")
                .acc
                .contains("38;2")
        );
        assert_eq!(Style::choose(true, false, "xterm", "").acc, "\x1b[35m");
    }
}
