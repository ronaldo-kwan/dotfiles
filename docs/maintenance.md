[README](../README.md) · [New computer](new-computer.md) · [Apps](apps.md) · [Brave on your phone](brave-phone.md) · **Maintenance** · [Use it yourself](use-it-yourself.md) · [Files](files.md)

# Keeping things up to date

Day-to-day use after the setup: saving changes, checking the computer, and what runs by itself.

**Contents**

- Everyday: [When to run what](#when-to-run-what) · [Saving changes](#saving-changes) · [More than one computer](#more-than-one-computer) · [The `dot` window](#the-dot-window) · [Health check](#health-check)
- Runs by itself: [Weekly reminder](#weekly-reminder) · [Weekly updates and monthly clean-up](#weekly-updates-and-monthly-clean-up) · [Secret check before commits](#secret-check-before-commits) · [Checks before pushing](#checks-before-pushing)
- Once in a while: [Signed commits](#signed-commits) · [After upgrading Ubuntu](#after-upgrading-ubuntu)
- The repo: [GitHub checks](#github-checks) · [The website and choices](#the-website-and-choices) · [The README screenshots](#the-readme-screenshots) · [Releases](#releases)

## When to run what

| When | Run |
|---|---|
| You changed settings, apps, extensions, the dock or your notes | `dot push` |
| You saved changes on another computer | `dot pull` |
| Something seems off or missing | `dot check` |
| First time on a computer, for **Verified** commits | `dot ssh` (one approval in the browser) |
| After upgrading Ubuntu to a new release | `dot upgrade` ([why](#after-upgrading-ubuntu)) |

`dot help` lists every command, and `dot help <command>` explains one with examples.

## Saving changes

Edit files at their usual place (for example `~/.bashrc`) or in `~/code/github/dotfiles`. Both are the same file. Then save the change to GitHub:

```bash
dot push                       # the message says what changed: "Update desktop settings and bash config"
dot push "Describe the change" # or your own
dot push --dry-run             # only show what would be saved (-n)
dot push --yes                 # don't ask (-y)
dot push --no-snapshot         # save what's changed, without refreshing the snapshots first
```

It refreshes the snapshots, lists what will be saved in `~/code/github/dotfiles` and your Obsidian notes (message "Update notes"), and asks first. You can change the message there (in the window, or in the terminal with the arrow keys). Then it commits everything (`git add -A`) and pushes. The [secret check](#secret-check-before-commits) runs before each commit, and the [checks before pushing](#checks-before-pushing) before the push. If GitHub has commits this computer doesn't, it stops before changing anything and asks you to `dot pull` first.

**The snapshots.** The files in `setup/` are snapshots of extensions, apps, shortcuts, the dock, desktop settings like the theme and app settings (Claude Code's `~/.claude/settings.json` among them), so they don't update themselves: `dot push` refreshes them first. To see what changed without committing anything, run `dot push --dry-run`.

- `setup/apt-packages.txt` is the exception: press **Save** on an Ubuntu app you installed (the window's [Apps page](apps.md#the-apps-page)) to add it for every computer, or edit the file by hand. Removing an app there only takes it off this computer.
- Things GNOME remembers by itself (window sizes, last-used folders, timestamps) are left out of the snapshots on purpose.
- **Settings another computer changed that you haven't applied here yet are left out**, so a save can't undo them: `dot push` names them, and `dot check` shows them until you run `dot install`. Applying them replaces this computer's own version. (Which version each computer last applied or saved is in `~/.local/state/dotfiles/applied`. Obsidian's settings aren't covered.)
- On a computer set up with only some parts chosen on the website, only those parts are refreshed, and the rest stays as saved, so a partial setup never overwrites the full one.

## More than one computer

Changes you push from one computer don't reach the others by themselves. On the other computer, run:

```bash
dot pull
```

1. **Gets the new commits** for `~/code/github/dotfiles` and your notes (both fetched at once), and lists them. It only fast-forwards, so it never merges or overwrites anything.
2. **Offers to apply them** with `dot install`: new config links, extensions, desktop and app settings. Config files that were already linked are up to date straight away.
3. **Offers `dot apps`** if the app lists changed (`site/apps.json` or `setup/apt-packages.txt`).

> [!TIP]
> If you also changed settings on this computer, run `dot push` first. Applying the pulled settings replaces this computer's desktop settings with the ones in the repo.

If both computers have new commits, or a file changed on GitHub has unsaved changes here, `dot pull` stops and tells you what to run (`git -C ~/code/github/dotfiles pull --rebase --autostash`, then `dot push`). If git can't put a file together, `dot push` names it and waits until you've settled it. `dot check` and the [weekly reminder](#weekly-reminder) tell you when GitHub has commits this computer doesn't.

## The `dot` window

`dot` on its own opens the **Dotfiles** window (it's in the app grid too). A sidebar on the left has a search box, then four pages: **Overview**, **Apps**, **Add-ons** and **Health**. Overview and Health have a count of what needs you, but Apps and Add-ons don't. The app's version is at its foot (it opens **About**). The main menu (☰, top of the sidebar) has three circles for its look: **Follow System** (Ubuntu's own light or dark setting, the default), **Light** or **Dark**, and the choice is kept in `~/.config/dotfiles/appearance` and only changes this window. Under them are **Keyboard Shortcuts** and **About Dotfiles**.

- **Overview** asks GitHub what's new (5 seconds at most), then says in one sentence where your dotfiles and notes stand, with one button: **Get Changes** while GitHub has commits from another computer (that comes first), then **Review and Save…** while anything is unsaved or not pushed, and none when everything is saved. Below are round buttons for **Apps**, **Add-ons**, **Health**, **VS Code** and **GitHub** (the repo in your browser). If GitHub can't be reached, a yellow bar at the top says so, with a plain **Try Again**: what's shown is what this computer last heard. When a newer dot app is pinned than the one installed (it comes with **Get Changes**), a quiet row under the round buttons says so, with **Update…**, so the big button stays the only blue one: it installs the pinned release in a terminal page (apt asks for your password there), then **Restart Dotfiles** opens the new version. Refreshing only asks GitHub about new commits. It never installs the app. **Review and Save…** opens **Save to GitHub**: it asks GitHub and refreshes the snapshots (one grey line says so, a yellow one when GitHub can't be reached: Save then commits here, and Try Again sends it once you're online), then asks first, "Save 4 Changes to GitHub?", with what would be saved under **Your Dotfiles** and **Your Notes**: a row for each change by its name ("Default apps" for `setup/apps/mimeapps.list`, "Desktop settings", a note by its title), its path and how many lines it adds and removes (a dotfiles row opens to show them). The commit message, **Cancel** and **Save to GitHub** are in a bar under the page (only notes: they're saved as "Update notes"). While it saves, each repo has a spinner, then it says how it ended: **Everything Is on GitHub** with each commit, **Saved Here, Not on GitHub Yet** with **Try Again** when the push couldn't reach GitHub, or **Nothing Was Saved** with **Review Again** after Cancel.
- **Apps** lists every app, and **Add-ons** what has no window of its own and the GNOME extensions, by category or by where they come from. See [The Apps page](apps.md#the-apps-page).
- **Health** is the [health check](#health-check), run in the background when the window opens and after each command. The top says how much is fine ("44 of 47 Checks Are Fine"), with a bar, and how many problems are important or can wait. When there's more than one, **Fix in 3 Steps…** is next to it, with how many of the problems those steps fix ("Fixes 4 of 5"), and **What Fix does, step by step** lists them, with what's left for you to do yourself. Under it is every problem, the important ones first, each with a tag (**Important**, **Can wait** or **Nice to have**), why it matters in a sentence and the button that fixes it. **All Checks** has a tile for each part of the check (Config Links, Terminal Tools, Apps and System Jobs…) with how many of its checks are fine. Clicking a tile lists its checks underneath: the problems as rows, the fine ones as ticks. Clicking it again hides them. Optional things, like [signed commits](#signed-commits), have a quiet **Set Up…** and don't count. Searching for a check opens its part.
- **Fix** goes through those steps one to a screen: a bar with a segment for each step, the question in plain words ("Set up the missing apps?"), what it does and the problems it fixes, and **Skip** or the step's own button. **Show What It Does** has what it would change. At the end it says how many problems it fixed, and lists what's left for you, each with its button. Fixes that need a terminal (updating the dot app, setting up SSH) are listed there too.

The main menu also has a **Plain** / **Developer** choice under the three circles. Plain is the default: every page is in plain words, with no file names, commands or paths, and what only a developer needs is left out (the command-line tools on the Add-ons page and in the search, the **VS Code** and **GitHub** buttons, and the health checks of the developer tools). Plain never hides a problem silently: a problem in a hidden check still counts in every number, and shows as a quiet line saying a developer item needs you, and the fixes say how many developer items they fix too. Developer is the window with all of it, as it was before. The choice is kept in `~/.config/dotfiles/mode` (no file means Plain) and only changes this window: the terminal prints the same in both. Plain also gives two command pages names of their own, **Your Settings and Desktop** (for **Configs and Desktop**) and **Your GitHub Key** (for **SSH and Signing**), on the page and in the search.

The search (<kbd>Ctrl</kbd>+<kbd>F</kbd>) finds pages, actions, apps, extensions and the health check's rows. <kbd>Enter</kbd> picks the first. Commands open a page of their own over the page: its steps as they go, its questions in the page with buttons that say what they do (<kbd>Enter</kbd> gives the usual answer), and the commands' output under **Details**. When it's done, how it ended is at the top. **SSH and Signing** still runs in a terminal inside the window, with its own questions (<kbd>Ctrl</kbd>+<kbd>C</kbd> stops it). The back button (or <kbd>Alt</kbd>+<kbd>←</kbd>) returns to the page, which shows what changed. <kbd>Ctrl</kbd>+<kbd>R</kbd> asks GitHub again and checks again, <kbd>Ctrl</kbd>+<kbd>?</kbd> lists the shortcuts, <kbd>Ctrl</kbd>+<kbd>W</kbd> closes. When the window is narrow, the sidebar folds away: the back button at the top left brings it back. Closing the window while a command runs asks first.

The window is the [Rust app](#the-rust-app). Without a screen (over SSH), or with `DOT_PLAIN=1`, `dot` prints the status lines and the list of commands instead. On a computer without the app, `dot` offers to install it (the pinned release) first.

Every command explains itself: `dot help <command>` or `dot <command> --help` (which never starts the script). A mistyped command gets a suggestion (`dot psuh` → *Did you mean: dot push?*), and old names say what replaced them (`dot notes` → `dot push`, and `dot save` still works, as `dot push --dry-run`). `dot` exits with 0 when it worked, 1 when something failed and 2 when the command line was wrong.

In a terminal, the commands ask with arrow-key prompts (Yes/No, the apps' checklist) and number their steps as they go. When the output goes to a file or GitHub's checks there are no colours, and `NO_COLOR=1` turns them off anywhere.

## Health check

`dot check` checks that this computer still matches the repo. Each ✘ line ends with what fixes it (→ `dot apps`, → `dot push`, ...), and under it, dimmed, says in a plain sentence why it matters ("Without it, the icons in the terminal show as empty boxes."). If anything is wrong it offers to [fix it](#fixing-problems). It changes nothing unless you say yes. The sentences are in [`crates/dot-core/src/ubuntu/check.rs`](../crates/dot-core/src/ubuntu/check.rs), with each problem, and a test keeps them plain sentences.

<details>
<summary>Everything it checks</summary>

- With the Claude Code instructions chosen, that Claude Code's credit lines are off in commits (`~/.claude/settings.json`)
- Config links, terminal tools, and the two fonts: installed, and the pinned version (an older copy shows ✘, and `dot install` replaces it)
- Every app and system job from `dot apps`, and the NVIDIA driver. If it isn't running because Ubuntu installed a new kernel before the NVIDIA module for it (this happens, and the module follows within days), it says so, names an older kernel to start from the boot menu (**Advanced options for Ubuntu**) meanwhile, and tells you once Ubuntu has published the module (`sudo apt update && sudo apt full-upgrade`, then restart)
- Flatpaks, GNOME extensions and VS Code extensions
- Typography: every app uses the same fonts. Roboto for text, Roboto Mono for monospace, and RobotoMono Nerd Font in the terminals and VS Code. It looks at GNOME's fonts, what fontconfig gives for sans-serif, serif and monospace, every Flatpak app's copy of `fonts.conf`, Ghostty, Ptyxis, VS Code, Obsidian and Brave. Each is compared with the dotfiles' own file for that app (`setup/gnome-desktop.dconf`, `home/…`, `setup/apps/…`), so changing a font there changes what the check expects, and a test (`crates/dot-core/src/ubuntu/typography.rs`) keeps those files agreeing on the three fonts. `dot install` fixes all of them except Obsidian, whose fonts you set back in its Settings › Appearance
- The apps' own update sources: an Ubuntu release upgrade switches them off (✘ → `dot upgrade --sources-only`, or the window's **Switch On**)
- The firewall, the Obsidian vault (without a GitHub sign-in, it says to run `gh auth login` first), the secret check, the check on commit messages and the checks before pushing, and the reminder
- Signed commits, as optional: unsigned commits are no problem (saving goes over HTTPS), so they don't count, but the line says `dot ssh` sets them up
- Automatic backups: switched on, and actually running (✘ if none has run yet, or the last one is more than twice their interval ago)
- Whether the snapshots are out of date
- Whether anything isn't committed or pushed, and whether GitHub has commits from another computer

</details>

**Apps you installed yourself** that aren't saved stay only on this computer: the health check doesn't ask about them. To have one on new computers too, press **Save** on its card on the window's [Apps page](apps.md#the-apps-page) (an app from Ubuntu or Flathub), or add it to `dot apps` with its source if it only comes from its maker, a PPA or a downloaded `.deb` (see how ChatGPT is done: an `APPS` entry, its `APP_PARTS` line and its install function). The page tags them all **Not saved**.

**Automatic backups** count as part of the setup: `dot check` shows ✘ while Backups' "Back Up Automatically" is off, and also while it's on but no backup has run yet, or the last one is more than twice their interval ago. A new computer gets it switched on from `setup/`, but not where to back up to: there it says "haven't run yet" until you connect Google Drive in Backups. Turn it on there, then run `dot push`, so new computers get it switched on too.

### Fixing problems

When `dot check` finds problems, it asks whether to fix them (`dot check --fix` skips that question). Then it offers each fix in a sensible order, and before each question it shows what that fix would change (<kbd>Enter</kbd> = yes, <kbd>n</kbd> = skip, and nothing has changed yet. Only saving to GitHub is the other way round, below):

- **`dot pull`:** the commits waiting on GitHub, and how many files they change
- **The snapshots:** the problem it fixes and the snapshot settings that would change, line by line (from a fresh copy, so looking doesn't change `setup/`)
- **Saving to GitHub:** the problems it fixes, the changed files with their changes, and the commits not on GitHub yet
- **Every other fix:** the ✘ problems it fixes, for example "Brave Origin: installed, but without the saved settings"

The fixes, in order:

1. `dot pull`, if GitHub has new commits
2. Missing tools
3. The apps' update sources, switched back on after an Ubuntu upgrade (the first step of `dot upgrade`)
4. `dot apps`, `dot install`
5. Opening the Chrome Web Store pages of Brave extensions you saved but haven't added on this computer, and opening Backups
6. Refreshing the snapshots in `setup/` from this computer: only files here change
7. Saving to GitHub (`dot push`: commit and push, your notes too), asked on its own. **Enter means no** for this one, since it publishes, so type <kbd>y</kbd> to save. If you said no to the snapshots, it saves without refreshing them

A summary shows what was fixed. Run `dot check` again to confirm.

## Weekly reminder

A systemd user timer runs `dot check --notify` (the app's `/usr/bin/dotfiles`) on Sunday at 19:00, or at your next login if the computer was off. It shows a notification only if:

- settings changed since your last `dot push`,
- automatic backups are off, haven't run yet, or are behind,
- `~/code/github/dotfiles` or your notes have changes that aren't committed or pushed, or
- GitHub has commits from another computer (run `dot pull`).

It never commits anything.

```bash
systemctl --user list-timers dotfiles-reminder.timer   # when it runs next
dotfiles check --notify                                 # run it now
systemctl --user disable --now dotfiles-reminder.timer  # switch it off
```

## Weekly updates and monthly clean-up

`dot apps` installs these, with this computer's username filled in where the scripts say `@USER@`. anacron runs them, so a missed run happens at the next start. Each log is kept under 1 MB: past that, it's moved to the same name with `.1` added (`/var/log/system-update.log.1`) and a new one starts.

| Job | What it does | Log |
|---|---|---|
| **Weekly updates** (`system/etc/cron.weekly/system-update`) | Updates Ubuntu packages and Flatpak apps, and shows a notification if an update fails, gets stuck, or needs a restart. If one app's update source fails, everything else still updates | `/var/log/system-update.log` |
| **Monthly clean-up** (`system/etc/cron.monthly/system-cleanup`) | Removes packages nothing needs any more (`apt autoremove`: old kernels, leftover dependencies) and unused Flatpak runtimes. Notifies if it fails | `/var/log/system-cleanup.log` |

To install one by hand:

```bash
sed "s/@USER@/$(id -un)/" ~/code/github/dotfiles/system/etc/cron.weekly/system-update > /tmp/system-update
sudo install -m 755 /tmp/system-update /etc/cron.weekly/system-update
```

## Secret check before commits

[`.githooks/pre-commit`](../.githooks/pre-commit) runs before every commit in `~/code/github/dotfiles` and in your notes repo (`dot install` points both at it with `git config core.hooksPath`). It stops the commit if something being committed looks like a secret:

- **Files that hold keys or sign-ins:** `.env`, `*.pem`, `*.key`, SSH keys, `.git-credentials`, browser cookie and login files, password databases
- **Token formats:** GitHub, Anthropic, OpenAI, AWS, Google, Slack, GitLab, Stripe, npm, Hugging Face, and private keys
- **Settings** like `password = …`, `token: …`, `stream_key = …` (values like `true`, `false`, empty or placeholders are fine). Not in Obsidian plugins' own program code (`.obsidian/plugins/*/main.js`), which copies its settings around in lines that look like key settings. Tokens are still looked for there, and plugin settings (`data.json`) are checked in full

It shows only the file and line, never the value.

> [!TIP]
> If it's a false alarm, commit with `git commit --no-verify`.

`--no-verify` skips the check, and a secret a later commit removes is still in the history. So the [GitHub checks](#github-checks) also run it on every commit there is, on every branch. To do the same yourself:

```bash
bash ~/code/github/dotfiles/.githooks/pre-commit --history
```

It names the file, line and commit. A secret it finds there has been on GitHub: revoke it with whoever issued it, since deleting it in a new commit doesn't take it out of the history.

## No AI credit in commit messages

[`.githooks/commit-msg`](../.githooks/commit-msg) runs on every commit message in the same two repos. It stops a commit whose message credits an AI tool: a `Co-Authored-By:` line naming Claude, Anthropic, Copilot, ChatGPT, OpenAI or Gemini, or a "Generated with …" line. A person's `Co-Authored-By:` line is fine. Claude Code's own setting for this keeps it from writing those lines in the first place, in every repo: with the Claude Code instructions chosen (`claude-md`), `dot install` sets `"attribution"` in `~/.claude/settings.json` (after putting back the settings `dot push` saved there, `setup/apps/claude-settings.json`) and `dot check` says if it's missing. The hook catches any tool that still writes them.

> [!TIP]
> If you really mean it, commit with `git commit --no-verify`.

## Checks before pushing

[`.githooks/pre-push`](../.githooks/pre-push) runs before every push of `~/code/github/dotfiles` (also from `dot push`), so a mistake shows up on this computer rather than in the [GitHub checks](#github-checks) after it's public. It checks the commits being pushed, unpacked into a folder of its own (`~/.cache/dotfiles/pre-push`), so edits you haven't committed don't count either way:

- [`scripts/test-scripts.sh`](../scripts/test-scripts.sh), every time (a few seconds: its sections run in four groups at once)
- [`scripts/lint.sh`](../scripts/lint.sh) (shellcheck and the rest), when the push changes something it looks at: the scripts, `.bashrc`, the cron jobs, the Python, the website's scripts and [the Rust app](#the-rust-app) (rustfmt and clippy). Saved settings and docs alone, like most `dot push`es, skip it
- [`scripts/test-rust.sh`](../scripts/test-rust.sh), the Rust app's tests, when the push changes `crates/` or `Cargo.*`. Cargo keeps these builds in `~/.cache/dotfiles/pre-push/cargo-target` between pushes, apart from your own, so only the first one waits for a full build. Each push rewrites only the files that changed since the last one, dated now, so cargo rebuilds just those and never mistakes a changed file for an old one

The two run side by side, and `lint.sh` runs shellcheck on every script at once: a push waits about 7 seconds when `lint.sh` runs, and about 2 for settings and docs.

If a check fails, the push stops and shows its output. `lint.sh`'s tools (shellcheck, pyflakes, Node.js) are terminal tools, so the setup installs them, and `dot check` offers them on a computer set up before they were added. Without them `lint.sh` fails and says so. The notes repo uses the same hooks folder for the secret check, but this doesn't run there. [The virtual machine test](#a-test-in-a-virtual-machine) isn't part of it: it tests what's on GitHub, so it comes after the push.

> [!TIP]
> To push anyway (say, to share a work in progress): `git push --no-verify`.

## Signed commits

Optional: saving works without them, since the dotfiles and notes push over HTTPS. `dot ssh` ([`crates/dot-core/src/ssh.rs`](../crates/dot-core/src/ssh.rs)), or **Set Up…** on the window's Health page, sets up this computer's SSH key, so your commits show **Verified** on GitHub:

1. Creates `~/.ssh/id_ed25519` if there's none. Choose a passphrase. GNOME remembers it after login.
2. Writes `~/.config/git/signing.gitconfig`, so git signs every commit and tag with it.
3. Adds the key to GitHub for signing in and for signing. gh asks for permission once in the browser.

The key never leaves the computer, and each computer gets its own. `dot install` turns signing back on when the key exists (unless you turned it off, as below), and never creates keys.

```bash
git log --show-signature -1                 # check a commit
git config --file ~/.config/git/user.gitconfig commit.gpgsign false   # stop signing, then dot install
```

## After upgrading Ubuntu

> [!IMPORTANT]
> A new Ubuntu release (for example 26.04 → 28.04) switches off every app's own update source, so Chrome, Brave Origin, VS Code, Claude, ChatGPT, Proton VPN, ONLYOFFICE and OBS would quietly stop updating. After the upgrade and its restart, run `dot upgrade`. The window has no button for it: its Health page notices the switched-off sources by itself (**Switch On** puts them back, like `dot upgrade --sources-only`), and the extensions and the NVIDIA driver show there too.

```bash
dot upgrade                  # asks for your password once
DRY_RUN=1 dot upgrade --yes  # only shows what it would do
dot upgrade --sources-only   # only step 1
```

1. **Switches the update sources back on.** OBS's PPA is made for each release, so it's added again for the new one. If OBS doesn't support the new release yet, it says so. Run `dot upgrade --sources-only` again a few weeks later.
2. **Updates everything** (apt and Flatpak).
3. **Runs `dot apps`:** anything missing comes back, the Snap Firefox is removed again if the upgrade brought it back, the NVIDIA driver and Steam's 32-bit library match, and the weekly and monthly jobs are put back.
4. **Runs `dot install`,** downloading GNOME extensions again in the versions for the new GNOME.
5. **Checks the NVIDIA driver,** then (in a terminal) runs `dot check`.

Then restart. If an extension is still off, switch it on in the Extensions app.

## GitHub checks

[`.github/workflows/check.yml`](../.github/workflows/check.yml) runs on every push to `main`, every pull request, and every Monday (a newer push to the same pull request cancels the run it replaces, while every push to `main` keeps its own. Each job also stops after a time limit, so a stuck download can't hold it for hours). The Monday run catches a maker that moved a download or changed a signing key within a week, and GitHub emails you when it fails. (GitHub pauses scheduled runs in a repo with no activity for 60 days. **Actions → check → Enable workflow** starts them again.) Every job runs on a named runner image (`ubuntu-26.04`, and `windows-2025` for the `windows` job) rather than a `-latest` one, so a new image only comes in when `check.yml` says so. Before setting up a new computer, run it by hand (`gh workflow run check.yml --repo ronaldo-kwan/dotfiles`, or **Actions → check → Run workflow**), so a maker changing a download link or signing key shows up as a failed run rather than halfway through the setup. See [New computer](new-computer.md#first-check-the-dotfiles-still-work). In a clean Ubuntu 26.04 container it runs:

- [`actionlint`](https://github.com/rhysd/actionlint) on the workflow files themselves (mistyped keys, wrong job names in `needs:`, bad `${{ }}` expressions), so a broken workflow fails here instead of on the day it's needed: one fixed version, checked against its checksum like the fonts below (`ACTIONLINT_VERSION` and `ACTIONLINT_SHA256` in `check.yml`)
- [`scripts/lint.sh`](../scripts/lint.sh): a syntax check of every script, `shellcheck` at every level (with the settings in [`.shellcheckrc`](../.shellcheckrc)), `pyflakes` on `scripts/build-site.py` and `node --check` on the website's scripts, with Ubuntu 26.04's own versions of each, and [ESLint](https://eslint.org) on the website's scripts (the versions in `package-lock.json`, with the rules in [`eslint.config.mjs`](../eslint.config.mjs)). Run it yourself with `bash scripts/lint.sh` (the setup installs its tools). The first run puts ESLint in `node_modules/`
- that actionlint and the Nerd Font are their newest releases: a newer one is a warning on the run, and fails the Monday run, since Dependabot can't update these two
- the system check before a new computer's setup (`bootstrap.sh`'s), and [`scripts/test-scripts.sh`](../scripts/test-scripts.sh): quick checks of the scripts that stay scripts (`dot`, `bootstrap.sh`, `install-app.sh`, the git hooks, the website's build, the VM test) (run it yourself with `bash scripts/test-scripts.sh`)
- the dot app, built once without the window (no GTK), for the jobs below, then dry runs of `dot fresh` (every step of setting up a new computer, including `dot install` and `dot apps`), `dot upgrade` on test files, and `dot install` (which also checks the pinned downloads), and none may change anything
- `dot install` (twice), a dry run of `dot apps`, and `dot upgrade` on test files
- the secret check, on every file and on the whole history (`--history`), and the website build
- the desktop settings, for real in a container without a screen ([`scripts/test-desktop.sh`](../scripts/test-desktop.sh)): `dot install` must load every saved setting, the dock and the wallpaper
- the website's choices: `dot install` with only some parts chosen must link only those, and `dot check` must show the rest as "not chosen"

A `windows` job, on `windows-2025`, compiles the app's shared logic without Ubuntu's parts and runs the test in `crates/dot-core/src/os/windows.rs`. Nothing is released for Windows yet.

### A test in a virtual machine

A container has no real desktop, no restart and no first sign-in. For the whole thing, as on a new computer, `dot vm` ([`scripts/test-vm.sh`](../scripts/test-vm.sh)) does it in a GNOME Boxes virtual machine, with nothing to click:

```bash
dot vm
```

1. The first time, it installs a fresh Ubuntu 26.04 by itself (about 15 minutes) and keeps it as a snapshot, "clean". It uses the newest Ubuntu 26.04 desktop ISO in Boxes' folder (`~/.var/app/org.gnome.Boxes/data/gnome-boxes/isos/`), checked against Ubuntu's checksums, and offers to download one if there's none.
2. Each test goes back to that snapshot, signs in, and runs the website's command in a terminal: what's on GitHub, so push first (it warns about commits that aren't).
3. The setup ends with a restart. After it, `dot check` runs in a new terminal.

It passes when the setup ends with "✔ All done" and `dot check` finds nothing wrong except what a new computer can't have until you do it by hand (signed commits, the Obsidian vault, automatic backups, Brave's extensions: `EXPECTED` in the script). Each run's output, the command it used and a screenshot are kept in `~/.cache/dotfiles-vm/runs/`. To test what you'd pick on the website, put it in front: `DOTFILES_CHOICES='terminal desktop' dot vm` (also `DOTFILES_SKIP` and `DOTFILES_REF`). The git name and email are filled in as on the website's form, with a test identity (`Dotfiles Test`) unless you give `DOTFILES_GIT_NAME` and `DOTFILES_GIT_EMAIL`: left empty, the setup would ask for them at the start, with no one there to press Enter.

**The download cache.** Every test starts from a fresh Ubuntu, so it would download the same 2.5 GB of packages each time, and the connection is the slow part (as fast in the machine as on this computer). So a second disk that isn't part of the snapshot, `dotfiles-test-cache.qcow2` next to the machine's own, keeps apt's downloads from one test to the next. apt still gets the signed package lists every time and checks each file against them before using it, so the setup is the same, and only new versions download. After each test, `apt autoclean` drops old versions, so it stays at about the size of one setup's packages (2.5 GB). `dot vm --no-cache` downloads everything instead, like a real new computer: worth a run before setting one up. The makers' servers themselves are checked either way, by the [GitHub checks](#github-checks) every Monday.

The machine shows in Boxes as **Dotfiles test** (`dot vm open` starts and shows it). You can watch a test there, but closing the Boxes window saves (pauses) every running machine, and the test then starts it again from where it was. In it, the user is `tester` with the password `dotfiles`, signed in automatically and allowed sudo without a password, so the test needs no one at the keyboard. The script sends commands in through the guest agent (`qemu-guest-agent`, which the install adds), so the machine needs no SSH. It's yours to look around in after a test. The next test starts from the snapshot again. `dot vm create` makes a new fresh Ubuntu, for example after a new point release of the ISO, and `dot vm delete` removes the machine, its disk and the download cache.

### Pinned downloads

The fonts aren't in this repo. `dot install` downloads one fixed version of each and uses it only if its checksum matches, so every computer gets the same files and a changed file is never used:

| What | Where (in [`crates/dot-core/src/fonts.rs`](../crates/dot-core/src/fonts.rs)) |
|---|---|
| RobotoMono Nerd Font | `NERD_FONT_VERSION` (a Nerd Fonts release) and `NERD_FONT_SHA256` (of its `RobotoMono.tar.xz`) |
| Roboto Mono | `ROBOTO_MONO_URL` (a commit of Google Fonts' repo) and `ROBOTO_MONO_FILES` |

The wallpaper is in the repo itself, in [`setup/wallpaper/`](../setup/wallpaper/) (its MIT licence is in [`licenses/wallpaper.txt`](../licenses/wallpaper.txt)). To use another, replace the file there, keeping its name (or change `wallpaper()` in `crates/dot-core/src/ubuntu/install.rs`, and `WALLPAPER` in `scripts/test-desktop.sh`).

To move to a newer version, change the address, download the file and put its checksum next to it:

```bash
curl -fsSL -o /tmp/f "<new address>" && sha256sum /tmp/f
```

The Monday check run tells you when Nerd Fonts has a newer release. Nerd Fonts publishes its checksums with each release (`SHA-256.txt`), so you can compare. Then run `DRY_RUN=1 dot install --yes`: it downloads and checks the files without installing them. After the change, `dot check` shows ✘ on each computer until `dot install` has put the new version there.

The workflows name each action by its commit ID, with the version as a comment (`actions/checkout@3d3c42e… # v7.0.1`), since a tag like `v7` can be moved to other code. Dependabot ([`.github/dependabot.yml`](../.github/dependabot.yml)) looks for new releases every week and opens one pull request that moves them all, ID and comment. The check workflow runs on it, so merge it once it's green, after reading the release notes of any new major version. To update one by hand instead, find its newest release and that release's commit ID:

```bash
gh release view --repo actions/checkout --json tagName --jq .tagName   # e.g. v7.0.1
gh api repos/actions/checkout/commits/v7.0.1 --jq .sha
```

Then replace the commit ID and the version comment on every line that uses it (`grep -rn 'actions/checkout@' .github/workflows`), and read the release notes for a new major version. `grep -rhn 'uses:' .github/workflows` lists them all. Pushing runs both workflows on the new versions.

actionlint is pinned the same way as the fonts: `ACTIONLINT_VERSION` and `ACTIONLINT_SHA256` in `check.yml`, from the release's `checksums.txt`. ESLint is in `package.json` and `package-lock.json`, and Dependabot updates those too, in a pull request of its own.

GitHub also guards the repo itself (**Settings → Rules → Rulesets**): `main` can't be force-pushed or deleted, and release tags (`v*`) can't be moved or deleted, so `DOTFILES_REF=v2.0.0` always sets up the same code. Dependabot alerts and security updates are on, so a security advisory for anything Dependabot watches shows up under **Security** with a pull request that fixes it.

The result shows on the repo's [Actions](https://github.com/ronaldo-kwan/dotfiles/actions) tab. To run the lint checks locally (the setup installs their tools, and [before each push](#checks-before-pushing) they run by themselves):

```bash
bash ~/code/github/dotfiles/scripts/lint.sh
```

## The website and choices

The website ([ronaldo-kwan.github.io/dotfiles](https://ronaldo-kwan.github.io/dotfiles/), source in `site/`) turns what a visitor picks into settings for the scripts:

| Setting | Meaning |
|---|---|
| `DOTFILES_CHOICES='terminal desktop app:chrome pkg:vlc flatpak:org.mozilla.firefox ...'` | Set up only these |
| `DOTFILES_SKIP='claude-md app:steam'` | Everything except these (the site uses whichever is shorter) |
| `DOTFILES_GIT_NAME` / `DOTFILES_GIT_EMAIL` | Your name and email for git, without asking |

`bootstrap.sh` saves the choices in `~/.config/dotfiles/choices` (`-name` lines are skipped items), and every script follows them from then on, including `dot check`, which shows unchosen parts as "not chosen". Delete that file to go back to everything.

The site's app lists come from the repo: `scripts/build-site.py` reads `site/apps.json` (what `dot apps` sets up, as the app lists it) and `setup/`. So does the docs site ([ronaldo-kwan.github.io/dotfiles/docs](https://ronaldo-kwan.github.io/dotfiles/docs/), source in `site/docs/`): it turns `README.md` (from *Set up a new computer* to *More*) and the pages in `docs/` into HTML, with the README's screenshots, and builds the `dot` page from the app's own table and help (`site/commands.json`), so the docs never say something the repo doesn't. The installer is laid out like the dot app's Apps page, in GNOME's look (`site/index.css`): categories down the side, a card with a switch for each thing, and the command in a bar at the bottom, and the desktop picture next to its intro is the README's (`docs/images/desktop.webp`, copied in by the build). The installer and the docs share the light/dark switch and the fields (`site/style.css`, `site/common.js`, and `site/theme.js`, which puts the saved theme on before the page is drawn). Both pages carry a Content-Security-Policy that lets only the site's own files load or run, so no inline `<script>`, `<style>` or `style="…"`: put code and styles in the `.js` and `.css` files. The `website` workflow ([`.github/workflows/pages.yml`](../.github/workflows/pages.yml)) rebuilds and publishes it on every push to `main` that touches any of them. On a pull request it only builds the site, so a mistake shows up before merging and nothing is published.

If a deploy fails, use **Re-run failed jobs** on the run: the build and the deploy are separate jobs, so only the deploy runs again, with the site the build already uploaded. Don't use **Re-run all jobs**: the build would upload the site a second time, and the deploy stops when it finds two. If the build itself failed, start a new run instead (**Run workflow** on the `website` workflow, or `gh workflow run pages.yml`).

> [!NOTE]
> A new app in `dot apps` (an entry in `crates/dot-core/src/ubuntu/apps.rs` whose choice starts with `app:`) needs a description in `APP_DESCRIPTIONS` in `scripts/build-site.py`, and every new thing the installer offers (an app, a package in `setup/apt-packages.txt`, a Flatpak) needs its category and icon in `LOOK` there. The build stops with a message if either is missing. A package's or Flatpak's name and line come from its comment in the list (`# Name, what it does`), or from `PACKAGE_NAMES` / `FLATPAK_NAMES` when the comment doesn't give them. It also stops if a link in the docs points at a heading that doesn't exist, or a `dot` command has no help. A new page in `docs/` goes in `DOC_PAGES` there. To preview the site: `python3 scripts/build-site.py && python3 -m http.server -d site`, then open `localhost:8000` (the installer) and `localhost:8000/docs/`.

## The README screenshots

[`docs/images/desktop.webp`](images/desktop.webp) is taken from the `ubuntu-dotfiles-test` virtual machine in GNOME Boxes, so it shows a fresh install rather than this computer.

1. Start `ubuntu-dotfiles-test` in Boxes, log in, open Ghostty in `~/code/github/dotfiles` and run `fastfetch && ls`. Close anything else.
2. With the Boxes window still open, capture the machine's screen (Boxes comes with `virsh`):

   ```bash
   flatpak run --filesystem=/tmp --command=virsh org.gnome.Boxes -c qemu:///session screenshot ubuntu-dotfiles-test --file /tmp/vm.png
   ```

3. Swap red and blue, and save it at 1920 pixels wide:

   ```bash
   python3 -c "
   from PIL import Image
   im = Image.open('/tmp/vm.png').convert('RGB'); r, g, b = im.split()
   im = Image.merge('RGB', (b, g, r))
   im.resize((1920, round(1920 * im.height / im.width)), Image.LANCZOS).save('docs/images/desktop.webp', quality=85, method=6)"
   ```

> [!IMPORTANT]
> Don't skip the swap. The screenshot comes out with red and blue the wrong way round: the night sky shows orange. Afterwards the terminal's background should be close to Catppuccin Mocha's `#1e1e2e`.

If a picture shows something new, update the `alt` text and caption under it in `README.md`.

The window's pictures, [`docs/images/window-overview.webp`](images/window-overview.webp) and [`docs/images/window-health.webp`](images/window-health.webp), come from `bash scripts/see-window.sh`, which runs the window with a scratch home folder, so they show a fresh setup rather than this computer. Open the address it prints, make the browser wide enough that the whole window shows, take a screenshot of each page, and crop it just inside the window's shadow with its corners rounded (12 pixels) and see-through, so it looks right in GitHub's light and dark themes.

## Releases

A release marks a version that set up a real computer properly, so there's a known-good one to go back to. Installs still come from `main`, and a release changes nothing for them. They're numbered `vMAJOR.MINOR.PATCH`:

| Bump | When | Example |
|---|---|---|
| Major (`v2.0.0`) | A setup from scratch works differently: a new Ubuntu release, or something removed or replaced | Moving to Ubuntu 28.04 |
| Minor (`v1.1.0`) | Something new: an app, a setting, a `dot` command | Adding an app |
| Patch (`v1.0.1`) | Fixes only | A changed download address |

The tag is the [dot app](#the-rust-app)'s version, since each release has the app built from it (the release workflow stops when they differ). To make one, after a setup has worked:

1. Set the new version: `version` in `Cargo.toml`, then `cargo update --workspace --offline`, which puts it in `Cargo.lock` too. Commit both and push.
2. Wait for the [GitHub checks](#github-checks) to pass on that commit.
3. Tag it, signed like the commits, and push the tag. The release workflow builds the app's .deb and makes the release ([Its releases](#its-releases)):

   ```bash
   git tag -s v3.1.0 -m "v3.1.0: <one line on what's new>" && git push origin v3.1.0
   ```

4. Add notes to it, grouped as **Features**, **Fixes**, **CI** and **Docs** (see [v1.0.0](https://github.com/ronaldo-kwan/dotfiles/releases/tag/v1.0.0)). `git log --oneline v3.0.0..v3.1.0` lists what went in:

   ```bash
   gh release edit v3.1.0 --notes-file notes.md
   ```

5. Pin its .deb, so new computers get this app:

   ```bash
   bash scripts/pin-release.sh v3.1.0     # checks its SHA-256 and build provenance, writes dist/app.pin
   git add dist/app.pin && git commit -m "Pin the dot app v3.1.0" && git push
   ```

6. Rebuild the website, so its **The latest release** switch offers the new one (it reads the newest `v*` tag when it's built):

   ```bash
   gh workflow run pages.yml --repo ronaldo-kwan/dotfiles
   ```

To set up a new computer from a release instead of `main`, tick **The latest release** on the website. That adds `DOTFILES_REF=v3.1.0` to the command, and `bootstrap.sh` sets up from that release: it puts the computer's `main` back to that version, and installs that release's own app (its pin comes from the commit after the tag, on `main`).

From then on it's like any computer that's behind GitHub: `dot check` and the weekly reminder say GitHub has new commits, and `dot pull` brings it up to the newest version. `dot push` waits until you've pulled.

## The Rust app

`dot` is a Rust app: a GNOME window, plus the same commands in a terminal. It replaced the bash `dot`, its scripts in `bin/` and gum one part at a time, each moving only once the Rust version did what the script did (parity tests compared the two, until the script went). [The window](#the-dot-window) has pages of its own for `dot push`, `dot pull`, `dot install`, `dot apps`, `dot upgrade --sources-only` and `dot check --fix`, and runs `dot check` in the background for its Health page (the steps as they go, what a save would commit with its message to change, after a pull buttons to apply it, the first time, your name and email for commits, and for `dot apps` a checklist of what's left to set up. Its root work asks for your password once, through GNOME). `dot ssh` runs in a terminal page, since it asks there. `dot install` links the config files itself, in place of GNU Stow, the same links. `dot vm` stays a script (`scripts/test-vm.sh`). `bootstrap.sh` installs the app first on a new computer. On one without it, the dotfiles' own `dot` offers [`scripts/install-app.sh`](../scripts/install-app.sh), which installs the pinned release (and so does `dot check` when the app is older than the pin).

The `dot()` function in `.bashrc` runs the app (`/usr/bin/dotfiles`: Graphviz has `/usr/bin/dot`), and the dotfiles' own `dot` without it. The Rust tests: `choices.rs` (what was chosen on the website) and `git_messages.rs` (the commit message `dot push` writes, and the lines it shows as changed), with the answers the bash versions gave. `apps.rs` (every app from its maker has its packages, the login screen's look, with test keys, update sources signed with another key, or with an extra key in the key file, are refused. `-- --ignored` also dry-runs dot apps over the network, where no step may fail), `crates/dot-core/tests/brave.rs` (what Brave's saved settings keep and leave out, putting them back into new and existing profiles, the policies, extensions, Shields and content filtering, on made-up profiles, and the repo's saved file written back byte for byte), `crates/dot/tests/snapshot.rs` (the desktop settings from a stand-in `dconf`, and a failed read leaving the saved ones as they were), `crates/dot/tests/check.rs` (the weekly reminder, with a stand-in `notify-send`, and no fixes without someone to ask), `crates/dot/tests/fresh.rs` (the same system check as `bootstrap.sh`'s on made-up systems, and with `-- --ignored` a dry run of dot fresh) and `fonts.rs` (a pinned download is only used when its checksum matches). `links.rs` checks the links are the ones Stow made before (relative, one per file, what's in the way kept as `.orig`), and `crates/dot/tests/upgrade.rs` that dot upgrade switches the apps' update sources back on. `cargo test -p dot-core --test fonts -- --ignored` also downloads the pinned fonts and checks them, as the weekly GitHub check does. Three files are made from the app, and the tests check they're up to date: `site/commands.json` (the website's `dot` page reads it), `site/apps.json` (the website's apps) and `packaging/dot.bash-completion` (tab completion, which the .deb installs). After changing them, write them again with `UPDATE_GENERATED=1 cargo test -p dot`.

| Folder | What it is |
|---|---|
| [`crates/dot-core`](../crates/dot-core) | The logic, without GTK, so the terminal, the window and the tests share it: shared modules, and Ubuntu's own in `src/ubuntu/` |
| [`crates/dot-privileged`](../crates/dot-privileged) | The short, fixed list of things the root helper will do, and how the app asks |
| [`crates/dot-helper`](../crates/dot-helper) | The root helper. The window starts it with `pkexec`, so GNOME asks for your password once per run, instead of sudo in a terminal |
| [`crates/dot-gui`](../crates/dot-gui) | The window (GTK 4 and libadwaita) |
| [`crates/dot`](../crates/dot) | The `dot` command: the terminal commands, and `dot --gui` for the window |
| [`packaging/`](../packaging) | The polkit policy, the app launcher and the icon, which the .deb installs |

**Where new code goes** in `crates/dot-core/src/`: it's shared (at the top of `src/`) unless it runs one system's tool (apt, Flatpak, GNOME, systemd), which goes in `ubuntu/`. Ubuntu's code uses shared code, never the other way round. What differs between operating systems, such as permissions and process groups, goes in `os/`, and what the window says, counts and sorts goes in `window/`, so `crates/dot-gui` holds widgets. [`crates/dot-core/tests/shared.rs`](../crates/dot-core/tests/shared.rs) enforces it: shared code may not use an Ubuntu module or `std::os::unix`, or run one of Ubuntu's tools it lists, and a function at the top of one of `dot-gui`'s files must be about widgets or the running app.

It's built with Ubuntu 26.04's own Rust, like the GitHub checks. `dot apps` installs what it needs when **dev** is chosen ([`setup/dev-packages.txt`](../setup/dev-packages.txt), and cargo-deb at the release build's version, and on the website it's off by default), and the health check says when Rust is older than `rust-version` in `Cargo.toml` or cargo-deb isn't the release build's. Or by hand:

```bash
sudo apt install cargo rustc rustfmt rust-clippy pkgconf libgtk-4-dev libadwaita-1-dev libvte-2.91-gtk4-dev
cargo run -p dot -- --gui          # the window
bash scripts/test-rust.sh          # the tests (also run before a push that changes crates/)
```

To see the window without touching this desktop (to check a change to it, or for Claude to look at it), [`scripts/see-window.sh`](../scripts/see-window.sh) builds the app and shows the window in a web browser at `http://127.0.0.1:8085`, through GTK's Broadway backend (`gtk4-broadwayd`, from `sudo apt install libgtk-4-bin`). It runs with a scratch home and a scratch clone of the dotfiles (what's committed), on a D-Bus of its own, with settings kept in memory. Ctrl+C stops it and removes them. Reload the page before each click: Broadway drops the input after the page changes.

**The root helper** (`crates/dot-helper`, its list in `crates/dot-privileged/src/ops.rs`) does only a fixed list of things, each checked before it runs: apt-get update, install and remove (package names only, never an option, and it waits while Ubuntu's own updates run), installing or removing a file at one of a few places (apt's update sources and keys, Brave's policies, the weekly and monthly jobs, the login screen's look, the DNS servers), the two debconf answers (VS Code's update source, the Microsoft fonts' licence), `dconf update`, the firewall's rules, restarting the DNS service (`systemctl restart systemd-resolved`), removing the Snap Firefox, the NVIDIA driver, Docker's NVIDIA runtime (`nvidia-ctk runtime configure`, then Docker restarted), adding you to the docker group (only the user who started the helper, as pkexec or sudo names them: the request names nobody), 32-bit packages for Steam, OBS's PPA, Proton's setup package, and putting the clock right. There's no "run this command". Programs run from the system's own folders, with the helper's environment, not yours. As you, it answers a ping and refuses the rest. `dot helper-ping --apt-update` checks the whole way: GNOME asks for your password, then `apt-get update` runs as root.

The helper only runs as root once it's installed, because `pkexec` only starts the copy in `/usr/libexec/dotfiles`, which nothing running as you can swap. So after changing the helper or `packaging/`, build and install the .deb, then check that it answers:

```bash
cargo install --locked cargo-deb --version 3.8.0   # once
bash scripts/dev-install.sh
dot helper-ping                                     # GNOME asks for your password
```

`sudo apt remove dotfiles` takes it off again.

### Its releases

A version tag (v3.0.0 or later) makes [`.github/workflows/release.yml`](../.github/workflows/release.yml) build the .deb on Ubuntu 26.04, check it installs and that its helper answers, and add it with its SHA-256 and a [build provenance attestation](https://docs.github.com/actions/security-for-github-actions/using-artifact-attestations) to the tag's release (it makes the release if there isn't one). Running it again for a tag that has its .deb keeps that one: a new build is never the same file, and the pinned SHA-256 would no longer match. `gh workflow run release.yml --repo ronaldo-kwan/dotfiles` builds it without publishing, kept with the run for a week.

**New computers get the app from a pinned release.** `bootstrap.sh` reads `dist/app.pin` (a release's .deb and its SHA-256), downloads that .deb, installs it only if its SHA-256 matches, then runs `dotfiles fresh`. Without a pin, a release from before the app (`DOTFILES_REF`) runs its own bash `fresh-install.sh`. A fork needs a release of its own first. `scripts/install-app.sh` installs the same pinned .deb on a computer set up before the app, and `dot check` says when the installed app is older than the pin (the window offers **Update…** on its Overview and Health pages). [Releases](#releases) has the steps to make and pin a new one.

`pin-release.sh` checks the build provenance with `gh attestation verify` when `gh` has it (2.49 or later). Ubuntu 26.04's `gh` (2.46) doesn't, so it then checks through GitHub's API that the repo holds an attestation saying its release workflow built that exact file from that tag, and says it's the weaker check: not the attestation's signature.

A tag can't hold its own pin (the .deb is built after it), so for a new computer set up from a release, `bootstrap.sh` looks for that release's pin in the commits after it on `main`, and set up from `main`, it gets the newest pin. Pin again when the app changes in a way new computers need, then [test it in a virtual machine](#a-test-in-a-virtual-machine).
