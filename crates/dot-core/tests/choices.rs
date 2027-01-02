//! What was chosen on the website (DOTFILES_CHOICES, DOTFILES_SKIP, the choices file):
//! which things count as chosen, and which config folders get linked. The expected answers
//! are lib.sh's (chosen, chosen_packages), recorded when parity_choices.rs compared the two,
//! before lib.sh went.

use dot_core::choices::Choices;

const WORDS: &[&str] = &[
    "terminal",
    "desktop",
    "notes",
    "safety",
    "app:code",
    "app:steam",
    "claude-md",
    "pkg:vlc",
    "flatpak:org.gimp.GIMP",
];

const TERMINAL: &[&str] = &[
    "bash",
    "git",
    "starship",
    "ghostty",
    "btop",
    "lazygit",
    "bat",
    "eza",
    "fzf",
    "fastfetch",
    "terminal-default",
];

fn with(base: &[&str], more: &[&str]) -> Vec<String> {
    base.iter().chain(more).map(|s| (*s).to_owned()).collect()
}

/// DOTFILES_CHOICES, DOTFILES_SKIP, the choices file, then what's chosen, and linked.
type Case<'a> = (&'a str, &'a str, Option<&'a str>, Vec<&'a str>, Vec<String>);

#[test]
fn chosen_and_linked_as_lib_sh_said() {
    let file = "# by bootstrap.sh\nterminal app:code\n-app:steam\n-pkg:vlc notes\n";
    let cases: Vec<Case> = vec![
        // Nothing chosen: everything.
        (
            "",
            "",
            None,
            WORDS.to_vec(),
            with(
                TERMINAL,
                &["vscode", "claude", "systemd", "fontconfig", "bottles"],
            ),
        ),
        (
            "terminal safety",
            "",
            None,
            vec!["terminal", "safety"],
            with(TERMINAL, &["systemd"]),
        ),
        (
            "",
            "desktop app:steam",
            None,
            vec![
                "terminal",
                "notes",
                "safety",
                "app:code",
                "claude-md",
                "pkg:vlc",
                "flatpak:org.gimp.GIMP",
            ],
            with(TERMINAL, &["vscode", "claude", "systemd", "bottles"]),
        ),
        (
            "  terminal   app:code ",
            " ",
            None,
            vec!["terminal", "app:code"],
            with(TERMINAL, &["vscode"]),
        ),
        // The file: the first word of each line, and -name skips it.
        (
            "",
            "",
            Some(file),
            vec!["terminal", "app:code"],
            with(TERMINAL, &["vscode"]),
        ),
        // The environment wins over the file.
        (
            "desktop",
            "",
            Some(file),
            vec!["desktop"],
            with(&["git", "fontconfig"], &[]),
        ),
        // Bottles' app grid entry comes with Bottles.
        (
            "flatpak:com.usebottles.bottles",
            "",
            None,
            vec![],
            with(&["git", "bottles"], &[]),
        ),
        // A name that only starts like a chosen one isn't it, and git is always linked.
        ("app:code-insiders", "", None, vec![], with(&["git"], &[])),
    ];
    for (only, skip, file, chosen, packages) in cases {
        let c = Choices::from(only, skip, file.map(str::to_owned));
        let got: Vec<&str> = WORDS.iter().copied().filter(|w| c.chosen(w)).collect();
        assert_eq!(got, chosen, "{only:?} {skip:?} {file:?}");
        assert_eq!(c.packages(), packages, "{only:?} {skip:?} {file:?}");
    }
}
