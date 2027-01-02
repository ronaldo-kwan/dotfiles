[README](../README.md) · [New computer](new-computer.md) · [Apps](apps.md) · [Brave on your phone](brave-phone.md) · [Maintenance](maintenance.md) · [Use it yourself](use-it-yourself.md) · **Files**

# What's in this repo

A map of every file and folder, and what each one is for.

**Contents**

- [Overview](#overview)
- [Linked config files](#linked-config-files)
- [Scripts](#scripts)
- [Snapshots (`setup/`)](#snapshots-setup)
- [Automation and the website](#automation-and-the-website)

## Overview

```text
dotfiles/
├── bootstrap.sh                      the one command for a new computer (stays here: its web address)
├── dot                               runs the dot app (or offers to install it)
├── crates/                           the dot app (Rust): setting up, saving, the window
├── home/                             config files, linked into ~ by dot install
│   └── bash/ git/ starship/ ghostty/ …
├── setup/                            snapshots: apps, extensions, desktop settings
├── scripts/                          snapshot, SSH, website, lint, the tests and the VM test
├── system/                           weekly and monthly jobs, Brave's settings
├── packaging/  dist/                 the app's .deb parts, and the release new computers get
├── licenses/                         licences of the Catppuccin themes and the wallpaper
├── site/                             the website: the installer, and the docs in docs/
├── docs/                             these pages (images/: the README screenshots)
├── .githooks/                        the secret check, and the checks before pushing
└── .github/                          GitHub checks, the website and Dependabot
```

> [!NOTE]
> Before v2.0.0 the scripts and config folders were at the top of the repo. `bootstrap.sh` still sets up those older releases, and `dot install` removes the links they left behind.

## Linked config files

The folders in `home/` are laid out as [GNU Stow](https://www.gnu.org/software/stow/) packages (`dot install` links them the same way Stow would). Each one is a "package" whose contents mirror your home folder, and the real files in `~` are links into this repo: `~/.bashrc` is a link to `home/bash/.bashrc`, for example.

| Package | Links to | What it is |
|---|---|---|
| `bash` | `~/.bashrc` | Aliases (`update`, the `dot` command, ...), history, and loading for ble.sh, Starship, zoxide, fzf, eza and bat, with ble.sh's colours as you type, and man pages in colour through bat |
| `git` | `~/.gitconfig` | `main` as the default branch, `gh` for GitHub sign-in, and includes for your per-computer name and email (`~/.config/git/user.gitconfig`) and signing (`~/.config/git/signing.gitconfig`) |
| `starship` | `~/.config/starship.toml` | The prompt: the shape of Starship's `tokyo-night` preset, in Catppuccin Mocha colours, with the Ubuntu logo, how long a slow command took, and a red `❯` after one that failed |
| `ghostty` | `~/.config/ghostty/` | Catppuccin Mocha (title bar too), a frosted-glass background (85% opaque, blurred behind by Blur my Shell), Nerd Font, a bar cursor with a smooth trail (`shaders/cursor-trail.glsl`: delete its `custom-shader` line to switch it off), a little extra line spacing, padding, the window's starting size |
| `btop` | `~/.config/btop/` | Catppuccin Mocha theme and settings |
| `lazygit` | `~/.config/lazygit/config.yml` | Catppuccin Mocha and Nerd Font icons |
| `bat` | `~/.config/bat/` | Catppuccin Mocha theme (`dot install` runs `batcat cache --build` for it), line numbers and git changes |
| `eza` | `~/.config/eza/theme.yml` | Catppuccin Mocha, blue accent, for `ls`, `ll` and `tree` |
| `fzf` | `~/.config/fzf/fzfrc` | Catppuccin Mocha colours, and the list in a rounded box under the command line (Ctrl+R, Ctrl+T, Alt+C) |
| `fastfetch` | `~/.config/fastfetch/config.jsonc` | System info with Nerd Font icons in Catppuccin colours |
| `terminal-default` | `~/.config/xdg-terminals.list`, `~/.local/share/applications/org.gnome.Ptyxis.desktop` | Makes Ghostty the default terminal, and hides Ubuntu's built-in Terminal (Ptyxis) from the app grid and search so typing "ter" finds Ghostty first |
| `vscode` | `~/.config/Code/User/settings.json` | Theme, fonts, ligatures |
| `claude` | `~/.claude/CLAUDE.md` | Personal instructions for Claude Code. With them, `dot push` also saves Claude Code's settings (`~/.claude/settings.json`, the whole file, as `setup/apps/claude-settings.json`, not linked, since Claude Code writes that file itself), and `dot install` puts them back and turns off Claude Code's credit lines in commits and pull requests (`"attribution"`) |
| `systemd` | `~/.config/systemd/user/dotfiles-reminder.*` | The [weekly reminder](maintenance.md#weekly-reminder) |
| `fontconfig` | `~/.config/fontconfig/fonts.conf` | Makes Roboto the sans-serif, serif and system-ui font and Roboto Mono the monospace font in every app |
| `bottles` | `~/.local/share/applications/com.usebottles.bottles.desktop` | Makes Bottles always open on its Library tab (on its own it reopens the tab used last). Linked when Bottles is chosen |

> [!NOTE]
> Flatpak apps don't read `~/.config`, so `dot install` also copies `fonts.conf` into each Flatpak app's own folder (`~/.var/app/<id>/config/fontconfig/`).

## Scripts

### Setting up

| File | What it is |
|---|---|
| `bootstrap.sh` | The one command for a fresh Ubuntu: installs git and gh, downloads the repo, installs the dot app pinned in `dist/app.pin` and starts `dot fresh` |
| `crates/dot-core/src/ubuntu/fresh.rs` | `dot fresh`: sets up a freshly installed Ubuntu in one go: system and firmware update, tools (the Flatpak apps start installing in the background there), then the two below, and a restart that waits for any other software update to finish |
| `crates/dot-core/src/ubuntu/install.rs` | `dot install`: configs, fonts, Flatpak apps, extensions, settings, the secret check and the reminder (no sudo) |
| `crates/dot-core/src/ubuntu/apps.rs` | `dot apps`: apps from their makers' sources (each source added and checked, then all their packages installed in one go), the NVIDIA driver, Steam on the NVIDIA card, weekly updates, monthly clean-up, Snap Firefox removal (as root, through the app's root helper) |
| `crates/dot-core/src/ubuntu/upgrade.rs` | `dot upgrade`: after upgrading Ubuntu to a new release, switches app update sources back on and puts everything back |
| `scripts/install-app.sh` | Installs the pinned dot app on a computer set up before it (`dot` offers it there, and `dot check` when the app is older than the pin) |

### Everyday

| File | What it is |
|---|---|
| `dot` | Runs the dot app (`/usr/bin/dotfiles`) with what you typed. `.bashrc`'s `dot()` runs the app directly and adds `dot cd`. This file is for a computer without the app yet: it offers to install the pinned release first |
| `crates/dot-core/src/ubuntu/check.rs` | The health check (`dot check`): what it looks at and what each fix does, and `--notify` is the weekly reminder |
| `crates/dot-core/src/ssh.rs` | `dot ssh`: SSH key, signed commits, adding the key to GitHub |
| `crates/dot-core/src/applied.rs` | Which version of each saved setting this computer last applied or saved, so `dot push` doesn't undo another computer's |
| `crates/dot-core/src/ubuntu/snapshot.rs` | `dot push`: writes the snapshots in `setup/` (the desktop settings, `apps/` and the lists) |
| `scripts/test-scripts.sh` | Quick checks of the scripts that stay scripts: `dot`, `bootstrap.sh`, `install-app.sh`, the git hooks, the website's build, the VM test and `see-window.sh`, in four groups at once (a few seconds). GitHub's checks and the checks before each push run it |
| `docs/brave-phone.md` | How to set Brave on Android the same as the laptop (a phone can't get it from the dotfiles) |
| `docs/use-it-yourself.md` | How to fork this setup and make it yours |
| `crates/dot-core/src/ubuntu/brave.rs` | Saves and puts back Brave Origin's own settings: an allowlist from its profile (and its content filtering, from `Local State`), never the account, tabs or per-site parts (used by `dot push`, `dot install`, `dot apps` and `dot check`) |
| `scripts/lint.sh` | Looks for mistakes in the scripts without running them: syntax, `shellcheck` (every script at once), `pyflakes`, `node --check` and ESLint, and for em dashes and semicolons in the project's writing. GitHub's checks run it, and so do the checks before a push that changes scripts |
| `scripts/no-semicolons.py` | Finds semicolons in the docs, comments and messages, leaving alone the ones code needs. `scripts/lint.sh` runs it |
| `scripts/see-window.sh` | Shows the dot app's window in a web browser (GTK's Broadway backend, at `http://127.0.0.1:8085`), with a scratch home and a scratch clone of the dotfiles, so this desktop is left alone. `--dry-run` prints what it would run ([how](maintenance.md#the-rust-app)) |
| `scripts/test-rust.sh` | The dot app's own tests. GitHub's checks run it, and so do the checks before a push that changes `crates/` |
| `scripts/dev-install.sh` | Builds the dot app's .deb from this folder and installs it, to try a change to it ([how](maintenance.md#the-rust-app)) |
| `scripts/pin-release.sh` | Pins a release's .deb in `dist/app.pin`, after checking it, so new computers get that one ([how](maintenance.md#releases)) |
| `scripts/test-desktop.sh` | Loads the saved desktop settings and checks each one, and only runs in GitHub's checks (it changes desktop settings) |
| `scripts/test-vm.sh` | `dot vm`: tests the whole setup like a new computer, in a GNOME Boxes virtual machine: a fresh Ubuntu, the website's command, the restart, then `dot check`. Keeps apt's downloads on a cache disk between tests, so later ones take about 7 minutes ([how](maintenance.md#a-test-in-a-virtual-machine)) |

### The dot app's code

The modules at the top of `crates/dot-core/src/` use nothing of Ubuntu's ([where new code goes](maintenance.md#the-rust-app)).

| File or folder | What it is |
|---|---|
| `crates/dot-core/src/ubuntu/` | What drives Ubuntu's own tools: apt, Flatpak, GNOME, systemd |
| `crates/dot-core/src/os/` | What differs between operating systems: running a file, permissions, process groups, file stamps, the home folder |
| `crates/dot-core/src/window/` | What the window says, counts and sorts, without its toolkit |
| `crates/dot-core/src/findings.rs` | Collects what a check finds, and runs its fixes |
| `crates/dot-core/src/steps.rs` | Runs setup steps, and holds the ones every system shares |
| `crates/dot-core/src/save.rs` | `dot push`: saving to GitHub |
| `crates/dot-core/src/app.rs` | One app as the Apps page shows it |
| `crates/dot-core/src/github.rs` | The GitHub CLI's permission to add SSH keys |

## Snapshots (`setup/`)

Written by `dot push` and restored by `dot install`, except `apt-packages.txt` and `dev-packages.txt`, which `dot apps` installs (**Save** on the window's [Apps page](apps.md#the-apps-page) adds to the first, and otherwise you edit them by hand).

| File | What it is |
|---|---|
| `git-identity` | Name and email suggested for git commits, and saved per computer in `~/.config/git/user.gitconfig` |
| `vscode-extensions.txt` | VS Code extensions (the Catppuccin theme). Like `flatpaks.txt`, `dot push` only adds to it: delete a line to stop every computer getting that extension |
| `apt-packages.txt` | Ubuntu packages I installed myself: VLC, qBittorrent, Tweaks, Extension Manager, Backups and rclone (for Google Drive), Software with Flathub, GNOME wallpapers and sounds, codecs, vainfo, the Roboto font. `-name` lines are installed here on purpose but not wanted on new computers |
| `dev-packages.txt` | Ubuntu packages to build the dot app itself (the **dev** choice): Rust and GTK 4's development files |
| `flatpaks.txt` | Flatpak apps: Discord, Obsidian, Firefox and others. `dot push` adds the ones you install and never takes one off, even if it isn't installed on this computer: to stop every computer getting an app, delete its line. `-id` lines, as in `apt-packages.txt`, are kept off new computers |
| `gnome-desktop.dconf` | Desktop look: Adwaita theme and icons, Roboto fonts, dark mode, blue accent, close-only window buttons, 4 fixed workspaces, and which extensions are on or off (Ubuntu Dock, desktop icons and web search are off) |
| `desktop-settings.dconf` | Window shortcuts (<kbd>Super</kbd> + <kbd>W</kbd>, <kbd>Super</kbd> + <kbd>1</kbd>–<kbd>4</kbd> for workspaces), the screenshot shortcut, power (never sleep on AC), sound theme, Files list view, file dialogs, search order, the Backups schedule, Text Editor and Ptyxis settings |
| `gnome-shortcuts.dconf` | Custom keyboard shortcuts: <kbd>Super</kbd> + <kbd>C</kbd> / <kbd>X</kbd> / <kbd>T</kbd> / <kbd>E</kbd> / <kbd>F</kbd> / <kbd>O</kbd> |
| `gnome-extension-settings.dconf` | Settings for Caffeine, Clipboard Indicator, Ubuntu Dock, Tiling Assistant |
| `dock-favorites.txt` | Apps pinned to the dock, in order |
| `gnome-extensions.txt` | GNOME extensions that `dot install` installs from extensions.gnome.org. A `-id` line is one switched off on every computer: downloaded, but left off |
| `apps/` | Display settings (`monitors.xml`: scale and resolution, without the screen's serial number, put back only on a computer with the same screen), apps that start at login (only Flatpak apps from `flatpaks.txt`, since only those are put back), default apps (Brave Origin as browser, Showtime for video, Calendar), qBittorrent settings and theme, Obsidian vault settings, theme and the list of community plugins (not the notes or the plugins themselves), Brave Origin's own settings (`brave-settings.json`: an allowlist, see [Apps](apps.md#your-own-brave-settings)), Claude Code's settings (`claude-settings.json`: all of `~/.claude/settings.json`, with the Claude Code instructions chosen. A token in it is stopped by the [secret check](maintenance.md#secret-check-before-commits)), and Storyteller's `storyteller/compose.yaml` (written by hand, not by `dot push`, and its secret key stays on each computer, see [Apps](apps.md#what-else-it-sets-up)). Cookies and window sizes are left out, and home-folder paths are stored as `@HOME@` |
| `wallpaper/` | The wallpaper (`tropic_island_night.jpg` from [catppuccin-wallpapers](https://github.com/zhichaoh/catppuccin-wallpapers). Its MIT licence is in `licenses/wallpaper.txt`). `dot install` copies it to `~/Pictures/Wallpapers/current`. `catppuccin-tropic-island-night-16x10.jpg` is a 16:10 crop of it for 16:10 screens (not set by `dot install`). `login-blurred.jpg` is a blurred, darkened copy for the login screen (`dot apps`) |
| `keys/chatgpt.asc` | OpenAI's public signing key for the ChatGPT app's update source (OpenAI doesn't publish it at an address of its own). `dot apps` checks its fingerprint |

## Automation and the website

| File | What it is |
|---|---|
| `system/etc/` | The weekly update and monthly clean-up jobs (`@USER@` is replaced by your username when installed), and Brave Origin's settings (`brave/policies/managed/dotfiles.json`) |
| `.githooks/pre-commit` | The [secret check](maintenance.md#secret-check-before-commits) |
| `.githooks/commit-msg` | The [check on commit messages](maintenance.md#no-ai-credit-in-commit-messages): no AI credit lines |
| `.githooks/pre-push` | The [checks before pushing](maintenance.md#checks-before-pushing): `test-scripts.sh`, and `lint.sh` when a push changes scripts |
| `.shellcheckrc` | `shellcheck`'s settings for every script (and why each one is there) |
| `package.json`, `package-lock.json`, `eslint.config.mjs` | ESLint for the website's scripts (`scripts/lint.sh` runs it, and `node_modules/` isn't saved). Nothing here goes on the computers |
| `SECURITY.md` | How to report a security problem privately (GitHub's private vulnerability reporting is on) |
| `.editorconfig` | How editors write the files: UTF-8, Unix line endings, spaces, a newline at the end |
| `.github/workflows/check.yml` | The [GitHub checks](maintenance.md#github-checks) |
| `.github/workflows/pages.yml` | Builds and publishes the website |
| `.github/workflows/release.yml` | Builds the dot app's .deb for a version tag and adds it to that release ([how](maintenance.md#its-releases)) |
| `.github/dependabot.yml` | Opens a pull request each week when the workflows' actions have new releases |
| `site/` | The [website](https://ronaldo-kwan.github.io/dotfiles/): pick options and get your own command (`index.html`, `index.css`, `app.js`). `docs/` is the [docs site](https://ronaldo-kwan.github.io/dotfiles/docs/) with these pages (`docs/index.html`, `docs/docs.js`, `docs/docs.css`). Both use `style.css`, `common.js` and `theme.js` (the saved light/dark choice, before the page is drawn). `options.json` and `docs/docs.json` are generated |
| `scripts/build-site.py` | Writes `site/options.json` from `site/apps.json` (what `dot apps` sets up, written by the app's tests) and the lists in `setup/`, and `site/docs/docs.json` from `README.md`, `docs/` and `dot`'s own help, so the site matches the scripts |
