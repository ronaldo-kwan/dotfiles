//! The window's words, from the terminal's: GNOME's capitals (header capitals for titles
//! and buttons, a capital at the start of a sentence), and dot's commands by the names
//! their buttons have ("dot push" is “Save to GitHub” here).

use dot_core::commands;

/// Words that stay small inside a title, as GNOME's guidelines have them.
const SMALL: &[&str] = &[
    "a", "an", "and", "as", "at", "but", "by", "for", "from", "in", "into", "nor", "of", "on",
    "or", "the", "to", "with",
];

/// Header capitals, for titles and buttons: "Set up and repair" → "Set Up and Repair".
/// The first word always gets one; words with capitals of their own (GitHub, SSH) are
/// left as they are.
pub fn title(text: &str) -> String {
    text.split(' ')
        .enumerate()
        .map(|(i, word)| {
            if (i > 0 && SMALL.contains(&word)) || word.chars().any(char::is_uppercase) {
                word.to_owned()
            } else {
                capital(word)
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A capital at the start, as a sentence has: "commits aren't signed" → "Commits aren't
/// signed". Not when the first word is a name that's written in small letters (a command
/// or a package before a colon, "bat: …", or a path, "~/code").
pub fn sentence(text: &str) -> String {
    let first = text.split(' ').next().unwrap_or_default();
    if first.chars().all(|c| c.is_ascii_lowercase()) && !first.is_empty() {
        capital(text)
    } else {
        text.to_owned()
    }
}

/// A long "what: the list" line as a title and the rest: "snapshots out of date: a, b, c"
/// → ("Snapshots out of date", "a, b, c"). Short lines stay whole.
pub fn split(text: &str) -> (String, Option<String>) {
    const LONG: usize = 60;
    match text.split_once(": ") {
        Some((what, rest)) if text.chars().count() > LONG && what.contains(' ') => {
            (sentence(what), Some(rest.to_owned()))
        }
        _ => (sentence(text), None),
    }
}

/// dot's commands by their names in the window: "then dot push" → "then “Save to GitHub”".
/// Commands without a button (dot vm) keep their names.
pub fn commands(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("dot ") {
        let starts_word = at == 0 || !rest[..at].ends_with(|c: char| c.is_alphanumeric());
        let after = &rest[at + 4..];
        let len = after
            .find(|c: char| !(c.is_ascii_lowercase() || c == '-'))
            .unwrap_or(after.len());
        let label = commands::find(&after[..len])
            .map(|c| c.label)
            .filter(|l| !l.is_empty() && starts_word);
        out.push_str(&rest[..at]);
        match label {
            Some(label) => {
                out.push_str(&format!("“{}”", title(label)));
                rest = &after[len..];
            }
            None => {
                out.push_str("dot ");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn capital(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles() {
        assert_eq!(title("Set up and repair"), "Set Up and Repair");
        assert_eq!(title("Get changes"), "Get Changes");
        assert_eq!(title("Save to GitHub"), "Save to GitHub");
        assert_eq!(title("After an Ubuntu upgrade"), "After an Ubuntu Upgrade");
        assert_eq!(title("SSH and signing"), "SSH and Signing");
        assert_eq!(title("the dot app"), "The Dot App");
    }

    #[test]
    fn sentences() {
        assert_eq!(sentence("commits aren't signed"), "Commits aren't signed");
        assert_eq!(
            sentence("bat: Catppuccin Mocha theme"),
            "bat: Catppuccin Mocha theme"
        );
        assert_eq!(
            sentence("~/code/github/dotfiles: saved"),
            "~/code/github/dotfiles: saved"
        );
        assert_eq!(sentence("Already capital"), "Already capital");
        assert_eq!(sentence(""), "");
    }

    #[test]
    fn long_lists_split() {
        let (what, rest) = split(
            "snapshots out of date: apps/qBittorrent (gone), desktop-settings.dconf, dock.txt",
        );
        assert_eq!(what, "Snapshots out of date");
        assert_eq!(
            rest.as_deref(),
            Some("apps/qBittorrent (gone), desktop-settings.dconf, dock.txt")
        );
        assert_eq!(split("bat: Catppuccin Mocha theme").1, None);
    }

    #[test]
    fn command_names() {
        assert_eq!(commands("dot install"), "“Configs and Desktop”");
        assert_eq!(
            commands("turn it on, then dot push."),
            "turn it on, then “Save to GitHub”."
        );
        assert_eq!(commands("test it with dot vm"), "test it with dot vm");
        assert_eq!(commands("nodot pull"), "nodot pull");
        assert_eq!(
            commands("dot pull and dot apps"),
            "“Get Changes” and “Apps and Firewall”"
        );
    }
}
