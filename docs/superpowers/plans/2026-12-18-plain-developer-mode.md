# Plain and Developer Modes Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Plain/Developer toggle in the dot window's main menu; Plain (the default) shows every page in plain words and hides what only a developer needs, while Developer is today's window unchanged.

**Architecture:** dot-core gains a plain-words checker (`plain.rs`) and plain wording carried on its events (`Event::Check`, `Event::Fixing`, step names), so each wording sits next to the code that makes it. dot-gui keeps the mode in `~/.config/dotfiles/mode` (like `style.rs` keeps the look), holds it on `Ui`, and each page picks its words from it and redraws when it changes. The terminal ignores every new field.

**Tech Stack:** Rust 2024 (Ubuntu 26.04's rustc, `rust-version = "1.93"`), GTK 4.22 (`gtk4` 0.11, `gnome_50`), libadwaita 1.9 (`libadwaita` 0.9, `v1_9`, which has `adw::ToggleGroup`).

**Spec:** `docs/superpowers/specs/2026-12-18-plain-developer-mode-design.md`. Read it first; this plan argues from it.

## Global Constraints

- **Developer mode is today's window, word for word.** Every existing test keeps passing unchanged, except where a struct literal must gain the new fields.
- **The terminal doesn't change.** `dot check` and every command print exactly what they print today (`crates/dot/src/term.rs`, `ui.rs`'s printing use `text`/`label` only).
- **Every number is the same in both modes:** Health's headline, the "N of M checks are fine" line, tile scores and the sidebar badge count hidden developer rows too.
- **Plain never shows** `~`, `/`, a backtick, `.conf`, `.json`, `.txt`, `.deb`, `dconf`, `sudo`, `dotfiles` (lower case; the app name "Dotfiles" is fine), `commit`, the word `apt`, or a command starting with `dot `.
- **Plain hides, never silently:** a hidden developer problem always shows as a quiet row/line saying it's there.
- Titles and buttons use GNOME header capitals through `words::title`; sentences start with a capital.
- `unsafe_code = "forbid"`; `bash scripts/lint.sh` (rustfmt, clippy) and `bash scripts/test-rust.sh` pass after every task.
- **Commits:** the user's own rule: never `git commit` or `git push`. Each task ends with the changes left in the working tree and `git diff --stat` reported.

## Review Focus

1. **Switching mode while Health is still checking.** Expected: the check finishes and shows in the mode chosen last; no events lost, no second check started. Held by structure and checked in the window in Task 3.
2. **The only problem is a developer one.** Expected in Plain: headline "1 Thing Needs You", Needs You holds just the quiet row, Fix All's step lists only "And 1 developer item". Tests in Tasks 3 and 4.
3. **The mode file is odd:** `Developer` capitalised, trailing spaces or newline, empty, unreadable. Expected: case and spaces ignored; anything else is Plain. Test in Task 1.
4. **Searching, then switching mode.** Expected: the results are worked out again, so a hidden check or command-line tool disappears from them at once. Test in Task 6.
5. **A command page is open when the mode changes.** Expected: the open page keeps the mode it opened with (it's a run in progress; redrawing it mid-question would move the buttons); the next page opened uses the new mode. Checked in the window in Task 5.

---

### Task 1: The mode setting, the toggle, and the plain-words checker

**Files:**
- Create: `crates/dot-core/src/plain.rs` (add `pub mod plain;` to `crates/dot-core/src/lib.rs`)
- Create: `crates/dot-gui/src/mode.rs` (add `mod mode;` to `crates/dot-gui/src/lib.rs`)
- Modify: `crates/dot-gui/src/lib.rs` (`Ui`, `main_menu`), `crates/dot-gui/src/health.rs` (`redraw`)

**Interfaces:**
- Produces: `dot_core::plain::is_plain(text: &str) -> bool`
- Produces: `mode::Mode { Plain, Developer }` (`Copy`, `PartialEq`, `Debug`, `Default` = `Plain`), `mode::file(home: &Path) -> PathBuf`, `mode::read(home: &Path) -> Mode`, `mode::write(home: &Path, mode: Mode) -> std::io::Result<()>`, `mode::switcher(now: Mode, on_change: impl Fn(Mode) + 'static) -> adw::ToggleGroup`
- Produces: `Ui::mode(&self) -> Mode`, `Ui::set_mode(self: &Rc<Self>, mode: Mode)` (writes the file, sets the cell, calls each page's redraw), `Health::redraw(self: &Rc<Self>)` (renders again from the stored `sections`, without checking again)

- [ ] **Step 1: Write the failing tests**

In `plain.rs`:
```rust
#[test]
fn plain_words_pass() {
    assert!(is_plain("Your settings and notes are saved"));
    assert!(is_plain("Dotfiles 3.11.0"));
    assert!(is_plain("Adapt the app to you"));      // "apt" inside a word is fine
}
#[test]
fn technical_words_fail() {
    for t in ["~/.bashrc", "setup/apt-packages.txt", "settings.json", "a .deb", "dconf",
              "sudo apt install bat", "Your dotfiles", "3 new commits", "Run `x`",
              "dot push", "Install it with apt"] {
        assert!(!is_plain(t), "{t}");
    }
}
```
In `mode.rs` (with `tempfile::tempdir()` as the home):
```rust
#[test] fn no_file_is_plain()            // read == Mode::Plain
#[test] fn developer_file_is_developer() // "developer\n" and "  Developer \n" both -> Developer
#[test] fn anything_else_is_plain()      // "", "dark", "plain" -> Plain
#[test] fn plain_removes_the_file()      // write(Developer) then write(Plain): file absent, read == Plain
#[test] fn developer_round_trips()       // write(Developer): file says "developer\n", read == Developer
```

- [ ] **Step 2: Run them and see them fail**

Run: `cargo test -p dot-core plain:: && cargo test -p dot-gui mode::`
Expected: FAIL (modules don't exist).

- [ ] **Step 3: Implement `is_plain` and `mode.rs`**

`is_plain`: false if the text contains any of `~ / ` + backtick, `.conf .json .txt .deb dconf sudo dotfiles commit` (case-sensitive), the whole word `apt` (split on non-letters), or a word `dot` followed by a space and a lower-case word at the start or after a space. `mode::read` trims and compares case-insensitively to `developer`. `mode::write(Plain)` removes the file (missing is fine), as `style::write("system")` does. Copy `style.rs`'s doc-comment style.

- [ ] **Step 4: The toggle and `Ui::set_mode`**

`mode::switcher` builds an `adw::ToggleGroup` with two `adw::Toggle`s named `plain` / `developer`, labels "Plain" / "Developer", the active one from `now`; on change it calls `on_change`. In `Ui::main_menu`, put it in the same custom "style" item, under `style::switcher`'s circles (a vertical `gtk::Box` holding both). `Ui` gains `mode: Cell<Mode>`, read with `mode::read(&paths.home)` in `Ui::new`. `set_mode` writes the file (on failure: a toast, "Couldn't keep the choice", and the mode still changes for this run), sets the cell, then calls `overview.apply_mode()`, `apps_page.render()` (make it `pub(crate)`), `health.redraw()` and re-runs the current search. For now `Overview::apply_mode` can be an empty method; Task 6 fills it.

- [ ] **Step 5: Run the tests and lint**

Run: `bash scripts/test-rust.sh && bash scripts/lint.sh`
Expected: all pass. Then `bash scripts/see-window.sh`: the menu shows Plain / Developer under the circles, Plain picked; picking Developer writes `~/.config/dotfiles/mode` in the scratch home.

- [ ] **Step 6: Leave uncommitted;** report `git diff --stat`.

---

### Task 2: Plain wording on every check (dot-core)

**Files:**
- Modify: `crates/dot-core/src/ui.rs` (`Event::Check`), `crates/dot-core/src/check.rs` (`Found` and all 69 calls), and every struct literal of `Event::Check` (check.rs test near line 2577; `crates/dot-gui/src/health.rs` tests near 720 and 758)

**Interfaces:**
- Consumes: `dot_core::plain::is_plain`
- Produces: `Event::Check { mark, text, why, fix, plain: String, plain_fix: Option<String>, dev: bool }`. `text` stays the technical title (it's what Plain shows under Details, so no separate details field is needed: today's title already holds the paths and lists).
- Produces: `Found::ok(&self, text: impl Into<String>, plain: &str)`, `info(&self, text, plain: &str)`, `bad(&mut self, text, plain: impl Into<String>, why: &str, fix: Option<Fix>)`, `optional(&self, text, plain: &str, why: &str, fix: Fix)`, `missing(&mut self, what: &str, plain_ok: &str, plain_bad: &str, why: &str, fix: Fix, items: &[String])`; `Found` gains `dev: bool`, copied into every event.
- Produces: `pub fn plain_hint(fix: Fix, nvidia_ready: bool) -> Option<&'static str>` in check.rs: `Some` exactly for `Tools`, `GhKeys`, `Restart`, `NvidiaKernel`, `BraveExt`.

- [ ] **Step 1: Write the failing tests** (in check.rs's tests)

```rust
#[test]
fn every_check_has_a_plain_title() {
    // run check::run over the existing test fixture (as the test near line 2577 does),
    // collect every Event::Check:
    for (plain, text) in checks {
        assert!(!plain.is_empty(), "{text}");
        assert!(plain.chars().next().unwrap().is_uppercase(), "{plain}");
        assert!(plain.chars().count() < 80, "{plain}");
        assert!(crate::plain::is_plain(&plain), "{plain}");
    }
}
#[test]
fn buttonless_fixes_have_plain_hints() {
    for fix in [Fix::Tools, Fix::GhKeys, Fix::Restart, Fix::NvidiaKernel, Fix::BraveExt] {
        for ready in [true, false] {
            let h = plain_hint(fix, ready).unwrap();
            assert!(crate::plain::is_plain(h), "{h}");
        }
    }
    assert_eq!(plain_hint(Fix::Install, false), None);
}
#[test]
fn only_dev_choice_rows_are_dev()   // in the fixture with a "dev" entry: its rows have dev == true, all others false
```

- [ ] **Step 2: Run them and see them fail**

Run: `cargo test -p dot-core --lib check::`
Expected: compile errors (fields and signatures don't exist).

- [ ] **Step 3: Change the event and `Found`**

`bad` and `optional` set `plain_fix` from `plain_hint(fix, self.nvidia.1)`. In check.rs's apps loop (near line 790) set `f.dev = e.choice == "dev";` before the `match status` and back to `false` after. The plain hints:

| Fix | plain_hint |
|---|---|
| Tools, GhKeys | "Open a terminal and type the command under Details" |
| Restart | "Restart the computer; with Secure Boot, follow the blue screen that appears" |
| NvidiaKernel, ready | "Install Ubuntu's updates, then restart" |
| NvidiaKernel, not ready | "Until Ubuntu publishes it, start the older version from the boot menu" |
| BraveExt | "Fix opens their pages in Brave, for you to add them" |

- [ ] **Step 4: Write a plain title for all 69 calls**

Say what's fine (✔) or what's wrong (✘) in the style of the `why` sentences, with no names from `Global Constraints`. Examples: "All config files linked (…)" → ok "Your settings files are in place" / bad "Some settings files aren't in place"; "Claude Code credits itself in commits (~/.claude/settings.json)" → "Claude adds its name to your work"; "snapshots out of date: …" → "Some settings changed since they were saved"; a missing app `e.name` → `format!("{} isn't installed", e.name)` (app names are fine).

- [ ] **Step 5: Run the tests and lint**

Run: `bash scripts/test-rust.sh && bash scripts/lint.sh`
Expected: all pass; `crates/dot/tests/check.rs` passes unchanged (the terminal didn't change).

- [ ] **Step 6: Leave uncommitted;** report `git diff --stat`.

---

### Task 3: Health in Plain mode

**Files:**
- Modify: `crates/dot-gui/src/health.rs`, `crates/dot-gui/src/words.rs`

**Interfaces:**
- Consumes: `Event::Check`'s `plain`, `plain_fix`, `dev`; `Ui::mode()`; `Ui::set_mode`
- Produces: `words::section_title(title: &str, mode: Mode) -> String`; in health.rs `struct RowText { title: String, subtitle: Vec<String>, details: Option<String> }`, `fn row_text(c: &Check, section: Option<&str>, mode: Mode) -> RowText` (pub(crate), reused by Task 4), `fn hidden_problems(sections: &[Section], mode: Mode) -> usize`, `fn quiet_title(n: usize) -> String`

- [ ] **Step 1: Write the failing tests** (health.rs tests)

```rust
#[test] fn developer_rows_read_as_today()
// for the existing fixtures: row_text(c, s, Developer) gives title == words::split(text).0 and
// the same subtitle lines in the same order as today's row(); details == None
#[test] fn plain_rows_use_plain_words()
// row_text(bad check with plain "Some settings files aren't in place", why W, fix "dot install",
// section "Config links"), Plain) == RowText { title: plain, subtitle: ["Your Settings Files · W"],
// details: Some(text) }; with plain_fix Some(P) and no button, subtitle ends with P
#[test] fn plain_hides_dev_problems_but_counts_them()
// sections with one dev Bad and one other Bad: hidden_problems(_, Plain) == 1,
// hidden_problems(_, Developer) == 0; headline(...) is the same for both modes
#[test] fn only_a_dev_problem()
// sections with just one dev Bad: Plain headline "1 Thing Needs You", hidden_problems == 1
#[test] fn quiet_titles()
// quiet_title(1) == "1 developer item needs you"; quiet_title(2) == "2 developer items need you"
#[test] fn every_section_has_a_plain_name()
// every literal in include_str!("../../dot-core/src/check.rs") matching f\.section\("([^"]+)"\)
// gives a section_title(_, Plain) that is_plain and differs from the Developer title,
// and section_title("Config links", Plain) == "Your Settings Files"
```
Review Focus 1 is held by structure, not a unit test (the check streams through a channel into a running window): `sections(events)` takes no mode, every drawing function takes the mode at draw time from `ui.mode()`, and `redraw` never calls `load`. Step 4's window check covers it: press Refresh, switch mode while the spinner shows, and the result appears once, in the mode picked last.

- [ ] **Step 2: Run them and see them fail**

Run: `cargo test -p dot-gui health::`
Expected: FAIL (functions don't exist).

- [ ] **Step 3: Implement**

`Check` gains `plain`, `plain_fix`, `dev`. `section_title` uses the spec's table of eight plain names (Developer: today's `words::title` of the trimmed title). `row()` takes its title and subtitle from `row_text`; in Plain a `details` value adds a `gtk::Expander` labelled "Details" under the row's text (an `adw::ExpanderRow` is fine instead, as long as Developer rows are built exactly as today). Plain skips `dev` checks in Needs You and in a picked tile's list; when `hidden_problems > 0` it appends a quiet row (`dim-label`, title `quiet_title(n)`, a flat button "Show in Developer Mode" calling `ui.set_mode(Mode::Developer)`) to Needs You, and to the picked section's list if that section holds them. Counts, tile scores and the badge are computed over all checks as today. Search titles (`titles()`) use what the mode shows. `redraw` re-renders from `sections`.

- [ ] **Step 4: Run the tests and lint;** then check Health in `see-window.sh` in both modes.

Run: `bash scripts/test-rust.sh && bash scripts/lint.sh`
Expected: all pass.

- [ ] **Step 5: Leave uncommitted;** report `git diff --stat`.

---

### Task 4: Fix All in Plain mode

**Files:**
- Modify: `crates/dot-core/src/ui.rs` (`Fixing`), `crates/dot-core/src/check.rs` (`Found::why`, where `Event::Fixing` is sent), `crates/dot-gui/src/fixing.rs`, `crates/dot-gui/src/native.rs` (its `Event::Check` rows)

**Interfaces:**
- Consumes: `health::row_text`, `Ui::mode()`
- Produces: `Fixing` gains `plain_fixes: Vec<String>` (the plain titles of the non-dev problems it fixes) and `dev_fixes: usize`. `fixes` keeps every technical line as today. `Found::why` becomes `BTreeMap<Fix, Vec<(String, String, bool)>>` (text, plain, dev), or an equivalent.
- Produces: in fixing.rs `fn fix_list(f: &Fixing, mode: Mode) -> Vec<String>`

- [ ] **Step 1: Write the failing tests**

```rust
// dot-core, check.rs tests:
#[test] fn fixing_carries_plain_fixes_and_dev_count()
// fixture with a missing app and a dev entry: the Apps Fixing has plain_fixes == [that app's
// plain title] and dev_fixes == 1; fixes still lists both technical lines
// dot-gui, fixing.rs tests:
#[test] fn plain_fix_list_ends_with_dev_line()
// fix_list(f with plain_fixes ["ONLYOFFICE isn't installed"], dev_fixes 1, Plain)
//   == ["ONLYOFFICE isn't installed", "And 1 developer item"]
#[test] fn only_dev_fix()      // plain_fixes [], dev_fixes 2, Plain -> ["And 2 developer items"]
#[test] fn developer_fix_list_is_today()  // fix_list(f, Developer) == f.fixes
```

- [ ] **Step 2: Run them and see them fail**

Run: `cargo test -p dot-core --lib check:: && cargo test -p dot-gui fixing::`
Expected: FAIL.

- [ ] **Step 3: Implement**

The step's problem rows (`problem_row`) take `fix_list`'s lines. The "N of M Fixed" sums in `finish()` stay as today. In native.rs, the folded "What the Check Found" rows use `health::row_text` and section names from `words::section_title`, and skip `dev` checks in Plain.

- [ ] **Step 4: Run the tests and lint**

Run: `bash scripts/test-rust.sh && bash scripts/lint.sh`
Expected: all pass.

- [ ] **Step 5: Leave uncommitted;** report `git diff --stat`.

---

### Task 5: Step names and command hints on the command pages

**Files:**
- Modify: `crates/dot-core/src/ui.rs` (`Event::Plan`, `Event::Begin`), every sender (`apps.rs` near 2440, `check.rs` near 1674, 1712, 1902, `fresh.rs` near 444, `pull.rs` near 57, 96, `push.rs` near 30, 131, 182) and reader (`check.rs` near 2652, `crates/dot/src/term.rs`, `crates/dot-gui/src/native.rs`, `fixing.rs`, `saving.rs`)

**Interfaces:**
- Produces: `pub struct StepName { pub label: String, pub plain: Option<String> }` in ui.rs with `StepName::new(label: impl Into<String>) -> Self` (plain `None`), `StepName::with_plain(label, plain) -> Self`, `StepName::shown(&self, plain_mode: bool) -> &str`
- Produces: `Event::Plan(Vec<StepName>)`, `Event::Begin { id: String, label: String, plain: Option<String> }`
- Produces: in native.rs `fn is_command_hint(text: &str) -> bool`
- The page reads `ui.mode()` once when it opens (`Page::new`) and keeps it (Review Focus 5).

- [ ] **Step 1: Write the failing tests**

```rust
// ui.rs
#[test] fn shown_name()  // new("Install: Steam").shown(true) == "Install: Steam";
                         // with_plain("Refresh the snapshots", "Gather your latest settings").shown(true)
                         //   == "Gather your latest settings", .shown(false) == "Refresh the snapshots"
// In each module whose tests already record a run with ui::Recorder (push, pull, apps, fresh,
// check's fixes, install, upgrade): every Plan/Begin name's shown(true) is_plain.
#[test] fn step_names_are_plain_when_shown()
// native.rs
#[test] fn command_hints()  // is_command_hint("Get them first: dot pull"), ("sudo apt update"): true;
                            // ("Restart to finish"): false
```
Review Focus 5 is checked in the window (a `Page` needs a display): `Page` stores `plain: bool` from `ui.mode()` in `Page::new` and never reads `ui.mode()` again; in `see-window.sh`, open Fix All, switch to Developer from the menu, and the open page keeps its Plain names.

- [ ] **Step 2: Run them and see them fail**

Run: `cargo test --workspace step_names_are_plain_when_shown shown_name command_hints`
Expected: FAIL.

- [ ] **Step 3: Implement**

Give a plain name to each label that fails `is_plain`: "Refresh the snapshots" → "Gather your latest settings"; `Update {name}` / `Save {name}` → "Update your settings" / "Update your notes" / "Save your settings" / "Save your notes" (the dotfiles repo is "settings", the notes repo "notes"); apps and check titles case by case. The terminal and `check.rs`'s reader use `label`. The window shows `shown(page_is_plain)`. `Event::Line` and `Event::Output` already go to the page's folded Details log (native.rs near 449): no change. In Plain, an `Event::Hint` for which `is_command_hint` is true goes to that log instead of a message row.

- [ ] **Step 4: Run the tests and lint**

Run: `bash scripts/test-rust.sh && bash scripts/lint.sh`
Expected: all pass; `crates/dot/tests/*` unchanged.

- [ ] **Step 5: Leave uncommitted;** report `git diff --stat`.

---

### Task 6: Overview and search

**Files:**
- Modify: `crates/dot-core/src/repo.rs`, `crates/dot-gui/src/overview.rs`, `crates/dot-gui/src/lib.rs` (search)

**Interfaces:**
- Produces: `Status::plain_summary(&self) -> String` in repo.rs; `Overview::apply_mode(&self)` (fills Task 1's stub)

- [ ] **Step 1: Write the failing tests**

```rust
// repo.rs
#[test] fn plain_summaries()
// Behind(3) -> "3 new changes from your other computers", Behind(1) -> "1 new change from your other computers",
// Unsaved(2) -> "2 unsaved changes", Ahead(1) -> "1 change saved here, not sent yet", Saved{..} -> "saved";
// each is_plain
// overview.rs (pure helpers for the sentences shown):
#[test] fn plain_overview_words()
// the saved sentence: Plain "Your settings and notes are saved", Developer "Your dotfiles and notes are saved";
// the offline bar: Plain "Couldn't reach GitHub, so this may be out of date", Developer as today;
// what(s) for the dotfiles repo in Plain: "your settings"
// lib.rs
#[test] fn search_follows_the_mode()
// Review Focus 4: the pure function that gathers search entries, given Plain, has no dev check
// titles, no Command-Line Tools apps and no "VS Code"/"GitHub" actions; given Developer it has them
```

- [ ] **Step 2: Run them and see them fail**

Run: `cargo test -p dot-core repo:: && cargo test -p dot-gui overview:: search_follows_the_mode`
Expected: FAIL.

- [ ] **Step 3: Implement**

`apply_mode` hides the VS Code and GitHub round buttons in Plain and redraws the sentences from the last statuses. Every Overview sentence that uses `summary()`, "dotfiles" or "commits" goes through the mode. If the search entries are built inline today, pull them into a pure function first. `set_mode` re-runs the current search.

- [ ] **Step 4: Run the tests and lint**

Run: `bash scripts/test-rust.sh && bash scripts/lint.sh`
Expected: all pass.

- [ ] **Step 5: Leave uncommitted;** report `git diff --stat`.

---

### Task 7: Add-ons, app details and the From headings

**Files:**
- Modify: `crates/dot-gui/src/apps_page.rs`, `crates/dot-gui/src/details.rs`

**Interfaces:**
- Produces: `details::rows(app: &App, f: &Facts, mode: Mode) -> Vec<Row>` (and the extension rows likewise); `apps_page`'s `fn shown(app: &App, mode: Mode) -> bool`

- [ ] **Step 1: Write the failing tests** (details.rs tests, next to the one near line 466)

```rust
#[test] fn plain_details_for_an_ubuntu_app()
// rows(vlc, facts, Plain): no row with mono == true; "New computers" == "Get it too";
// "Comes from" == "Ubuntu's Repositories"; "Updates" == "Every week, with the system update";
// every value is_plain
#[test] fn plain_details_for_a_maker_app()     // "New computers" == "Installed for you"; "Comes from" == "Its maker's own update source"
#[test] fn plain_details_for_an_extension()    // no "ID" row
#[test] fn developer_details_are_today()       // rows(_, _, Developer) == today's expected rows
// apps_page.rs
#[test] fn plain_hides_command_line_tools()    // shown(tool app, Plain) false; (Developer) true; (a codec, Plain) true
```
Plain "New computers" values: Maker "Installed for you"; Ubuntu, Flathub "Get it too"; extension "Get it too"; only-here cases unchanged ("Don't get it: it's only on this computer").

- [ ] **Step 2: Run them and see them fail**

Run: `cargo test -p dot-gui details:: apps_page::`
Expected: FAIL.

- [ ] **Step 3: Implement**

`render()` and the page search skip apps for which `shown` is false, under both Filter choices. In the From layout, a heading's note (`Some("setup/gnome-extensions.txt")`, and any `about()` that fails `is_plain`) is `None` in Plain.

- [ ] **Step 4: Run the tests and lint**

Run: `bash scripts/test-rust.sh && bash scripts/lint.sh`
Expected: all pass.

- [ ] **Step 5: Leave uncommitted;** report `git diff --stat`.

---

### Task 8: Save to GitHub in Plain mode

**Files:**
- Modify: `crates/dot-gui/src/saving.rs`

**Interfaces:**
- Consumes: `Ui::mode()` (read once when the page opens, like Task 5)
- Produces: `fn words(mode: Mode) -> SaveWords` with `&'static str` fields `message_label`, `not_sent_title`, `not_sent_row`

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn plain_save_words()
// words(Plain): message_label "Describe This Save", not_sent_title "Changes Saved Here, Not Sent Yet",
// not_sent_row "Saved on this computer; not sent to GitHub yet"; all is_plain
#[test] fn developer_save_words_are_today()
// words(Developer): "Commits not on GitHub yet", "Committed on this computer; not sent to GitHub", and today's message label
```

- [ ] **Step 2: Run them and see them fail**

Run: `cargo test -p dot-gui saving::`
Expected: FAIL.

- [ ] **Step 3: Implement**

In Plain: `change_row` rows don't open to their lines; one folded "Details" at the bottom of the list holds every change's coloured lines and file names (today's widgets, moved); commit-hash subtitles (`monospace-subtitle`, near line 381) are left out; the strings come from `words(mode)`.

- [ ] **Step 4: Run the tests and lint;** then save in `see-window.sh` in both modes (the scratch clone needs a bare scratch remote, a placeholder `user.name`/`user.email` and `commit.gpgsign false`).

Run: `bash scripts/test-rust.sh && bash scripts/lint.sh`
Expected: all pass.

- [ ] **Step 5: Leave uncommitted;** report `git diff --stat`.

---

### Task 9: The sweep, the docs, and the whole window in both modes

**Files:**
- Modify: any `crates/dot-gui/src/*.rs` string the sweep finds; `docs/maintenance.md` ("The dot window")

- [ ] **Step 1: Sweep**

Run: `grep -nE '"[^"]*(setup/|~/|\.txt|\.json|\.deb|\bapt\b|dconf|commit|dotfiles)[^"]*"' crates/dot-gui/src/*.rs`
For each hit a person can see in Plain, give it a Plain version or put it under Details. Hits only in Developer, in tests, in comments or in code paths are fine.

- [ ] **Step 2: One test over every listable Plain string**

```rust
#[test] fn every_plain_string_is_plain()
// in dot-gui: the eight section_title(_, Plain) values, quiet_title(1..=3), fix_list's dev line,
// words(Plain)'s fields, the plain details values, the Overview's plain sentences: all is_plain
```
Run: `cargo test -p dot-gui every_plain_string_is_plain`
Expected: PASS.

- [ ] **Step 3: Docs**

One paragraph in `docs/maintenance.md` under "The dot window": the main menu's Plain / Developer choice, Plain by default, kept in `~/.config/dotfiles/mode`, that Plain hides the developer tools' checks but counts them, and that the terminal is the same in both.

- [ ] **Step 4: The whole window, both modes, both looks**

Run: `bash scripts/see-window.sh`, then go through Overview, Apps (both Filters), Add-ons, an app's details, an extension's details, Health (a tile picked), Fix All to its end, Save to GitHub, in Plain and Developer, Light and Dark. In Developer nothing differs from today's window (compare with `git stash`'d build if unsure). In Plain no screen shows a word from `Global Constraints`.

- [ ] **Step 5: Full checks**

Run: `bash scripts/test-rust.sh && bash scripts/lint.sh && bash scripts/test-scripts.sh`
Expected: all pass.

- [ ] **Step 6: Leave uncommitted;** report `git diff --stat` and say nothing was committed.
