#!/usr/bin/env bash
# The apps that dot apps sets up (crates/dot-core/src/apps.rs), as dot uninstall
# (bin/uninstall.sh) and the website (scripts/build-site.py) read them, until they move
# into the dot app too: the list, what each app from its maker adds, and the login screen's
# files. Load bin/lib.sh first. crates/dot-core/tests/parity_apps.rs keeps it the same as
# the app's.
# shellcheck disable=SC2034  # the settings below are used by the scripts that load this

# Where apt keeps update sources and their signing keys
APT_SOURCES=/etc/apt/sources.list.d APT_KEYS=/usr/share/keyrings
# Brave Origin's settings, as policies (docs/apps.md): locked ones, and the saved search
# engine and startup choice.
BRAVE_POLICY=brave/policies/managed/dotfiles.json
BRAVE_RECOMMENDED=brave/policies/recommended/dotfiles.json

# --- What it sets up -------------------------------------------------------------------
# One line per entry, in order: choice (lib.sh: chosen; "pkg:*" = any Ubuntu app
# picked)|name|verb (empty = Install). scripts/build-site.py reads this list for the
# website: entries whose choice is app:... are offered as single apps.
APPS=(
  "app:chrome|Google Chrome|"
  "app:brave-origin|Brave Origin|"
  "app:code|VS Code|"
  "app:claude|Claude Desktop|"
  "app:claude-code|Claude Code (the claude command)|"
  "app:chatgpt|ChatGPT (with Codex)|"
  "app:protonvpn|Proton VPN|"
  "app:obs|OBS Studio|"
  "app:onlyoffice|ONLYOFFICE|"
  "app:steam|Steam|"
  "pkg:*|Ubuntu apps (VLC, qBittorrent, Tweaks, Backups, codecs and more: setup/apt-packages.txt)|"
  "nvidia|NVIDIA graphics driver|"
  "nvidia|Steam on the NVIDIA card (32-bit library, shortcut)|Set up"
  "updates|weekly automatic updates (/etc/cron.weekly/system-update)|Set up"
  "updates|monthly clean-up of unused packages (/etc/cron.monthly/system-cleanup)|Set up"
  "desktop|the login screen: blurred wallpaper, dark theme, blue accent, Roboto|Set up"
  "firewall|the firewall (ufw), blocking connections from outside|Switch on"
  "nosnapfirefox|Ubuntu's Snap Firefox (you use the Flatpak one)|Remove"
)

# What each app from its maker adds to the system, by its choice: its packages, then
# the update source and key files it adds (a ppa: is removed with add-apt-repository).
# dot uninstall --apps removes these.
declare -gA APP_PARTS=(
  [app:chrome]="google-chrome-stable|$APT_SOURCES/google-chrome.sources $APT_SOURCES/google-chrome.list $APT_KEYS/google-chrome.gpg"
  [app:brave-origin]="brave-origin|$APT_SOURCES/brave-browser-release.sources $APT_KEYS/brave-browser-archive-keyring.gpg /etc/$BRAVE_POLICY /etc/$BRAVE_RECOMMENDED"
  [app:code]="code|$APT_SOURCES/vscode.sources $APT_SOURCES/vscode.list $APT_KEYS/microsoft.gpg"
  [app:claude]="claude-desktop|$APT_SOURCES/claude-desktop.list $APT_KEYS/claude-desktop-archive-keyring.asc"
  [app:claude-code]="claude-code|$APT_SOURCES/claude-code.list $APT_KEYS/claude-code.asc"
  [app:chatgpt]="chatgpt|$APT_SOURCES/chatgpt.sources $APT_KEYS/chatgpt-archive-keyring.gpg"
  [app:protonvpn]="proton-vpn-gnome-desktop protonvpn-stable-release protonvpn-beta-release|"
  [app:obs]="obs-studio|ppa:obsproject/obs-studio"
  [app:onlyoffice]="onlyoffice-desktopeditors|$APT_SOURCES/onlyoffice.list $APT_KEYS/onlyoffice.gpg"
  [app:steam]="steam-installer steam-launcher|"
)

# The login screen's look (system-wide, for GDM): its settings, the dconf profile that
# reads them (its first line marks it as the dotfiles'), and the blurred background.
LOGIN_BG=/usr/share/backgrounds/dotfiles/login-blurred.jpg
GDM_PROFILE=/etc/dconf/profile/gdm
GDM_SETTINGS=/etc/dconf/db/gdm.d/90-dotfiles
