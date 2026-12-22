//! dot's commands: one table for the help, the window, tab completion and the website
//! (site/commands.json, from `dot commands --json`).

use crate::style::Style;
use serde::Serialize;

/// One of dot's commands.
#[derive(Debug, Serialize)]
pub struct Command {
    pub name: &'static str,
    /// What it takes, as the help shows it: `[message]`, `[--apps]`, or empty for nothing.
    pub args: &'static str,
    /// Which group it's listed in: an id from [`GROUPS`].
    pub group: &'static str,
    /// Its name in the window (and the bash menu). Empty: not there.
    pub label: &'static str,
    /// What it does, in one line.
    pub what: &'static str,
    /// `dot help <name>`: what it does in more detail, with examples (no newline at the end).
    pub help: &'static str,
    /// What tab completes after it, besides --help.
    #[serde(skip)]
    pub completes: &'static [&'static str],
}

/// The groups the commands are listed in, in order: (id, title).
pub const GROUPS: &[(&str, &str)] = &[
    ("daily", "Everyday"),
    ("setup", "Set up and repair"),
    ("other", "More"),
];

/// Old names, and what to type now.
pub const MOVED: &[(&str, &str)] = &[("notes", "dot push"), ("status", "dot")];

pub const COMMANDS: &[Command] = &[
    Command {
        name: "push",
        args: "[message]",
        group: "daily",
        label: "Save to GitHub",
        what: "Save this computer's settings and your notes to GitHub",
        help: "\
Refreshes the snapshots in setup/ (apps, extensions, dock, desktop settings), shows what
will be saved, and asks before committing and pushing. Your Obsidian notes go too. The
secret check runs before each commit. If GitHub has commits this computer doesn't, it
stops and asks you to dot pull first.

  dot push                 the message says what changed (\"Update desktop settings\")
  dot push \"Add Steam\"     your own message (for ~/code/github/dotfiles, and notes get \"Update notes\")
  dot push --dry-run, -n   only show what would be saved
  dot push --yes, -y       don't ask
  dot push --no-snapshot   save only what's changed, without refreshing the snapshots first",
        completes: &["--dry-run", "--yes", "--no-snapshot"],
    },
    Command {
        name: "pull",
        args: "",
        group: "daily",
        label: "Get changes",
        what: "Get what you saved on another computer, and apply it here",
        help: "\
Gets the commits saved from another computer, for ~/code/github/dotfiles and your notes, and lists
them. It only fast-forwards: it never merges or overwrites anything. Then it offers to
apply them (dot install), and dot apps if the app lists changed.

  dot pull
  dot pull --yes, -y       apply without asking",
        completes: &["--yes"],
    },
    Command {
        name: "check",
        args: "",
        group: "daily",
        label: "Health check",
        what: "Check this computer against ~/code/github/dotfiles, and offer to fix problems",
        help: "\
Checks links, tools, apps, extensions, firewall, signing, backups and unsaved changes.
Each problem says what fixes it. If there are any, it offers to fix them one by one,
asking before each (Enter = yes). Saving to GitHub comes last, after refreshing the
snapshots, and is the one where Enter means no: type y to push. Nothing changes unless
you say yes.

  dot check
  dot check --fix          go straight to the fixes",
        completes: &["--fix"],
    },
    Command {
        name: "edit",
        args: "",
        group: "daily",
        label: "Open in VS Code",
        what: "Open ~/code/github/dotfiles in VS Code",
        help: "Opens ~/code/github/dotfiles in VS Code (or $VISUAL / $EDITOR without it).",
        completes: &[],
    },
    Command {
        name: "cd",
        args: "",
        group: "daily",
        label: "",
        what: "Go to ~/code/github/dotfiles in this terminal",
        help: "Works from the dot() function in ~/.bashrc, since a script can't change your terminal's folder.",
        completes: &[],
    },
    Command {
        name: "install",
        args: "",
        group: "setup",
        label: "Configs and desktop",
        what: "Config links, fonts, Flatpaks, extensions, desktop settings",
        help: "\
Sets up config links, fonts, Flatpak apps, GNOME extensions, desktop and app
settings, the secret check and the weekly reminder. Safe to run again.

  dot install
  dot install --yes        yes to every question",
        completes: &["--yes"],
    },
    Command {
        name: "apps",
        args: "",
        group: "setup",
        label: "Apps and firewall",
        what: "Apps, NVIDIA driver, weekly updates, firewall",
        help: "\
Installs apps from their makers' sources, the NVIDIA driver, weekly updates and
the firewall. Safe to run again.

  dot apps
  dot apps --yes           yes to every question",
        completes: &["--yes"],
    },
    Command {
        name: "ssh",
        args: "",
        group: "setup",
        label: "SSH and signing",
        what: "SSH key for this computer, and signed (Verified) commits",
        help: "An SSH key for this computer on GitHub, and signed commits (one approval in the browser).",
        completes: &[],
    },
    Command {
        name: "upgrade",
        args: "",
        group: "setup",
        label: "After an Ubuntu upgrade",
        what: "Put things back after upgrading Ubuntu to a new release",
        help: "After upgrading Ubuntu (26.04 -> 28.04): switches the apps' update sources back on and puts everything back.",
        completes: &[],
    },
    Command {
        name: "fresh",
        args: "",
        group: "setup",
        label: "",
        what: "Set up a freshly installed Ubuntu from scratch",
        help: "Sets up a freshly installed Ubuntu, from the clock to the apps. bootstrap.sh starts it on a new computer.",
        completes: &[],
    },
    Command {
        name: "vm",
        args: "[action]",
        group: "other",
        label: "",
        what: "Test the setup like a new laptop, in a GNOME Boxes virtual machine",
        help: "\
Runs scripts/test-vm.sh: a fresh Ubuntu 26.04 in a GNOME Boxes virtual machine (made
once, about 15 minutes, then kept as a snapshot), the website's command for what's on
GitHub (push first), the restart it ends with, then dot check. Nothing to click. It
passes if the setup finishes and dot check finds only what a new laptop does by hand
(signed commits, the notes, Backups, Brave's extensions). About 10 minutes.

  dot vm                   test (makes the fresh Ubuntu first, if there isn't one)
  dot vm --no-cache        test, downloading everything again (normally the packages from
                           earlier tests are reused from a cache disk: faster, same setup)
  dot vm open              show the machine in Boxes (user tester, password dotfiles)
  dot vm create            make the fresh Ubuntu again (a new Ubuntu ISO, say)
  dot vm delete            remove the machine, its disk and the download cache
  DOTFILES_CHOICES='terminal desktop' dot vm    what you'd pick on the website",
        completes: &["open", "create", "delete", "--no-cache"],
    },
    Command {
        name: "help",
        args: "[command]",
        group: "other",
        label: "",
        what: "List the commands, or explain one",
        help: "  dot help push            what dot push does",
        completes: &[],
    },
];

/// The command called `name`.
pub fn find(name: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.name == name)
}

/// The commands in one group, in order.
pub fn in_group(group: &str) -> impl Iterator<Item = &'static Command> {
    COMMANDS.iter().filter(move |c| c.group == group)
}

/// What to type now for an old name.
pub fn moved(name: &str) -> Option<&'static str> {
    MOVED
        .iter()
        .find(|(old, _)| *old == name)
        .map(|(_, new)| *new)
}

/// `dot help`: every command, by group.
pub fn usage(s: &Style) -> String {
    let mut out = format!(
        "\n{}{}dot{}: your dotfiles in one command\n",
        s.acc, s.b, s.n
    );
    for (id, title) in GROUPS {
        out += &format!("\n{}{title}{}\n", s.b, s.n);
        for c in in_group(id) {
            let usage = if c.args.is_empty() {
                c.name.to_owned()
            } else {
                format!("{} {}", c.name, c.args)
            };
            out += &format!("  {}{usage:<20}{} {}\n", s.acc, s.n, c.what);
        }
    }
    out += &format!(
        "\n{}dot alone opens the window. dot help <command> explains one, with examples.{}\n\n",
        s.dim, s.n
    );
    out
}

/// `dot help <name>`: one command's help.
pub fn details(c: &Command, s: &Style) -> String {
    let args = if c.args.is_empty() {
        String::new()
    } else {
        format!(" {}", c.args)
    };
    format!(
        "\n{}{}dot {}{args}{}\n{}\n\n{}\n\n",
        s.acc, s.b, c.name, s.n, c.what, c.help
    )
}

/// What a mistyped command was probably meant to be: every command it starts ("dot push or
/// dot pull"), else the closest one with 2 typos at most.
pub fn suggest(word: &str) -> Option<String> {
    let starts: Vec<String> = COMMANDS
        .iter()
        .filter(|c| c.name.starts_with(word))
        .map(|c| format!("dot {}", c.name))
        .collect();
    if !starts.is_empty() {
        return Some(starts.join(" or "));
    }
    let (best, d) = COMMANDS
        .iter()
        .map(|c| (c.name, distance(word, c.name)))
        .min_by_key(|(_, d)| *d)?;
    (d < 3).then(|| format!("dot {best}"))
}

/// How many letters to add, remove or change to turn `a` into `b`.
pub fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != *cb);
            cur.push((prev[j + 1] + 1).min(cur[j] + 1).min(prev[j] + cost));
        }
        prev = cur;
    }
    prev[b.len()]
}

/// `dot commands --json`: the table for the website (scripts/build-site.py reads it from
/// site/commands.json).
pub fn json() -> String {
    #[derive(Serialize)]
    struct Group {
        id: &'static str,
        title: &'static str,
    }
    #[derive(Serialize)]
    struct Moved {
        old: &'static str,
        new: &'static str,
    }
    #[derive(Serialize)]
    struct Table {
        groups: Vec<Group>,
        commands: &'static [Command],
        moved: Vec<Moved>,
    }
    let table = Table {
        groups: GROUPS
            .iter()
            .map(|&(id, title)| Group { id, title })
            .collect(),
        commands: COMMANDS,
        moved: MOVED.iter().map(|&(old, new)| Moved { old, new }).collect(),
    };
    serde_json::to_string_pretty(&table).expect("the table serializes") + "\n"
}

/// `dot commands --bash-completion`: tab completion for bash. The .deb installs it as
/// /usr/share/dotfiles/dot.bash-completion (packaging/dot.bash-completion), and .bashrc
/// loads it: not bash-completion's own folder, whose "dot" is Graphviz's.
pub fn bash_completion() -> String {
    let names: Vec<&str> = COMMANDS.iter().map(|c| c.name).collect();
    let mut cases = String::new();
    for c in COMMANDS.iter().filter(|c| !c.completes.is_empty()) {
        let words = c.completes.join(" ");
        cases += &format!("      {}) words=\"{words} --help\" ;;\n", c.name);
    }
    format!(
        r#"# shellcheck shell=bash
# Tab completion for dot: its commands, the command after `dot help`, and each command's
# options. Made by `dot commands` from its table (crates/dot-core/src/commands.rs): don't
# edit it here. The .deb installs it as /usr/share/dotfiles/dot.bash-completion, and .bashrc
# loads it.
_dot() {{
  local cur="${{COMP_WORDS[COMP_CWORD]}}" words="" cmds="{cmds}"
  if [ "$COMP_CWORD" = 1 ]; then words="$cmds"
  else
    case "${{COMP_WORDS[1]}}" in
      help) [ "$COMP_CWORD" = 2 ] && words="$cmds" ;;
{cases}      *) words="--help" ;;
    esac
  fi
  mapfile -t COMPREPLY < <(compgen -W "$words" -- "$cur")
}}
complete -F _dot dot
"#,
        cmds = names.join(" "),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_is_in_a_group_and_named_once() {
        for c in COMMANDS {
            assert!(GROUPS.iter().any(|(id, _)| *id == c.group), "{}", c.name);
            assert_eq!(COMMANDS.iter().filter(|o| o.name == c.name).count(), 1);
            assert!(!c.help.ends_with('\n'), "{}", c.name);
        }
    }

    mod invariants {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #![proptest_config(crate::cases(512))]
            /// Invariant: `distance` is a distance (edits from one word to the other): none
            /// only between the same words, the same both ways, never more than going
            /// through a third word, and between the difference in length and the longer
            /// length.
            #[test]
            fn distance_is_a_distance(a in "[a-dé]{0,7}", b in "[a-dé]{0,7}", c in "[a-dé]{0,7}") {
                let (ab, ba) = (distance(&a, &b), distance(&b, &a));
                let len = |s: &str| s.chars().count();
                prop_assert_eq!(ab, ba);
                prop_assert_eq!(ab == 0, a == b);
                prop_assert!(ab <= distance(&a, &c) + distance(&c, &b));
                prop_assert!(ab >= len(&a).abs_diff(len(&b)) && ab <= len(&a).max(len(&b)));
            }

            /// Invariant: a suggestion only ever names commands dot has, every one that starts
            /// with what was typed, or else the closest, fewer than 3 edits away.
            #[test]
            fn suggestions_are_real_commands(word in "[a-z]{1,9}") {
                let Some(s) = suggest(&word) else {
                    prop_assert!(COMMANDS.iter().all(|c| !c.name.starts_with(&word) && distance(&word, c.name) >= 3));
                    return Ok(());
                };
                let named: Vec<&str> = s.split(" or ").map(|n| n.strip_prefix("dot ").unwrap()).collect();
                prop_assert!(named.iter().all(|n| find(n).is_some()), "{}", s);
                let starting: Vec<&str> = COMMANDS.iter().map(|c| c.name).filter(|n| n.starts_with(&word)).collect();
                if starting.is_empty() {
                    prop_assert_eq!(named.len(), 1);
                    let best = COMMANDS.iter().map(|c| distance(&word, c.name)).min().unwrap();
                    prop_assert!(distance(&word, named[0]) == best && best < 3);
                } else {
                    prop_assert_eq!(named, starting);
                }
            }
        }
    }

    #[test]
    fn a_typo_gets_the_closest_command() {
        assert_eq!(suggest("psuh").as_deref(), Some("dot push"));
        assert_eq!(suggest("chek").as_deref(), Some("dot check"));
        assert_eq!(suggest("instal").as_deref(), Some("dot install"));
    }

    #[test]
    fn a_start_that_fits_several_lists_them() {
        assert_eq!(suggest("pu").as_deref(), Some("dot push or dot pull"));
    }

    #[test]
    fn nothing_close_no_suggestion() {
        assert_eq!(suggest("zzzzz"), None);
    }

    #[test]
    fn distance_counts_edits() {
        assert_eq!(distance("kitten", "sitting"), 3);
        assert_eq!(distance("push", "push"), 0);
        assert_eq!(distance("", "abc"), 3);
    }

    #[test]
    fn only_commands_with_a_label_are_in_the_window() {
        let setup: Vec<&str> = in_group("setup")
            .filter(|c| !c.label.is_empty())
            .map(|c| c.name)
            .collect();
        assert_eq!(setup, ["install", "apps", "ssh", "upgrade"]);
    }

    #[test]
    fn old_names_say_what_replaced_them() {
        assert_eq!(moved("notes"), Some("dot push"));
        assert_eq!(moved("push"), None);
    }
}
