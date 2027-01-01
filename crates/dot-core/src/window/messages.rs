//! What the command pages say for what a step said, as each mode shows it.

use super::mode::Mode;
use super::words;
use crate::ui::Mark;

/// A line from dot as the window says it: a capital to start, and the commands by their
/// names here.
pub fn said(text: &str, mode: Mode) -> String {
    words::sentence(&words::commands(text, mode))
}

/// The kinds of message row on a command page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Say {
    Done,
    Warn,
    Error,
    Hint,
}

/// The text a page shows for what a step said, and whether the full text must also go to
/// the Details log (when Plain shows a short line instead because it isn't plain).
pub fn plain_or_short(kind: Say, text: &str, mode: Mode) -> (String, bool) {
    let (row, log) = shown_message(kind, text, mode == Mode::Plain);
    (row.unwrap_or_default(), log)
}

/// What a message shows as: the row's text (always one), and whether the full text also
/// goes to the Details log. Developer shows it as it is. Plain does too when it is plain, and
/// otherwise a short line by kind says there is more, and the log keeps the text.
pub fn shown_message(kind: Say, text: &str, plain: bool) -> (Option<String>, bool) {
    if !plain || crate::plain::is_plain(text) {
        return (Some(text.to_owned()), false);
    }
    let line = match kind {
        Say::Error => "Something went wrong. What happened is under Details.",
        Say::Warn => "Something needs a look. It's under Details.",
        Say::Done => "Done",
        Say::Hint => "There's more under Details.",
    };
    (Some(line.to_owned()), true)
}

/// Whether a short line (what a message shows in Plain when its text went to Details) was
/// already said on the page: "Done" for each of two repos is one "Done".
pub fn is_repeat(said: &[String], short: &str) -> bool {
    said.iter().any(|s| s == short)
}

/// Whether the folded check list shows a row in the mode: Plain leaves out developer ones.
pub fn shown(mode: Mode, dev: bool) -> bool {
    mode == Mode::Developer || !dev
}

/// Whether a row Plain leaves out is a problem (the section then says so in a quiet row).
pub fn hides_problem(mode: Mode, dev: bool, mark: Mark) -> bool {
    !shown(mode, dev) && mark == Mark::Bad
}

/// The name-and-email group's title and sentence.
pub fn identity_words(mode: Mode) -> (&'static str, &'static str) {
    match mode {
        Mode::Plain => (
            "Your Name and Email",
            "Asked once on this computer. GitHub shows them next to what you save.",
        ),
        Mode::Developer => (
            "Your Name and Email for Git Commits",
            "Asked once on this computer, then kept in ~/.config/git/user.gitconfig.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_hints_and_messages_show_plain_lines_for_technical_text_and_keep_the_text_in_details()
    {
        let kinds = [
            (
                Say::Error,
                "Something went wrong. What happened is under Details.",
            ),
            (Say::Warn, "Something needs a look. It's under Details."),
            (Say::Done, "Done"),
            (Say::Hint, "There's more under Details."),
        ];
        for (kind, line) in kinds {
            // Technical text in Plain: the short line, and the text in the log.
            let (row, log) = shown_message(kind, "Get them first: dot pull", true);
            assert_eq!(row.as_deref(), Some(line), "{kind:?}");
            assert!(log, "{kind:?}");
            // Plain text in Plain: as it is.
            let (row, log) = shown_message(kind, "Restart to finish", true);
            assert_eq!(row.as_deref(), Some("Restart to finish"), "{kind:?}");
            assert!(!log, "{kind:?}");
            // Developer: as it is, whatever it says.
            let (row, log) = shown_message(kind, "sudo apt update", false);
            assert_eq!(row.as_deref(), Some("sudo apt update"), "{kind:?}");
            assert!(!log, "{kind:?}");
            // Every short line is plain itself.
            assert!(crate::plain::is_plain(line), "{line}");
        }
    }

    #[test]
    fn a_short_line_in_plain_always_logs_the_text() {
        let (row, log) = plain_or_short(Say::Error, "Get them first: dot pull", Mode::Plain);
        assert_eq!(row, "Something went wrong. What happened is under Details.");
        assert!(log, "the text is in Details for the line to point at");
        let (row, log) = plain_or_short(Say::Error, "Get them first: dot pull", Mode::Developer);
        assert_eq!((row.as_str(), log), ("Get them first: dot pull", false));
        let (row, log) = plain_or_short(Say::Warn, "Restart to finish", Mode::Plain);
        assert_eq!((row.as_str(), log), ("Restart to finish", false));
    }

    #[test]
    fn the_same_short_line_twice_is_said_once() {
        let said = vec!["Done".to_owned(), "There's more under Details.".to_owned()];
        assert!(is_repeat(&said, "Done"));
        assert!(is_repeat(&said, "There's more under Details."));
        assert!(!is_repeat(
            &said,
            "Something needs a look. It's under Details."
        ));
        assert!(!is_repeat(&[], "Done"));
    }

    #[test]
    fn plain_leaves_out_developer_rows_and_counts_their_problems() {
        assert!(shown(Mode::Plain, false));
        assert!(!shown(Mode::Plain, true));
        assert!(shown(Mode::Developer, true));
        assert!(hides_problem(Mode::Plain, true, Mark::Bad));
        assert!(!hides_problem(Mode::Plain, true, Mark::Ok));
        assert!(!hides_problem(Mode::Plain, false, Mark::Bad));
        assert!(!hides_problem(Mode::Developer, true, Mark::Bad));
    }
}
