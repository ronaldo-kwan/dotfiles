# Plain and Developer modes for the dot window

Date: 2026-12-18. Status: design, waiting for approval.

## Why

The dot window was written by and for its developer. Health titles name config files and
tools ("Claude Code credits itself in commits (~/.claude/settings.json)"), one row lists every
missing link's path, and the Overview has buttons only a developer needs (VS Code, GitHub).
But the README and the website invite other people to set up their computers with these
dotfiles, and they then open the same window.

So the window gets two modes, picked with a toggle: **Plain**, for anyone, and **Developer**,
which is the window as it is today. Plain changes both the words and what's shown.

## Goals

- Someone who set up from the website can read every page of the window, not only Health,
  without knowing what a dotfile, a package, a commit or a path is.
- The developer loses nothing: Developer mode is today's window, word for word.
- Both modes always agree on how many things need attention.

## Non-goals

- The terminal. `dot check` and every other command keep today's technical wording in
  either mode. The toggle is the window's only.
- A welcome or first-run page (considered, not wanted for now).
- Rewording the Fix All page's step questions: they're already plain ("Install ONLYOFFICE?").
- Translating the window into other languages.

## Anti-goals (a failure even if it works)

- Plain mode saying "Everything is set up" while Developer mode shows a problem.
- A check whose plain wording quietly falls back to the technical text with nothing to
  catch it.
- Developer mode looking or reading any different from today.

## Approaches considered

1. **Both wordings next to each check (picked).** Each check in `dot-core/src/check.rs`
   reports a plain title, a details text and a "developer only" flag beside its technical
   title. The window shows whichever the mode asks for; the terminal prints the technical one
   as now. A test requires the plain title on every row.
   Trade-off: touches every place that reports a check (69 calls), but the wordings
   can't drift apart and a new check can't forget its plain title.
2. **A table in the window.** `check.rs` untouched; `dot-gui` maps technical titles to plain
   ones. Rejected: many titles are built at run time with file and package names in them
   ("snapshots out of date: gnome-extension-settings.dconf"), so the table would match
   patterns, and a new or changed check would show technical text in Plain mode with no test
   noticing.
3. **Use the existing "why it matters" sentence as the plain title.** Rejected: those say the
   consequence ("Without it, the icons in the terminal show as empty boxes."), not what's
   wrong or what Fix does.

The user picked approach 1.

## Decided with the user

- **The toggle** lives in the main menu (☰ on the sidebar's header bar), on its own line under
  the Follow System / Light / Dark circles: two choices, **Plain** and **Developer**.
- **Kept per computer**, like the light/dark choice.
- **Default: Plain.** The developer sets Developer once on each of their computers.
- **Words and what's shown** both change in Plain mode (not words only).
- **What Plain hides or changes:**

  | Where | Developer (today) | Plain |
  |---|---|---|
  | Overview | Round buttons Apps, Add-ons, Health, VS Code, GitHub | Apps, Add-ons, Health |
  | Add-ons | GNOME Extensions; Codecs, Fonts and Sounds; Command-Line Tools | No Command-Line Tools |
  | App details dialog | Package (monospace), version, size, source | No Package row |
  | Health section names | Config links, Terminal tools, Apps and system jobs, … | Plain names (below) |
  | Health rows | Technical title, paths in it | Plain title; technical title and paths under Details |
  | Health checks | Includes the developer tools (the "dev" choice: Rust, GTK, cargo-deb) | Those are hidden |
  | Every other page | As today | Plain too (see "Every other page" below) |

- **Every page, not only the table's.** After the builder check the user chose that Plain
  covers the whole window: the Overview's sentences, Save to GitHub, the pages a Fix or Set Up
  button opens, the app details dialog and the Apps page's headings, as well as the above.

- **Kept in both modes:** Keyboard Shortcuts and About in the menu, search, and every
  non-developer check (a missing config link breaks anyone's setup, so it's reworded, not
  hidden).
- **A hidden problem still counts.** In Plain mode, when developer-only checks fail, Health
  shows one quiet row at the bottom of Needs You: "1 developer item needs you", with a
  **Show in Developer Mode** button that flips the toggle to Developer. No row when none fail.

## The design

### The setting

- Kept in `~/.config/dotfiles/mode`, next to `appearance` (`crates/dot-gui/src/style.rs` is
  the model to copy). The file says `developer`; no file, or anything else, means Plain.
  *(My call: no file = the default, as `appearance` does.)*
- Read once when the window opens and held on the window's `Ui`; changing it writes the file
  and redraws every page at once, without running the health check again.
  *(My call: switching should feel instant.)*
- The control is a two-button toggle group (libadwaita's `adw::ToggleGroup`, available in the
  1.9 the app builds against), added to the menu's custom "style" item, under the circles.
  *(My call: it matches how GNOME apps show a two-way choice, and sits with the other look
  setting.)*

### What each check reports (dot-core)

`Event::Check` (`crates/dot-core/src/ui.rs`) gains three fields:

- `plain: String`: the plain title. Required for every row, ✔, ℹ and ✘ alike, because a
  picked Health tile lists all its checks, not only problems.
- `details: Option<String>`: what Plain moves under Details: the paths, package names or
  command output that today sits in the title (for `missing()`, the list of missing items).
- `dev: bool`: true for checks only a developer needs.

`Found`'s methods in `check.rs` (`ok`, `info`, `bad`, `optional`, `missing`) take the plain
title alongside the technical one. The terminal's printing (`ui.rs`, and `crates/dot/src/term.rs`)
keeps using `text` and ignores the new fields.

**Which checks are `dev`:** the ones for the "dev" choice (`e.choice == "dev"` in check.rs's
apps loop, which covers the dev packages, Rust's version against `rust-version` and
cargo-deb). *(My call: the flag follows the existing "dev" choice, so the list can't drift
from what `dot apps` treats as developer tools.)*

**Tests**, alongside the one that keeps `why` sentences capitalised and short:

- every `Event::Check` the check sends has a non-empty `plain`, capitalised, under 80
  characters;
- no `plain` contains `~`, `/`, `.conf`, `.json` or a backtick (paths and file names belong
  in `details`);
- in Developer mode, Health shows exactly today's text (a test on `health.rs`'s `sections()`
  with a mode argument).

### The window (dot-gui)

**Health** (`health.rs`):
- Plain: a row's title is `plain`; its subtitle is the section and `why`, as now; a
  **Details** expander under it shows the technical title and `details`. Developer: as today.
- Plain hides `dev` rows from Needs You and from the tile lists. If any hidden `dev` row is a
  problem, the quiet row goes at the bottom of Needs You, and also at the bottom of that
  section's list when its tile is picked.
- **Every number is the same in both modes**: the headline ("20 Things Need You"), the line
  under it ("27 of 47 checks are fine"), each tile's score, and the sidebar badge all count
  the hidden rows too. *(My call: the user's rule was that both modes agree; counting the
  hidden rows everywhere is the simplest way to keep that true.)*
- Section names in Plain *(my calls, to be checked when built)*:

  | Today | Plain |
  |---|---|
  | The dot app | This App |
  | Config links | Your Settings Files |
  | Terminal tools | Terminal |
  | Apps and system jobs (dot apps) | Apps |
  | Flatpaks and extensions | Flathub Apps and Extensions |
  | Typography | Fonts |
  | Obsidian, safety, backups and reminder | Notes, Safety and Backups |
  | Saved settings | Saved to GitHub |

  These live in the window (`words.rs`): there are eight, fixed in code, so a table is safe
  here. A test fails if `check.rs` gains a section with no plain name.

**Fixes with no button.** Some problems carry a "Fix: <command>" line in their subtitle
instead of a button (`health.rs` `row()`): `Fix::Tools`, `GhKeys`, `Restart`, `NvidiaKernel`
and `BraveExt`. In Plain, that line becomes a plain instruction ("Restart the computer", "Open
a terminal and type the command under Details"), and the command itself goes under Details.
dot-core gets a `plain_hint()` beside `hint()` in `check.rs`, with a test that every `Fix`
has one. *(My call: there are five, so plain instructions are cheap, and moving the command
out of sight with nothing in its place would leave a Plain user no way to fix it.)*

**Fix All** (`fixing.rs`, `native.rs`): where it lists the problems a step fixes, Plain shows
their `plain` titles. Its step questions are unchanged. A hidden developer problem fixed by
the same step (the developer tools are fixed by `Fix::Apps`, like every missing app) isn't
listed by name; the step's list ends with a quiet line, "and 1 developer item", so the step
never installs something it didn't mention. If the developer item is the step's only
problem, the step shows that line alone. The "N of M Fixed" sums stay as today.
*(My call: it follows the user's rule that Plain hides developer detail but never hides that
something is there.)* The folded "What the Check Found" list on that page follows the same
rules as Health's rows.

**Overview** (`overview.rs`): Plain leaves out the VS Code and GitHub round buttons. Their
keyboard shortcuts, if any, go with them in Plain, also from the Keyboard Shortcuts window.

**Add-ons** (`apps_page.rs`): Plain leaves out the Command-Line Tools packages
(`Category::Tools` in `dot-core/src/applist.rs`), under both Filter choices (Category and
From), and from the page's search.

**App details** (`details.rs`): Plain leaves out the Package row. The same goes for any other
row whose value is shown in monospace (an id rather than a name), such as an extension's UUID.

**Search Everything** (sidebar): in Plain it searches what Plain shows (plain titles,
visible apps); it doesn't find hidden `dev` checks, command-line tools, or the VS Code and
GitHub actions.

### Every other page

The rule everywhere: in Plain, no file paths, package names, commands, commit hashes or
command output on screen; where today's page shows them, Plain either says it in plain words
or puts it under a folded **Details**. The app's own name, "Dotfiles", stays: it's a name.
The wordings below are *my calls*, to be read again in the window when built.

**Overview** (`overview.rs`):

| Today | Plain |
|---|---|
| Your dotfiles and notes are saved | Your settings and notes are saved |
| N new commits for your dotfiles (and the like) | N new changes from your other computers |
| Couldn't reach GitHub: what you see is what this computer last heard | Couldn't reach GitHub, so this may be out of date |

Every Overview sentence that says "dotfiles" or "commits" gets a Plain version; these three
are the examples.

**Save to GitHub** (`saving.rs`):
- The rows by friendly name ("Default apps", from `git::change_name`) stay, with their counts.
- Plain doesn't open a row to its changed lines; the coloured lines and file paths go under
  one folded Details at the bottom of the list.
- Commit hashes in subtitles ("monospace-subtitle") are left out in Plain.
- The message bar stays, labelled "Describe This Save" in Plain (the message is still the
  commit message).
- "Commits not on GitHub yet" → "Changes saved here, not sent yet"; "Committed on this
  computer; not sent to GitHub" → "Saved on this computer; not sent to GitHub yet".

**The pages a Fix or Set Up button opens** (`native.rs`, the Install, Apps, Pull, Upgrade and
Fix runs):
- Step names come from `Event::Plan` and `Event::Begin`'s `label`. Both gain an optional plain
  label in dot-core (`Begin { id, label, plain: Option<String> }`; `Plan` carries pairs), and
  Plain shows it when there is one. The terminal keeps the technical one. A test requires a
  plain label for every step the window can run.
- `Event::Line` and `Event::Output` (what a step changed, a command's own output) go under a
  folded Details for each step in Plain, instead of showing as they arrive.
- `Event::Hint`s that are a command (they start with "dot " or "sudo ") go under Details too,
  with the step's plain outcome shown instead.
- The Fix All page's folded "What the Check Found" follows Health's row rules.

**App details dialog** (`details.rs`):
- Rows shown in monospace (Package, ID) are left out.
- "Get it: saved in setup/apt-packages.txt" (and the flatpaks and extensions ones) → "New
  computers: get it too"; "Get it: dot apps installs it" → "New computers: installed for you".
- "…, as a .deb" is dropped from Comes From ("Ubuntu's Repositories").
- "(apt)" and "(flatpak update)" are dropped from Updates.
- The details tests (`details.rs`, near line 447) gain a Plain case next to today's.

**Apps and Add-ons, Filter: From** (`apps_page.rs`): the headings' notes naming a file
("setup/gnome-extensions.txt") are left out in Plain.

**Anywhere else:** the builder searches `dot-gui/src` for strings containing `setup/`, `~/`,
`.txt`, `.json`, `.deb`, `apt`, `dconf`, `commit` and "dotfiles", and gives each a Plain
version or puts it under Details, following the rule above. A test runs over the window's
Plain strings that can be listed (section names, step labels, plain titles, details rows) and
fails on those words.

## Left to the builder

- The exact plain title for each of the ~69 checks. Write them in the style of the existing
  `why` sentences and the Fix All questions: plain, short, saying what's wrong (for a
  problem) or what's fine (for a ✔).
- How the Details expander looks (a `gtk::Expander` or an `adw::ExpanderRow`), as long as
  Developer rows look exactly as today.
- Updating `docs/maintenance.md` ("The dot window") with a sentence on the two modes.
- Checking the result in `scripts/see-window.sh`, both modes, light and dark.
