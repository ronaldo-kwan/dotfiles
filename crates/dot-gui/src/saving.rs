//! Save to GitHub as one summary: the question first ("Save 4 Changes to GitHub?"), then
//! what would be saved, your dotfiles and your notes, a row for each change by its name
//! with its counts (a row opens to show its lines), and the message and the buttons in a bar
//! at the bottom. Asking GitHub and refreshing the snapshots are one grey line above it (a
//! yellow one when GitHub can't be reached). Then a spinner for each repo while it's saved,
//! and how it ended: everything on GitHub with its commits, saved here but not sent, or
//! nothing saved, each with its button.

use crate::Ui;
use crate::mode::Mode;
use crate::native::Kind;
use adw::prelude::*;
use dot_core::plain::is_plain;
use dot_core::ui::{Answer, Change, Outcome, Preview};
use gtk::glib;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// The save page's words in a mode: Developer's are today's, Plain's say it without
/// "commit" or "dotfiles".
pub(crate) struct SaveWords {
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

pub(crate) fn words(mode: Mode) -> SaveWords {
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
fn shown_name(name: &str, note: bool, mode: Mode) -> String {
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
fn repo_title(name: &str, w: &SaveWords) -> &'static str {
    if name == "notes" {
        "Your Notes"
    } else {
        w.repo_settings
    }
}

pub(crate) struct Saving {
    ui: Rc<Ui>,
    /// The mode the page opened with: an open save keeps it.
    mode: Mode,
    /// Everything this view shows in the page: the line, the summary, the progress and the
    /// end.
    pub(crate) top: gtk::Box,
    /// The message and the buttons, under the page: while it asks.
    pub(crate) bar: gtk::Box,
    line: gtk::Box,
    line_icon: gtk::Image,
    line_text: gtk::Label,
    review: gtk::Box,
    progress: gtk::Box,
    /// "Saving to GitHub…" and its spinner, over the repos' rows.
    working: gtk::Box,
    steps: gtk::ListBox,
    rows: RefCell<HashMap<String, (adw::ActionRow, adw::Spinner)>>,
    end: gtk::Box,
    /// Plain: every change's file name and lines, folded under the page (the rows don't
    /// open), and what a failed save said.
    details: gtk::Expander,
    details_box: gtk::Box,
    /// GitHub answered when asked what's new (until it's asked: yes).
    reached: Cell<bool>,
    refreshed: Cell<bool>,
    /// The repos that would be saved: their names ("notes", "~/code/github/dotfiles"), and
    /// whether they have changes to commit (else only commits to send).
    previews: RefCell<Vec<(String, bool)>>,
    /// The commits saved: (repo's name, "<hash> <subject>").
    saved: RefCell<Vec<(String, String)>>,
    /// A push failed (GitHub couldn't be reached): the commits wait here.
    unsent: Cell<bool>,
}

impl Saving {
    pub(crate) fn new(ui: &Rc<Ui>, mode: Mode) -> Rc<Saving> {
        let line_icon = gtk::Image::from_icon_name("object-select-symbolic");
        let line_text = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .hexpand(true)
            .build();
        let line = gtk::Box::builder().spacing(8).visible(false).build();
        line.append(&line_icon);
        line.append(&line_text);
        let review = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(24)
            .visible(false)
            .build();
        let steps = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build();
        let progress = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(18)
            .visible(false)
            .build();
        let working = gtk::Box::builder().spacing(14).build();
        working.append(
            &adw::Spinner::builder()
                .width_request(32)
                .height_request(32)
                .build(),
        );
        working.append(
            &gtk::Label::builder()
                .label("Saving to GitHub…")
                .xalign(0.0)
                .css_classes(["title-2"])
                .build(),
        );
        progress.append(&working);
        progress.append(&steps);
        let end = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .halign(gtk::Align::Center)
            .margin_top(24)
            .visible(false)
            .build();
        let top = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(18)
            .build();
        top.append(&line);
        top.append(&review);
        top.append(&progress);
        top.append(&end);
        let details_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .margin_top(8)
            .build();
        let details = gtk::Expander::builder()
            .label("Details")
            .child(&details_box)
            .visible(false)
            .build();
        top.append(&details);
        let bar = gtk::Box::builder()
            .spacing(12)
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(24)
            .margin_end(24)
            .visible(false)
            .build();
        Rc::new(Saving {
            ui: ui.clone(),
            mode,
            top,
            bar,
            line,
            line_icon,
            line_text,
            review,
            progress,
            working,
            steps,
            rows: RefCell::default(),
            end,
            details,
            details_box,
            reached: Cell::new(true),
            refreshed: Cell::new(false),
            previews: RefCell::default(),
            saved: RefCell::default(),
            unsent: Cell::new(false),
        })
    }

    /// A step starts. Asking GitHub and the snapshots show as the line when they end. Saving
    /// a repo is a row with a spinner. True: shown here.
    pub(crate) fn begin(&self, id: &str) -> bool {
        let Some(name) = id.strip_prefix("save ") else {
            return matches!(id, "fetch" | "snapshot");
        };
        let row = adw::ActionRow::builder()
            .title(repo_title(name, &words(self.mode)))
            .subtitle(words(self.mode).sending)
            .build();
        let spinner = adw::Spinner::new();
        row.add_prefix(&spinner);
        self.steps.append(&row);
        self.rows
            .borrow_mut()
            .insert(name.to_owned(), (row, spinner));
        self.review.set_visible(false);
        self.line.set_visible(false);
        self.progress.set_visible(true);
        true
    }

    /// A step ended. True: shown here.
    pub(crate) fn end(&self, id: &str, outcome: &Outcome) -> bool {
        match id {
            "fetch" => {
                self.reached.set(*outcome == Outcome::Done);
                self.show_line();
                true
            }
            "snapshot" => {
                self.refreshed.set(*outcome == Outcome::Done);
                self.show_line();
                true
            }
            _ => {
                let Some(name) = id.strip_prefix("save ") else {
                    return false;
                };
                if let Some((row, spinner)) = self.rows.borrow().get(name) {
                    row.remove(spinner);
                    let (icon, class) = match outcome {
                        Outcome::Done => ("object-select-symbolic", "success"),
                        _ => ("dialog-warning-symbolic", "warning"),
                    };
                    let image = gtk::Image::from_icon_name(icon);
                    image.add_css_class(class);
                    row.add_prefix(&image);
                    match outcome {
                        Outcome::Failed(why) if why.contains("push") => {
                            self.unsent.set(true);
                            row.set_subtitle(words(self.mode).not_sent_row);
                        }
                        Outcome::Failed(why) if self.mode == Mode::Plain && !is_plain(why) => {
                            // The words are a developer's: a short line here, the rest
                            // with the other details.
                            row.set_subtitle(words(self.mode).save_failed.unwrap_or_default());
                            self.details_box
                                .append(&detail_label(why, &["monospace", "caption"]));
                            self.details.set_visible(true);
                        }
                        Outcome::Failed(why) => row.set_subtitle(&glib::markup_escape_text(why)),
                        _ => {}
                    }
                }
                true
            }
        }
    }

    /// The grey line: asked GitHub, snapshots refreshed. Yellow when GitHub can't be reached.
    fn show_line(&self) {
        let refreshed = if self.refreshed.get() {
            " · snapshots refreshed"
        } else {
            ""
        };
        if self.reached.get() {
            self.line_icon.set_icon_name(Some("object-select-symbolic"));
            self.line_text
                .set_label(&format!("Asked GitHub just now{refreshed}"));
            self.line.set_css_classes(&["dim-label", "caption"]);
        } else {
            self.line_icon
                .set_icon_name(Some("network-offline-symbolic"));
            self.line_text.set_label(words(self.mode).offline);
            self.line.set_css_classes(&["card", "save-offline"]);
        }
        self.line.set_visible(true);
    }

    /// What would be saved: the question, then a group for each repo, a row for each change.
    pub(crate) fn preview(&self, previews: &[Preview]) {
        let count = |p: &Preview| p.changes.len().max(1);
        let total: usize = previews.iter().map(count).sum();
        let w = words(self.mode);
        let plain = self.mode == Mode::Plain;
        let what: Vec<String> = previews.iter().map(|p| what_it_saves(p, &w)).collect();
        let what = what.join(" and ");
        let mut first = what.chars();
        let what: String = first
            .next()
            .map(|c| c.to_uppercase().chain(first).collect())
            .unwrap_or_default();
        let heading = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .build();
        heading.append(
            &gtk::Label::builder()
                .label(
                    match previews.iter().map(|p| p.changes.len()).sum::<usize>() {
                        // Nothing new to commit: only commits saved here before, to send.
                        0 => w.send_title.to_owned(),
                        _ => format!(
                            "Save {total} Change{} to GitHub?",
                            if total == 1 { "" } else { "s" }
                        ),
                    },
                )
                .xalign(0.0)
                .wrap(true)
                .css_classes(["title-1"])
                .build(),
        );
        heading.append(
            &gtk::Label::builder()
                .label(format!(
                    "{what}. Nothing goes to GitHub until you press Save."
                ))
                .xalign(0.0)
                .wrap(true)
                .css_classes(["dim-label"])
                .build(),
        );
        self.review.append(&heading);
        for p in previews {
            self.previews
                .borrow_mut()
                .push((p.name.clone(), !p.changes.is_empty()));
            let n = p.changes.len();
            let group = adw::PreferencesGroup::builder()
                .title(repo_title(&p.name, &w))
                .description(match (n, p.name == "notes") {
                    (0, _) => w.to_send.to_owned(),
                    (1, true) => "1 note".to_owned(),
                    (_, true) => format!("{n} notes"),
                    (1, false) => "1 file".to_owned(),
                    (_, false) => format!("{n} files"),
                })
                .build();
            for c in &p.changes {
                group.add(&change_row(c, p.name == "notes", self.mode));
                if plain {
                    self.details_box
                        .append(&detail_label(&c.name, &["heading"]));
                    self.details_box
                        .append(&detail_label(&c.path, &["monospace", "caption"]));
                    for l in &c.lines {
                        self.details_box.append(&line_label(l));
                    }
                }
            }
            if p.changes.is_empty() {
                group.add(
                    &adw::ActionRow::builder()
                        .title(w.not_sent_title)
                        .subtitle(w.sent_before)
                        .build(),
                );
            }
            self.review.append(&group);
        }
        // The file names and lines every row would have shown, in one place at the bottom.
        self.details
            .set_visible(plain && self.details_box.first_child().is_some());
        self.review.set_visible(true);
    }

    /// The question, in the bar under the page: the dotfiles' message (the notes always get
    /// "Update notes"), Cancel and Save to GitHub.
    pub(crate) fn ask(&self, message: &str, send: impl Fn(Answer) + 'static) {
        // The message is the dotfiles' commit's: none to make, no message.
        let dotfiles = self
            .previews
            .borrow()
            .iter()
            .any(|(n, changed)| n != "notes" && *changed);
        let notes = self
            .previews
            .borrow()
            .iter()
            .any(|(n, changed)| n == "notes" && *changed);
        let w = words(self.mode);
        let entry = gtk::Entry::builder()
            .text(message)
            .hexpand(true)
            .valign(gtk::Align::Center)
            .primary_icon_name("document-edit-symbolic")
            .placeholder_text(w.message_label)
            .tooltip_text(w.message_tip)
            .visible(dotfiles)
            .build();
        entry.update_property(&[gtk::accessible::Property::Label(w.message_label)]);
        let notes_only = gtk::Label::builder()
            .label(if notes {
                "Notes are saved as “Update notes”."
            } else {
                w.sends_saved
            })
            .xalign(0.0)
            .hexpand(true)
            .css_classes(["dim-label"])
            .visible(!dotfiles)
            .build();
        let cancel = gtk::Button::builder()
            .label("Cancel")
            .valign(gtk::Align::Center)
            .css_classes(["pill"])
            .build();
        let save = gtk::Button::builder()
            .label("Save to GitHub")
            .valign(gtk::Align::Center)
            .css_classes(["pill", "suggested-action"])
            .build();
        self.bar.append(&entry);
        self.bar.append(&notes_only);
        self.bar.append(&cancel);
        self.bar.append(&save);
        self.bar.set_visible(true);
        let send = Rc::new(send);
        let bar = self.bar.clone();
        save.connect_clicked(glib::clone!(
            #[strong]
            send,
            #[strong]
            bar,
            #[weak]
            entry,
            move |_| {
                bar.set_visible(false);
                send(Answer::Save(entry.text().to_string()));
            }
        ));
        entry.connect_activate(glib::clone!(
            #[weak]
            save,
            move |_| save.emit_clicked()
        ));
        cancel.connect_clicked(move |_| {
            bar.set_visible(false);
            send(Answer::Cancel);
        });
        save.grab_focus();
    }

    /// dot's line for a saved repo ("notes saved to GitHub: 7d02f1b Update notes"), or that
    /// there's nothing to save. True: shown here.
    pub(crate) fn done(&self, text: &str) -> bool {
        if let Some((name, commit)) = text.split_once(" saved to GitHub: ") {
            if let Some((row, _)) = self.rows.borrow().get(name) {
                if self.mode == Mode::Plain {
                    // Not the commit's hash and subject: it's saved and sent.
                    row.set_subtitle(words(self.mode).saved_to_github.unwrap_or_default());
                } else {
                    row.set_subtitle(&glib::markup_escape_text(commit));
                    row.add_css_class("monospace-subtitle");
                }
            }
            self.saved
                .borrow_mut()
                .push((name.to_owned(), commit.to_owned()));
            return true;
        }
        text.starts_with("Nothing to save")
    }

    /// How it ended, in the middle of the page with its button. False: it didn't get as far
    /// as saving (GitHub had commits first, say): the page's own ending says why.
    pub(crate) fn finish(&self, ok: bool, cancelled: bool) -> bool {
        self.bar.set_visible(false);
        // Not saving any more, however it ended: the repos' rows say how each did.
        self.working.set_visible(false);
        let nothing = self.previews.borrow().is_empty();
        let (icon, class, title, about, button): (_, _, _, _, Option<(&str, bool)>) = if cancelled {
            (
                "dot-cloud-up-symbolic",
                "dim-label",
                "Nothing Was Saved",
                "Your changes are still here, not on GitHub.",
                Some(("Review Again", false)),
            )
        } else if ok && nothing {
            (
                "object-select-symbolic",
                "success",
                "Nothing to Save",
                "Everything is on GitHub already.",
                None,
            )
        } else if ok {
            (
                "object-select-symbolic",
                "success",
                "Everything Is on GitHub",
                "Back on the Overview, it says so too.",
                None,
            )
        } else if self.unsent.get() {
            let (icon, about) = why_unsent(self.reached.get(), &words(self.mode));
            (
                icon,
                "warning",
                "Saved Here, Not on GitHub Yet",
                about,
                Some(("Try Again", true)),
            )
        } else {
            return false;
        };
        self.review.set_visible(false);
        self.line.set_visible(false);
        self.progress.set_visible(false);
        let image = gtk::Image::builder()
            .icon_name(icon)
            .pixel_size(64)
            .css_classes([class])
            .margin_bottom(6)
            .build();
        self.end.append(&image);
        self.end.append(
            &gtk::Label::builder()
                .label(title)
                .wrap(true)
                .justify(gtk::Justification::Center)
                .css_classes(["title-1"])
                .build(),
        );
        self.end.append(
            &gtk::Label::builder()
                .label(about)
                .wrap(true)
                .max_width_chars(60)
                .justify(gtk::Justification::Center)
                .css_classes(["dim-label"])
                .build(),
        );
        // The repos and how each ended: its commit, or why it wasn't sent.
        if !cancelled && self.steps.first_child().is_some() {
            self.progress.remove(&self.steps);
            self.steps.set_margin_top(12);
            self.steps.set_width_request(480);
            self.end.append(&self.steps);
        }
        let (label, suggested) = button.unwrap_or(("Done", false));
        let b = gtk::Button::builder()
            .label(label)
            .halign(gtk::Align::Center)
            .margin_top(12)
            .css_classes(if suggested {
                vec!["pill", "suggested-action"]
            } else {
                vec!["pill"]
            })
            .build();
        let again = button.is_some();
        b.connect_clicked(glib::clone!(
            #[weak(rename_to = ui)]
            self.ui,
            move |_| {
                // Back to the Overview. Review Again and Try Again save once more from there.
                ui.nav.pop();
                if again {
                    ui.start_native(Kind::Push);
                }
            }
        ));
        self.end.append(&b);
        self.end.set_visible(true);
        b.grab_focus();
        true
    }
}

/// Why the commits are still here, with its icon: `reached` is whether GitHub answered when
/// it was asked what's new, just before.
fn why_unsent(reached: bool, w: &SaveWords) -> (&'static str, &'static str) {
    if reached {
        ("dialog-warning-symbolic", w.stopped_about)
    } else {
        ("network-offline-symbolic", w.unsent_about)
    }
}

/// What a repo would save, for the line under the question: "2 notes", "3 files in your
/// dotfiles", "commits in your dotfiles not on GitHub yet".
fn what_it_saves(p: &Preview, w: &SaveWords) -> String {
    let n = p.changes.len();
    let s = if n == 1 { "" } else { "s" };
    match (n, p.name == "notes") {
        (0, true) => w.no_changes_notes.to_owned(),
        (0, false) => w.no_changes_settings.to_owned(),
        (_, true) => format!("{n} note{s}"),
        (_, false) => format!("{n} file{s} {}", w.in_settings),
    }
}

/// A label of the folded Details.
fn detail_label(text: &str, classes: &[&str]) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .selectable(true)
        .css_classes(classes.to_vec())
        .build()
}

/// A changed line, coloured: added, removed, or around them.
fn line_label(l: &str) -> gtk::Label {
    let class = match l.chars().next() {
        Some('+') => "save-add",
        Some('-') => "save-del",
        _ => "dim-label",
    };
    detail_label(l, &["monospace", "caption", class])
}

/// A change: its name, its path, and its counts, and in Developer a row that opens to show its
/// lines when it has them. In Plain only its name and counts: no path, nothing to open
/// (the lines and the file's name are in the Details under the list).
fn change_row(c: &Change, note: bool, mode: Mode) -> gtk::Widget {
    let counts = gtk::Box::builder()
        .spacing(6)
        .valign(gtk::Align::Center)
        .build();
    if c.new {
        counts.append(
            &gtk::Label::builder()
                .label("New")
                .css_classes(["save-new", "caption-heading"])
                .build(),
        );
    }
    if c.gone {
        counts.append(
            &gtk::Label::builder()
                .label("Removed")
                .css_classes(["dim-label", "caption-heading"])
                .build(),
        );
    }
    for (n, sign, class) in [(c.added, "+", "success"), (c.removed, "−", "error")] {
        if n > 0 {
            counts.append(
                &gtk::Label::builder()
                    .label(format!("{sign}{n}"))
                    .css_classes([class, "monospace", "caption-heading"])
                    .build(),
            );
        }
    }
    let icon = gtk::Image::from_icon_name(if note {
        "document-edit-symbolic"
    } else if c.path.starts_with("setup/") {
        "preferences-system-symbolic"
    } else {
        "text-x-generic-symbolic"
    });
    let subtitle = if mode == Mode::Plain {
        "".into()
    } else {
        glib::markup_escape_text(&c.path)
    };
    let title = glib::markup_escape_text(&shown_name(&c.name, note, mode));
    if c.lines.is_empty() || mode == Mode::Plain {
        let row = adw::ActionRow::builder()
            .title(title)
            .subtitle(subtitle)
            .build();
        row.add_prefix(&icon);
        row.add_suffix(&counts);
        return row.upcast();
    }
    let row = adw::ExpanderRow::builder()
        .title(title)
        .subtitle(subtitle)
        .build();
    row.add_prefix(&icon);
    row.add_suffix(&counts);
    let lines = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .margin_top(8)
        .margin_bottom(8)
        .margin_start(12)
        .margin_end(12)
        .build();
    for l in &c.lines {
        lines.append(&line_label(l));
    }
    row.add_row(&lines);
    row.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dot_core::plain::is_plain;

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
