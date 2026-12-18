//! The plain-words checker: does a line read the way a person who never opens a terminal
//! would write it? The window's Plain mode never shows a line that fails this, and the
//! tests hold every plain wording to it.

/// Pieces of text that only a developer's words have.
const TECHNICAL: [&str; 11] = [
    "~", "/", "`", ".conf", ".json", ".txt", ".deb", "dconf", "sudo", "dotfiles", "commit",
];

/// True when the text has none of the developer's words: paths, file endings, commands,
/// `apt`, `sudo`, `dconf`, "dotfiles" in lower case, "commit", or a `dot something` command.
pub fn is_plain(text: &str) -> bool {
    let lower = text.to_lowercase();
    if TECHNICAL.iter().any(|t| text.contains(t)) || lower.contains("commit") {
        return false;
    }
    if text.split(|c: char| !c.is_alphabetic()).any(|w| w == "apt") {
        return false;
    }
    if text.split_whitespace().any(is_hash) {
        return false;
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    !words
        .windows(2)
        .any(|w| w[0] == "dot" && w[1].chars().next().is_some_and(|c| c.is_ascii_lowercase()))
}

/// A commit's hash: 7 to 40 hex digits with both a digit and a letter in them ("a1b2c3d").
fn is_hash(word: &str) -> bool {
    (7..=40).contains(&word.len())
        && word.chars().all(|c| c.is_ascii_hexdigit())
        && word.chars().any(|c| c.is_ascii_digit())
        && word.chars().any(|c| c.is_ascii_alphabetic())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_words_pass() {
        assert!(is_plain("Your settings and notes are saved"));
        assert!(is_plain("Dotfiles 3.11.0"));
        assert!(is_plain("Dot Matrix"));
        assert!(is_plain("1234567 changes")); // only digits: not a hash
        assert!(is_plain("Facade decade")); // letters only: not a hash
        assert!(is_plain("Adapt the app to you")); // "apt" inside a word is fine
    }

    #[test]
    fn technical_words_fail() {
        for t in [
            "~/.bashrc",
            "setup/apt-packages.txt",
            "settings.json",
            "a .deb",
            "dconf",
            "sudo apt install bat",
            "Your dotfiles",
            "3 new commits",
            "Run `x`",
            "dot push",
            "Install it with apt",
            "dot  push",
            "Commit it",
            "apt.",
            "a1b2c3d Subject (2 hours ago)",
            "    0f3e9ab1c2 Add Steam",
        ] {
            assert!(!is_plain(t), "{t}");
        }
    }
}
