//! What was chosen on the website: DOTFILES_CHOICES (only these) and DOTFILES_SKIP
//! (everything but these), which bootstrap.sh saves in ~/.config/dotfiles/choices so later
//! runs keep following them. Nothing chosen means everything. The same as chosen, need,
//! chosen_from, list_of and chosen_packages in bin/lib.sh before the app (tests/choices.rs
//! keeps its answers).
//!
//! The words: terminal desktop notes safety updates firewall dns nvidia firmware claude-md
//! nosnapfirefox dev, app:<name>, pkg:<Ubuntu package> and flatpak:<Flatpak ID>; and only as
//! "-ext:<uuid>", a GNOME extension switched off on this computer.

use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Choices {
    /// Only these (empty: everything).
    pub only: Vec<String>,
    /// Never these.
    pub skip: Vec<String>,
}

/// The config file folders in home/ (stow packages before), in the order they're linked.
const PACKAGES: &[&str] = &[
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
    "vscode",
    "claude",
    "systemd",
    "fontconfig",
];

impl Choices {
    /// From DOTFILES_CHOICES and DOTFILES_SKIP; if neither is set, from the choices file.
    pub fn load(file: &Path) -> Choices {
        let env = |k: &str| std::env::var(k).unwrap_or_default();
        Choices::from(
            &env("DOTFILES_CHOICES"),
            &env("DOTFILES_SKIP"),
            std::fs::read_to_string(file).ok(),
        )
    }

    /// [`Choices::load`] with the environment's values and the file's text given. In the
    /// file, a line "-name" means skip it and "#" starts a comment line.
    pub fn from(only: &str, skip: &str, file: Option<String>) -> Choices {
        let words = |s: &str| s.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
        // (Only when both are unset or empty: then the file.)
        if only.is_empty()
            && skip.is_empty()
            && let Some(text) = file
        {
            let lines = text.lines().filter(|l| !l.starts_with('#'));
            let (skipped, chosen): (Vec<&str>, Vec<&str>) = lines.partition(|l| l.starts_with('-'));
            return Choices {
                only: chosen.iter().flat_map(|l| words(l)).collect(),
                skip: skipped.iter().flat_map(|l| words(&l[1..])).collect(),
            };
        }
        Choices {
            only: words(only),
            skip: words(skip),
        }
    }

    /// Was it chosen? (Not if skipped; yes if nothing in particular was chosen.)
    pub fn chosen(&self, what: &str) -> bool {
        !self.skip.iter().any(|s| s == what)
            && (self.only.is_empty() || self.only.iter().any(|c| c == what))
    }

    /// Was anything starting with `prefix` ("pkg:") chosen?
    pub fn chosen_any(&self, prefix: &str) -> bool {
        self.only.is_empty() || self.only.iter().any(|c| c.starts_with(prefix))
    }

    /// Switched off on this computer, and left off: a "-ext:<uuid>" line in the choices
    /// file (the Add-ons page's switch). dot install and Health leave such an extension
    /// alone; new computers still get it, as the website's choices never name one.
    pub fn extension_off_here(&self, uuid: &str) -> bool {
        let word = extension_word(uuid);
        self.skip.contains(&word)
    }

    /// The entries of a list in setup/ that were chosen as `<prefix><entry>`
    /// (flatpaks.txt with "flatpak:", apt-packages.txt with "pkg:").
    pub fn chosen_from(&self, list: &[String], prefix: &str) -> Vec<String> {
        list.iter()
            .filter(|e| self.chosen(&format!("{prefix}{e}")))
            .cloned()
            .collect()
    }

    /// The config folders in home/ to link, for what was chosen (git always: your name,
    /// email and signing).
    pub fn packages(&self) -> Vec<&'static str> {
        PACKAGES
            .iter()
            .copied()
            .filter(|p| match *p {
                "bash" | "starship" | "ghostty" | "btop" | "lazygit" | "bat" | "eza" | "fzf"
                | "fastfetch" | "terminal-default" => self.chosen("terminal"),
                "vscode" => self.chosen("app:code"),
                "claude" => self.chosen("claude-md"),
                "systemd" => self.chosen("safety"),
                "fontconfig" => self.chosen("desktop"),
                _ => true,
            })
            .collect()
    }
}

/// A GNOME extension's word in the choices file: "ext:<uuid>".
pub fn extension_word(uuid: &str) -> String {
    format!("ext:{uuid}")
}

/// The entries of a list in setup/: the first word of each line, without comments, blank
/// lines and "-name" lines (apt-packages.txt: on purpose not for new computers).
pub fn list_of(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| line.split('#').next()?.split_whitespace().next())
        .filter(|w| !w.starts_with('-'))
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    mod properties {
        use super::*;
        use proptest::prelude::*;

        fn word() -> impl Strategy<Value = String> {
            prop_oneof![
                Just("terminal"),
                Just("desktop"),
                Just("notes"),
                Just("safety"),
                Just("claude-md"),
                Just("app:code"),
                Just("app:steam"),
                Just("pkg:vlc"),
                Just("flatpak:org.gnome.Boxes"),
            ]
            .prop_map(str::to_owned)
        }
        fn words() -> impl Strategy<Value = Vec<String>> {
            proptest::collection::vec(word(), 0..5)
        }
        fn chosen_set(c: &Choices) -> Vec<String> {
            let all: Vec<String> = [
                "terminal",
                "desktop",
                "notes",
                "safety",
                "claude-md",
                "app:code",
                "app:steam",
                "pkg:vlc",
                "flatpak:org.gnome.Boxes",
            ]
            .map(str::to_owned)
            .to_vec();
            all.into_iter().filter(|w| c.chosen(w)).collect()
        }
        fn subset(a: &[String], b: &[String]) -> bool {
            a.iter().all(|x| b.contains(x))
        }

        proptest! {
            #![proptest_config(crate::cases(256))]
            /// Bug (6b2ea3c): with no picks, bootstrap.sh kept the choices saved before.
            /// No picks means everything (but what's skipped), from the environment and from
            /// the file alike.
            #[test]
            fn no_picks_means_everything(skip in words(), w in word()) {
                let c = Choices::from("", &skip.join(" "), None);
                prop_assert_eq!(c.chosen(&w), !skip.contains(&w));
                let file = Choices::from("", "", Some(skip.iter().map(|s| format!("-{s}\n")).collect()));
                prop_assert_eq!(file.chosen(&w), !skip.contains(&w));
                prop_assert!(Choices::from("", "", Some(String::new())).chosen(&w));
            }

            /// Choosing more never chooses less, skipping more never chooses more, and the
            /// config folders follow: monotone in the picks once there is one (nothing
            /// picked is everything, so the empty set is the exception), antitone in the
            /// skips.
            #[test]
            fn more_picks_choose_more_and_more_skips_fewer(
                a in words(), extra in words(), skip in words(), more_skip in words(),
            ) {
                prop_assume!(!a.is_empty());
                let b: Vec<String> = a.iter().chain(&extra).cloned().collect();
                let s2: Vec<String> = skip.iter().chain(&more_skip).cloned().collect();
                let c = |only: &[String], skip: &[String]| Choices::from(&only.join(" "), &skip.join(" "), None);
                prop_assert!(subset(&chosen_set(&c(&a, &skip)), &chosen_set(&c(&b, &skip))));
                prop_assert!(subset(&chosen_set(&c(&b, &s2)), &chosen_set(&c(&b, &skip))));
                let packages = |x: &Choices| x.packages().iter().map(|p| p.to_string()).collect::<Vec<_>>();
                prop_assert!(subset(&packages(&c(&a, &skip)), &packages(&c(&b, &skip))));
                // The one exception, by design: no picks at all is more than any pick.
                prop_assert!(subset(&chosen_set(&c(&a, &skip)), &chosen_set(&c(&[], &skip))));
            }

            /// bootstrap.sh's file says the same as the environment it was written from.
            #[test]
            fn the_file_says_what_the_environment_said(only in words(), skip in words()) {
                let env = Choices::from(&only.join(" "), &skip.join(" "), None);
                let mut text = String::from("# made by bootstrap.sh\n");
                if !only.is_empty() {
                    text += &format!("{}\n", only.join(" "));
                }
                for s in &skip {
                    text += &format!("-{s}\n");
                }
                prop_assert_eq!(Choices::from("", "", Some(text)), env);
            }
        }
    }

    fn c(only: &str, skip: &str) -> Choices {
        Choices::from(only, skip, None)
    }

    #[test]
    fn nothing_chosen_means_everything() {
        let all = c("", "");
        assert!(all.chosen("terminal") && all.chosen("app:steam"));
        assert_eq!(all.packages(), PACKAGES);
    }

    #[test]
    fn only_these_or_all_but_these() {
        let only = c(" terminal   safety ", "");
        assert!(only.chosen("terminal") && !only.chosen("desktop"));
        assert_eq!(only.only, ["terminal", "safety"]);
        let but = c("", "desktop app:steam");
        assert!(but.chosen("terminal") && !but.chosen("desktop") && !but.chosen("app:steam"));
    }

    #[test]
    fn a_whole_word_not_part_of_one() {
        assert!(!c("app:code-insiders", "").chosen("app:code"));
        assert!(c("app:code", "app:code-insiders").chosen("app:code"));
    }

    #[test]
    fn the_file_when_neither_is_set() {
        let file = Some(
            "# made by bootstrap.sh\nterminal desktop\n-app:steam\n-pkg:vlc pkg:gimp\n".to_owned(),
        );
        let f = Choices::from("", "", file.clone());
        assert_eq!(f.only, ["terminal", "desktop"]);
        assert_eq!(f.skip, ["app:steam", "pkg:vlc", "pkg:gimp"]);
        // The environment wins over the file.
        assert_eq!(Choices::from("notes", "", file).only, ["notes"]);
    }

    #[test]
    fn packages_follow_the_choices() {
        assert_eq!(c("safety", "").packages(), ["git", "systemd"]);
        assert_eq!(
            c("", "terminal").packages(),
            ["git", "vscode", "claude", "systemd", "fontconfig"]
        );
    }

    #[test]
    fn any_with_a_prefix() {
        assert!(c("", "").chosen_any("pkg:"));
        assert!(c("terminal pkg:vlc", "").chosen_any("pkg:"));
        assert!(!c("terminal", "").chosen_any("pkg:"));
    }

    #[test]
    fn lists_skip_comments_blanks_and_minus_lines() {
        let text = "# Apps\nvlc   # the player\n\n  gimp extra words\n-steam\n";
        assert_eq!(list_of(text), ["vlc", "gimp"]);
        let only = c("pkg:gimp", "");
        assert_eq!(only.chosen_from(&list_of(text), "pkg:"), ["gimp"]);
    }

    #[test]
    fn an_extension_switched_off_here() {
        let file = |t: &str| Choices::from("", "", Some(t.into()));
        let off = file("desktop terminal\n-ext:caffeine@patapon.info\n");
        assert!(off.extension_off_here("caffeine@patapon.info"));
        assert!(!off.extension_off_here("blur-my-shell@aunetx"));
        // The website names only some things: an extension that isn't named isn't off.
        assert!(!file("desktop terminal\n").extension_off_here("caffeine@patapon.info"));
        assert!(!Choices::default().extension_off_here("caffeine@patapon.info"));
    }
}
