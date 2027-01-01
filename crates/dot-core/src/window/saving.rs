//! The save page's words: its labels in each mode, a change's and a repo's name, what a repo
//! would save, and why commits are still here.

use super::mode::Mode;
use crate::plain::is_plain;
use crate::ui::Preview;

/// The save page's words in a mode: Developer's are today's, Plain's say it without
/// "commit" or "dotfiles".
pub struct SaveWords {
    /// The message's label, for screen readers and the empty box.
    pub message_label: &'static str,
    pub message_tip: &'static str,
    /// The group and the row for commits saved here but not on GitHub yet.
    pub not_sent_title: &'static str,
    pub not_sent_row: &'static str,
    /// A repo's row while it's saved, and for the saved commits that are sent now.
    pub sending: &'static str,
    pub sent_before: &'static str,
    /// What the dotfiles' repo is called.
    pub repo_settings: &'static str,
    pub send_title: &'static str,
    pub to_send: &'static str,
    pub sends_saved: &'static str,
    pub offline: &'static str,
    pub unsent_about: &'static str,
    /// The same when GitHub did answer: something else stopped the sending (the checks before
    /// a push, or GitHub itself).
    pub stopped_about: &'static str,
    /// A repo's row once saved (Plain leaves the commit's hash out).
    pub saved_to_github: Option<&'static str>,
    /// A repo's row when saving it failed with words that aren't plain.
    pub save_failed: Option<&'static str>,
    /// "3 files in your dotfiles": what follows the count.
    pub in_settings: &'static str,
    pub no_changes_notes: &'static str,
    pub no_changes_settings: &'static str,
}

pub fn words(mode: Mode) -> SaveWords {
    match mode {
        Mode::Developer => SaveWords {
            message_label: "Commit message",
            message_tip: "The commit message for your dotfiles",
            not_sent_title: "Commits not on GitHub yet",
            not_sent_row: "Committed on this computer, but not sent to GitHub",
            sending: "Committing and sending to GitHub…",
            sent_before: "Saved on this computer before, and they're sent now",
            repo_settings: "Your Dotfiles",
            send_title: "Send Your Commits to GitHub?",
            to_send: "Commits to send",
            sends_saved: "Sends the commits saved on this computer.",
            offline: "GitHub can't be reached: Save commits here, and Try Again sends it once you're online.",
            unsent_about: "GitHub couldn't be reached, so the commits wait on this computer. Nothing is lost: Try Again sends them once you're online.",
            stopped_about: "The push was stopped, so the commits wait on this computer. Nothing is lost: the Details below say why.",
            saved_to_github: None,
            save_failed: None,
            in_settings: "in your dotfiles",
            no_changes_notes: "commits in your notes not on GitHub yet",
            no_changes_settings: "commits in your dotfiles not on GitHub yet",
        },
        Mode::Plain => SaveWords {
            message_label: "Describe This Save",
            message_tip: "Say what you changed, in a few words",
            not_sent_title: "Changes Saved Here, Not Sent Yet",
            not_sent_row: "Saved on this computer, but not sent to GitHub yet",
            sending: "Saving and sending to GitHub…",
            sent_before: "Saved here before, and they're sent now",
            repo_settings: "Your Settings",
            send_title: "Send Your Saved Changes to GitHub?",
            to_send: "Saved changes to send",
            sends_saved: "Sends the changes saved on this computer.",
            offline: "GitHub can't be reached: Save keeps your changes here, and Try Again sends them once you're online.",
            unsent_about: "GitHub couldn't be reached, so your changes wait on this computer. Nothing is lost: Try Again sends them once you're online.",
            stopped_about: "Sending them was stopped, so your changes wait on this computer. Nothing is lost: the Details below say why.",
            saved_to_github: Some("Saved and sent to GitHub"),
            save_failed: Some("This couldn't be saved. The Details below say why."),
            in_settings: "in your settings",
            no_changes_notes: "saved changes in your notes not sent to GitHub yet",
            no_changes_settings: "saved changes in your settings not sent to GitHub yet",
        },
    }
}

/// A change's name as the mode shows it: Plain never shows words like "commits" or a file's
/// own name that isn't plain.
pub fn shown_name(name: &str, note: bool, mode: Mode) -> String {
    // A note's title is the person's own words.
    if mode == Mode::Developer || note || is_plain(name) {
        return name.to_owned();
    }
    if name == "Name and email for commits" {
        "Your name and email".to_owned()
    } else {
        "Another setting".to_owned()
    }
}

/// What the window shows for a repo dot saves: "notes" is your notes, the rest your dotfiles.
pub fn repo_title(name: &str, w: &SaveWords) -> &'static str {
    if name == "notes" {
        "Your Notes"
    } else {
        w.repo_settings
    }
}

/// Why the commits are still here, with its icon: `reached` is whether GitHub answered when
/// it was asked what's new, just before.
pub fn why_unsent(reached: bool, w: &SaveWords) -> (&'static str, &'static str) {
    if reached {
        ("dialog-warning-symbolic", w.stopped_about)
    } else {
        ("network-offline-symbolic", w.unsent_about)
    }
}

/// What a repo would save, for the line under the question: "2 notes", "3 files in your
/// dotfiles", "commits in your dotfiles not on GitHub yet".
pub fn what_it_saves(p: &Preview, w: &SaveWords) -> String {
    let n = p.changes.len();
    let s = if n == 1 { "" } else { "s" };
    match (n, p.name == "notes") {
        (0, true) => w.no_changes_notes.to_owned(),
        (0, false) => w.no_changes_settings.to_owned(),
        (_, true) => format!("{n} note{s}"),
        (_, false) => format!("{n} file{s} {}", w.in_settings),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plain::is_plain;
    use crate::ui::Change;

    fn texts(w: &SaveWords) -> Vec<&'static str> {
        vec![
            w.message_label,
            w.message_tip,
            w.not_sent_title,
            w.not_sent_row,
            w.sending,
            w.sent_before,
            w.repo_settings,
            w.send_title,
            w.to_send,
            w.sends_saved,
            w.offline,
            w.unsent_about,
            w.stopped_about,
            w.in_settings,
            w.no_changes_notes,
            w.no_changes_settings,
        ]
    }

    #[test]
    fn plain_save_words() {
        let w = words(Mode::Plain);
        for t in [w.saved_to_github, w.save_failed] {
            assert!(is_plain(t.expect("Plain has it")));
        }
        assert_eq!(w.message_label, "Describe This Save");
        assert_eq!(w.not_sent_title, "Changes Saved Here, Not Sent Yet");
        assert_eq!(
            w.not_sent_row,
            "Saved on this computer, but not sent to GitHub yet"
        );
        assert_eq!(w.sending, "Saving and sending to GitHub…");
        assert_eq!(w.sent_before, "Saved here before, and they're sent now");
        assert_eq!(w.repo_settings, "Your Settings");
        for t in texts(&w) {
            assert!(is_plain(t), "{t:?} isn't plain");
        }
    }

    /// Bug: when the checks before a push stopped it, the page said GitHub couldn't be
    /// reached, and to try again once online.
    #[test]
    fn a_stopped_push_isnt_called_offline() {
        for mode in [Mode::Plain, Mode::Developer] {
            let w = words(mode);
            let (icon, about) = why_unsent(true, &w);
            assert_eq!(icon, "dialog-warning-symbolic");
            assert!(!about.contains("reached") && about.contains("Details"));
            let (icon, about) = why_unsent(false, &w);
            assert_eq!(icon, "network-offline-symbolic");
            assert!(about.contains("couldn't be reached"));
        }
    }

    #[test]
    fn developer_save_words_are_today() {
        let w = words(Mode::Developer);
        assert_eq!(w.message_label, "Commit message");
        assert_eq!(w.message_tip, "The commit message for your dotfiles");
        assert_eq!(w.not_sent_title, "Commits not on GitHub yet");
        assert_eq!(
            w.not_sent_row,
            "Committed on this computer, but not sent to GitHub"
        );
        assert_eq!(w.sending, "Committing and sending to GitHub…");
        assert_eq!(w.repo_settings, "Your Dotfiles");
        assert_eq!(w.send_title, "Send Your Commits to GitHub?");
    }

    fn preview(name: &str, n: usize) -> Preview {
        Preview {
            name: name.into(),
            message: String::new(),
            files: vec![],
            diff: None,
            changes: (0..n)
                .map(|_| Change {
                    path: "setup/apps/x".into(),
                    name: "X".into(),
                    new: false,
                    gone: false,
                    added: 1,
                    removed: 0,
                    lines: vec![],
                })
                .collect(),
        }
    }

    #[test]
    fn what_it_saves_reads_plain_in_plain() {
        for (name, n) in [("notes", 0), ("dotfiles", 0), ("notes", 2), ("dotfiles", 3)] {
            let text = what_it_saves(&preview(name, n), &words(Mode::Plain));
            assert!(is_plain(&text), "{text:?}");
        }
        assert_eq!(
            what_it_saves(&preview("dotfiles", 3), &words(Mode::Developer)),
            "3 files in your dotfiles"
        );
        assert_eq!(
            what_it_saves(&preview("dotfiles", 0), &words(Mode::Developer)),
            "commits in your dotfiles not on GitHub yet"
        );
    }

    #[test]
    fn plain_names_are_plain() {
        assert_eq!(
            shown_name("Name and email for commits", false, Mode::Plain),
            "Your name and email"
        );
        assert_eq!(
            shown_name("kde.conf", false, Mode::Plain),
            "Another setting"
        );
        assert_eq!(shown_name("Commit plan", true, Mode::Plain), "Commit plan");
        assert_eq!(shown_name("notes.txt", true, Mode::Plain), "notes.txt");
        assert_eq!(shown_name("Dock", false, Mode::Plain), "Dock");
        assert_eq!(shown_name("kde.conf", false, Mode::Developer), "kde.conf");
    }
}
