//! The Fix page's words: the problems a step fixes, what's left for you, and a preview's lines.

use super::health;
use super::messages::said;
use super::mode::Mode;
use super::words;
use crate::ui::Fixing;

/// The problems a step fixes, as the mode lists them. Developer: the check's lines. Plain:
/// the plain titles, then a line saying how many developer ones it fixes too.
pub fn fix_list(f: &Fixing, mode: Mode) -> Vec<String> {
    if mode == Mode::Developer {
        return f.fixes.clone();
    }
    let dev = match f.dev_fixes {
        0 => None,
        1 => Some("And 1 developer item".to_owned()),
        n => Some(format!("And {n} developer items")),
    };
    f.plain_fixes.iter().cloned().chain(dev).collect()
}

/// A left-over step's title: the one problem it fixes, or "N developer items need you" when
/// they are all a developer's (Plain), else the step's own name.
pub fn left_title(f: Option<&Fixing>, fixes: &[String], step: &str, mode: Mode) -> String {
    match f {
        Some(f)
            if mode == Mode::Plain
                && f.plain_fixes.is_empty()
                && f.dev_fixes > 0
                && fixes.len() == 1 =>
        {
            health::quiet_title(f.dev_fixes)
        }
        _ => match fixes {
            [one] => said(&words::split(one).0, mode),
            _ => said(step, mode),
        },
    }
}

/// How many of the problems a step fixes it shows before "N More".
pub const SHOWN: usize = 4;

/// The terminal's indent taken off: the lines as far left as they go.
pub fn dedent(text: &str) -> String {
    let text = text.trim_end();
    let indent = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    text.lines()
        .map(|l| l.get(indent..).unwrap_or(l.trim_start()))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::{dedent, fix_list, left_title};
    use crate::ui::Fixing;
    use crate::window::mode::Mode;

    fn fixing(fixes: &[&str], plain: &[&str], dev: usize) -> Fixing {
        Fixing {
            ask: String::new(),
            does: String::new(),
            busy: String::new(),
            plain_ask: String::new(),
            plain_does: String::new(),
            plain_busy: String::new(),
            fixes: fixes.iter().map(|s| (*s).to_owned()).collect(),
            plain_fixes: plain.iter().map(|s| (*s).to_owned()).collect(),
            dev_fixes: dev,
            yours: None,
            hint: String::new(),
        }
    }

    #[test]
    fn plain_fix_list_ends_with_dev_line() {
        let f = fixing(
            &["onlyoffice: missing", "bat: missing"],
            &["ONLYOFFICE isn't installed"],
            1,
        );
        assert_eq!(
            fix_list(&f, Mode::Plain),
            ["ONLYOFFICE isn't installed", "And 1 developer item"]
        );
    }

    #[test]
    fn a_step_of_only_developer_items_is_titled_quietly() {
        let f = fixing(&["a", "b"], &[], 2);
        let lines = fix_list(&f, Mode::Plain);
        assert_eq!(
            left_title(Some(&f), &lines, "Step", Mode::Plain),
            "2 developer items need you"
        );
        let f = fixing(&["a"], &[], 1);
        let lines = fix_list(&f, Mode::Plain);
        assert_eq!(
            left_title(Some(&f), &lines, "Step", Mode::Plain),
            "1 developer item needs you"
        );
        let f = fixing(&["a"], &["Apple"], 0);
        assert_eq!(
            left_title(Some(&f), &["Apple".into()], "Step", Mode::Plain),
            "Apple"
        );
        assert_eq!(left_title(None, &[], "Step", Mode::Plain), "Step");
        // Developer mode is today's.
        let f = fixing(&["a"], &[], 1);
        assert_eq!(
            left_title(Some(&f), &["a".into()], "Step", Mode::Developer),
            "A"
        );
    }

    #[test]
    fn only_dev_fix() {
        let f = fixing(&["a", "b"], &[], 2);
        assert_eq!(fix_list(&f, Mode::Plain), ["And 2 developer items"]);
    }

    #[test]
    fn developer_fix_list_is_today() {
        let f = fixing(&["a", "b"], &["A"], 1);
        assert_eq!(fix_list(&f, Mode::Developer), f.fixes);
    }

    #[test]
    fn previews_lose_the_terminals_indent() {
        assert_eq!(dedent("    a:\n      b\n\n    c\n"), "a:\n  b\n\nc");
        assert_eq!(dedent("x"), "x");
    }
}
