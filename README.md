<div align="center">

# dotfiles

**My Ubuntu 26.04 GNOME setup: one command on a new computer, one window to keep it that way.**

[![check](https://github.com/ronaldo-kwan/dotfiles/actions/workflows/check.yml/badge.svg)](https://github.com/ronaldo-kwan/dotfiles/actions/workflows/check.yml)
[![website](https://github.com/ronaldo-kwan/dotfiles/actions/workflows/pages.yml/badge.svg)](https://ronaldo-kwan.github.io/dotfiles/)
[![Ubuntu 26.04](https://img.shields.io/badge/Ubuntu-26.04-E95420?logo=ubuntu&logoColor=white)](https://ubuntu.com/download/desktop)
[![MIT licence](https://img.shields.io/badge/licence-MIT-blue)](LICENSE)

<br>

<img src="docs/images/desktop.webp" alt="The finished desktop: Ghostty with fastfetch, the dotfiles folder and the Tokyo Night prompt, in Catppuccin colours over a Catppuccin island wallpaper" width="900">

<sub>A fresh Ubuntu 26.04 right after setup.</sub>

</div>

## Set up a new computer

1. Install Ubuntu 26.04. On a Lenovo Legion 5, read [Before installing Ubuntu](docs/new-computer.md#before-installing-ubuntu) first.
2. Open a terminal (<kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>T</kbd>) and run:

   ```bash
   bash <(wget -qO- https://raw.githubusercontent.com/ronaldo-kwan/dotfiles/main/bootstrap.sh)
   ```

3. Type your name and email for git, press <kbd>Enter</kbd> for **Yes to everything**, and type your password once. It runs by itself and restarts at the end.

> [!TIP]
> Only want some of it? [The website](https://ronaldo-kwan.github.io/dotfiles/) lets you pick groups and single apps, then gives you your own command.

Explained step by step in [Setting up a new computer](docs/new-computer.md).

## Then keep it in one window

Type `dot` to open the window. The Overview says whether anything is unsaved or new on GitHub. Health checks this computer and fixes what it can. Apps and Add-ons install or remove what you use ([more](docs/maintenance.md#the-dot-window)).

<p align="center">
<img src="docs/images/window-overview.webp" alt="The Overview: everything is on GitHub, and a bar for this computer's checks" width="49%">
<img src="docs/images/window-health.webp" alt="Health: how many checks are fine, and Fix in 6 steps, with what each step does" width="49%">
</p>

<sub>The Overview and Health, on a computer that was just set up.</sub>

Rather type? `dot push` saves your settings and notes, `dot pull` gets what you saved on another computer, `dot check` runs Health in the terminal, and `dot help` lists the rest ([when to run what](docs/maintenance.md#when-to-run-what)).

## What you get

- **Terminal:** Ghostty, bash with [ble.sh](https://github.com/akinomyoga/ble.sh), the [Starship](https://starship.rs) prompt, fzf, zoxide, eza, bat, btop and lazygit, in Catppuccin Mocha with the RobotoMono Nerd Font.
- **Desktop:** Adwaita dark, Roboto fonts, frosted glass on the top bar, GNOME extensions, shortcuts and the dock, with the login and lock screens to match.
- **Apps:** Chrome, Brave, VS Code, Claude, ChatGPT, Steam and more, from their makers, Ubuntu and Flathub.
- **Upkeep:** weekly updates, a monthly clean-up, a reminder to save, and a secret check before every commit.

## More

- [The docs](https://ronaldo-kwan.github.io/dotfiles/docs/): [setting up](docs/new-computer.md), [apps](docs/apps.md), [keeping things up to date](docs/maintenance.md), [Brave on your phone](docs/brave-phone.md) and [every file](docs/files.md).
- [Use it yourself](docs/use-it-yourself.md): fork it and swap in your own apps and settings.
- Found a security problem? Please report it privately: see [SECURITY.md](SECURITY.md).

Built in Rust with [GTK 4](https://gtk.org) and [libadwaita](https://gnome.pages.gitlab.gnome.org/libadwaita/). The config folders are laid out as [GNU Stow](https://www.gnu.org/software/stow/) packages. Colours by [Catppuccin](https://catppuccin.com). The wallpaper is from [catppuccin-wallpapers](https://github.com/zhichaoh/catppuccin-wallpapers). [MIT](LICENSE) licence. The Catppuccin themes and the wallpaper keep their own MIT licences, in [`licenses/`](licenses/).
