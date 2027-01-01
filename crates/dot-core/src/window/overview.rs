//! The Overview's words: where the dotfiles and the notes stand against GitHub, and its This
//! Computer card's line.

use super::health::Tally;
use super::mode::Mode;
use crate::repo::{State, Status};
use crate::ui::Rank;

/// Which repo it is, in words: the notes, or the dotfiles (Plain: "your settings").
pub fn what(s: &Status, vault: &std::path::Path, mode: Mode) -> &'static str {
    match (s.dir == vault, mode) {
        (true, _) => "your notes",
        (false, Mode::Plain) => "your settings",
        (false, Mode::Developer) => "your dotfiles",
    }
}

/// The This Computer card's line, its icon and the icon's class: how many problems are
/// important and how many can wait.
pub fn computer_line(important: usize, wait: usize) -> (String, &'static str, &'static str) {
    let things = |n: usize| match n {
        1 => "1 thing".to_owned(),
        n => format!("{n} things"),
    };
    match (important, wait) {
        (0, 0) => (
            "Everything on this computer is fine".into(),
            "object-select-symbolic",
            "success",
        ),
        (0, w) => (
            format!("Nothing urgent: {} can wait", things(w)),
            "dialog-information-symbolic",
            "accent",
        ),
        (i, w) => (
            format!(
                "{i} important thing{}{}",
                if i == 1 { "" } else { "s" },
                if w > 0 {
                    format!(", {w} can wait")
                } else {
                    String::new()
                }
            ),
            "dialog-warning-symbolic",
            "warning",
        ),
    }
}

/// How many problems the card counts, (important, can wait): all Health shows, but not
/// the ones the big button offers (`github`: it offers Save or Get Changes).
pub fn computer_counts(t: &Tally, github: bool) -> (usize, usize) {
    let counted = t.problems.iter().filter(|(_, step)| !(github && *step));
    let important = counted
        .clone()
        .filter(|(r, _)| *r == Rank::Important)
        .count();
    (important, counted.count() - important)
}

/// The sentence when everything is saved.
pub fn saved_sentence(mode: Mode) -> &'static str {
    match mode {
        Mode::Plain => "Your settings and notes are saved",
        Mode::Developer => "Your dotfiles and notes are saved",
    }
}

/// The yellow bar's sentence when GitHub can't be reached.
pub fn offline_sentence(mode: Mode) -> &'static str {
    match mode {
        Mode::Plain => "Couldn't reach GitHub, so this may be out of date",
        Mode::Developer => "Couldn't reach GitHub: what you see is what this computer last heard",
    }
}

/// The sentences under the big icon: what's new on GitHub, and what isn't saved yet
/// (empty when there's none), each joined with " · ". Plain says "new changes from your
/// other computers" once, however many repos are behind, and no repo name on what's not
/// sent yet.
pub fn overview_sentences(
    statuses: &[Status],
    vault: &std::path::Path,
    mode: Mode,
) -> (String, String) {
    let s = |n: u32| if n == 1 { "" } else { "s" };
    let what = |st: &Status| what(st, vault, mode);
    let behind: Vec<String> = match mode {
        Mode::Plain => {
            let n: u32 = statuses
                .iter()
                .filter_map(|st| match st.state {
                    State::Behind(n) => Some(n),
                    _ => None,
                })
                .sum();
            if n == 0 {
                vec![]
            } else {
                vec![format!("{n} new change{} from your other computers", s(n))]
            }
        }
        Mode::Developer => statuses
            .iter()
            .filter_map(|st| match st.state {
                State::Behind(n) => Some(format!("{n} new commit{} for {}", s(n), what(st))),
                _ => None,
            })
            .collect(),
    };
    let unsaved: Vec<String> = statuses
        .iter()
        .filter(|st| st.unsaved || matches!(st.state, State::Unsaved(_) | State::Ahead(_)))
        .map(|st| match (st.state.clone(), mode) {
            (State::Unsaved(_) | State::Ahead(_), Mode::Plain) => {
                format!("{} in {}", st.plain_summary(), what(st))
            }
            (State::Unsaved(_) | State::Ahead(_), Mode::Developer) => {
                format!("{} in {}", st.summary(), what(st))
            }
            _ => format!("changes in {}", what(st)),
        })
        .collect();
    (behind.join(" · "), unsaved.join(" · "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plain::is_plain;
    use std::path::Path;

    #[test]
    fn the_computer_card() {
        assert_eq!(computer_line(5, 14).0, "5 important things, 14 can wait");
        assert_eq!(computer_line(1, 0).0, "1 important thing");
        assert_eq!(computer_line(0, 1).0, "Nothing urgent: 1 thing can wait");
        assert_eq!(computer_line(0, 0).0, "Everything on this computer is fine");
        for (i, w) in [(5, 14), (0, 3), (0, 0)] {
            assert!(is_plain(&computer_line(i, w).0));
        }
        let t = Tally {
            ok: 56,
            total: 57,
            problems: vec![(Rank::Important, true), (Rank::CanWait, false)],
        };
        // The big button already offers Save: the card leaves that one out.
        assert_eq!(computer_counts(&t, true), (0, 1));
        assert_eq!(computer_counts(&t, false), (1, 1));
    }

    #[test]
    fn plain_overview_words() {
        assert_eq!(
            saved_sentence(Mode::Plain),
            "Your settings and notes are saved"
        );
        assert_eq!(
            saved_sentence(Mode::Developer),
            "Your dotfiles and notes are saved"
        );
        assert_eq!(
            offline_sentence(Mode::Plain),
            "Couldn't reach GitHub, so this may be out of date"
        );
        assert_eq!(
            offline_sentence(Mode::Developer),
            "Couldn't reach GitHub: what you see is what this computer last heard"
        );
        let s = Status {
            dir: "/home/x/dotfiles".into(),
            name: "dotfiles".into(),
            state: State::Saved { last_push: None },
            unsaved: false,
        };
        assert_eq!(
            what(&s, Path::new("/home/x/notes"), Mode::Plain),
            "your settings"
        );
        assert_eq!(
            what(&s, Path::new("/home/x/notes"), Mode::Developer),
            "your dotfiles"
        );
        assert_eq!(
            what(&s, Path::new("/home/x/dotfiles"), Mode::Plain),
            "your notes"
        );
        for text in [saved_sentence(Mode::Plain), offline_sentence(Mode::Plain)] {
            assert!(is_plain(text), "{text}");
        }
    }

    #[test]
    fn overview_sentences_follow_the_mode() {
        let vault = Path::new("/n");
        let st = |dir: &str, state, unsaved| Status {
            dir: dir.into(),
            name: "x".into(),
            state,
            unsaved,
        };
        let behind = [
            st("/d", State::Behind(3), false),
            st("/n", State::Behind(2), true),
        ];
        let (b, u) = overview_sentences(&behind, vault, Mode::Plain);
        assert_eq!(b, "5 new changes from your other computers");
        assert_eq!(u, "changes in your notes");
        let (b, _) = overview_sentences(&behind[..1], vault, Mode::Plain);
        assert_eq!(b, "3 new changes from your other computers");
        let one = [st("/d", State::Behind(1), false)];
        assert_eq!(
            overview_sentences(&one, vault, Mode::Plain).0,
            "1 new change from your other computers"
        );
        let (b, u) = overview_sentences(&behind, vault, Mode::Developer);
        assert_eq!(
            b,
            "3 new commits for your dotfiles · 2 new commits for your notes"
        );
        assert_eq!(u, "changes in your notes");

        let ahead = [
            st("/d", State::Ahead(1), false),
            st("/n", State::Unsaved(2), false),
        ];
        let (_, u) = overview_sentences(&ahead, vault, Mode::Plain);
        assert_eq!(
            u,
            "1 change saved here, not sent yet in your settings · 2 unsaved changes in your notes"
        );
        let (_, u) = overview_sentences(&ahead[..1], vault, Mode::Plain);
        assert_eq!(u, "1 change saved here, not sent yet in your settings");
        let unsaved = [st("/d", State::Unsaved(2), false)];
        let (_, u) = overview_sentences(&unsaved, vault, Mode::Plain);
        assert_eq!(u, "2 unsaved changes in your settings");
        let (_, u) = overview_sentences(&ahead, vault, Mode::Developer);
        assert_eq!(
            u,
            "1 commit not on GitHub yet in your dotfiles · 2 unsaved changes in your notes"
        );
        for text in [
            overview_sentences(&behind, vault, Mode::Plain).0,
            overview_sentences(&ahead, vault, Mode::Plain).1,
            overview_sentences(&unsaved, vault, Mode::Plain).1,
        ] {
            assert!(is_plain(&text), "{text}");
        }
    }
}
