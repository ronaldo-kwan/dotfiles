#!/usr/bin/env bash
# The apps that dot apps sets up (crates/dot-core/src/apps.rs), and the checks for whether
# each is done: for dot check (bin/check.sh), dot uninstall (bin/uninstall.sh) and the
# website (scripts/build-site.py), until they move into the dot app too. Load bin/lib.sh
# first. crates/dot-core/tests/parity_apps.rs checks the entries and the login screen files
# are the same as the app's; scripts/test-helpers.sh checks the rest of this table.
# (It was the top of bin/install-apps.sh, which installed them before the dot app.)

# Where apt keeps update sources and their signing keys
APT_SOURCES=/etc/apt/sources.list.d APT_KEYS=/usr/share/keyrings
# Brave Origin's settings, as policies (Brave reads /etc/brave/policies/, as regular Brave
# does). managed/: locked, from system/etc/ as it is. recommended/: the search engine and
# what opens on start, as you picked them in Brave, saved by dot push in
# setup/apps/brave-settings.json (scripts/brave-settings.py policy); you can still change
# them in Brave. What each setting does: docs/apps.md.
BRAVE_POLICY=brave/policies/managed/dotfiles.json
BRAVE_RECOMMENDED=brave/policies/recommended/dotfiles.json
# brave_recommended_policy: the recommended policies for the saved search engine and startup
# choice (empty: none saved)
brave_recommended_policy() {
  [[ -f "$SETUP/apps/brave-settings.json" ]] || return 0
  python3 -I "$DOTFILES/scripts/brave-settings.py" policy "$SETUP/apps/brave-settings.json"
}

# --- What it sets up -------------------------------------------------------------------
# One line per entry, in order:
#   choice (lib.sh: chosen; "pkg:*" = any Ubuntu app picked)|name|done check (a package,
#   or a check_ function below)|verb (empty = Install)
# scripts/build-site.py reads this list for the website: entries whose choice is app:...
# are offered as single apps.
APPS=(
  "app:chrome|Google Chrome|google-chrome-stable"
  "app:brave-origin|Brave Origin|check_brave_origin"
  "app:code|VS Code|code"
  "app:claude|Claude Desktop|claude-desktop"
  "app:claude-code|Claude Code (the claude command)|claude-code"
  "app:chatgpt|ChatGPT (with Codex)|chatgpt"
  "app:protonvpn|Proton VPN|proton-vpn-gnome-desktop"
  "app:obs|OBS Studio|obs-studio"
  "app:onlyoffice|ONLYOFFICE|check_onlyoffice"
  "app:steam|Steam|steam-installer"
  "pkg:*|Ubuntu apps (VLC, qBittorrent, Tweaks, Backups, codecs and more: setup/apt-packages.txt)|check_ubuntu_apps"
  "nvidia|NVIDIA graphics driver|check_nvidia_driver"
  "nvidia|Steam on the NVIDIA card (32-bit library, shortcut)|check_steam_nvidia|Set up"
  "updates|weekly automatic updates (/etc/cron.weekly/system-update)|check_weekly_updates|Set up"
  "updates|monthly clean-up of unused packages (/etc/cron.monthly/system-cleanup)|check_monthly_cleanup|Set up"
  "desktop|the login screen: blurred wallpaper, dark theme, blue accent, Roboto|check_login_screen|Set up"
  "firewall|the firewall (ufw), blocking connections from outside|check_firewall|Switch on"
  "nosnapfirefox|Ubuntu's Snap Firefox (you use the Flatpak one)|check_no_snap_firefox|Remove"
)

# What each app from its maker adds to the system, by its choice: its packages, then
# the update source and key files it adds (a ppa: is removed with add-apt-repository).
# dot uninstall --apps removes these; dot check counts the packages as saved.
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
# Every package dot apps installs itself (not from setup/apt-packages.txt)
APP_PACKAGES=()
for _c in "${!APP_PARTS[@]}"; do read -ra _p <<< "${APP_PARTS[$_c]%%|*}"; APP_PACKAGES+=("${_p[@]}"); done
APP_PACKAGES+=('nvidia-driver-*' 'libnvidia-gl-*' 'linux-modules-nvidia-*' ufw)

# entry_chosen <choice>: was this entry picked? (everything when there's no list)
entry_chosen() { if [[ "$1" == *'*' ]]; then chosen_any "${1%\*}"; else chosen "$1"; fi; }

# --- "Already done?" checks, for entries that need more than one installed package ----
# Packages from setup/apt-packages.txt; only the ones chosen (pkg:<name>), when there's a list.
ubuntu_apps() { chosen_from apt-packages.txt pkg:; }
check_ubuntu_apps() {
  local p; for p in $(ubuntu_apps); do installed "$p" || return 1; done
}
check_brave_origin() {
  installed brave-origin || return 1
  local want
  if ! cmp -s "$DOTFILES/system/etc/$BRAVE_POLICY" "/etc/$BRAVE_POLICY"; then
    echo "    installed, but without the saved settings (/etc/$BRAVE_POLICY)"
    return 1
  fi
  want="$(brave_recommended_policy)"
  if [[ -n "$want" ]] && ! cmp -s <(printf '%s\n' "$want") "/etc/$BRAVE_RECOMMENDED"; then
    echo "    installed, but without the saved search engine and startup choice (/etc/$BRAVE_RECOMMENDED)"
    return 1
  elif [[ -z "$want" && -e "/etc/$BRAVE_RECOMMENDED" ]]; then
    echo "    a search engine or startup policy is set, but none is saved (/etc/$BRAVE_RECOMMENDED)"
    return 1
  fi
}
check_onlyoffice() {
  installed onlyoffice-desktopeditors || return 1
  if [[ ! -f "$APT_SOURCES/onlyoffice.list" ]]; then
    echo "    installed, but without ONLYOFFICE's update source, so it never updates"
    return 1
  fi
}

# The weekly update and monthly clean-up jobs: scripts in system/etc/, with this
# computer's username filled in. check_job <path under /etc>
check_job() {
  [[ -f "/etc/$1" ]] || return 1
  if ! cmp -s <(fill_user "$DOTFILES/system/etc/$1") "/etc/$1"; then
    echo "    set up, but different from the saved version"
    return 1
  fi
}
check_weekly_updates() { check_job cron.weekly/system-update; }
check_monthly_cleanup() { check_job cron.monthly/system-cleanup; }

# The login screen (GDM) runs as its own system user, so its look is system-wide: GNOME's
# usual way is a settings file in /etc/dconf/db/gdm.d/, which `dconf update` compiles, read
# through a dconf profile that includes it (Ubuntu's own, /usr/share/dconf/profile/gdm, plus
# `system-db:gdm`). It can't read your home folder, so the background is copied too.
LOGIN_BG=/usr/share/backgrounds/dotfiles/login-blurred.jpg
GDM_PROFILE=/etc/dconf/profile/gdm
GDM_SETTINGS=/etc/dconf/db/gdm.d/90-dotfiles
# (Their first lines still name install-apps.sh, which wrote them before the dot app: dot
# check compares the whole file, so other wording would count as a change.)
# The settings: the blurred, darkened wallpaper (setup/wallpaper/login-blurred.jpg), and
# the desktop's own dark theme, accent colour and font (from setup/gnome-desktop.dconf).
login_settings() {
  local k
  echo "# Written by ~/dotfiles (install-apps.sh): how the login screen looks."
  echo "# To undo: dot uninstall --apps (or delete this file and run: sudo dconf update)"
  echo "[com/ubuntu/login-screen]"
  echo "background-picture-uri='file://$LOGIN_BG'"
  echo "background-size='cover'"
  echo
  echo "[org/gnome/desktop/interface]"
  for k in color-scheme accent-color font-name; do
    sed -n '/^\[desktop\/interface\]/,/^$/p' "$SETUP/gnome-desktop.dconf" | grep "^$k="
  done
}
# Ubuntu's profile for the login screen, plus the system settings above (its first line
# marks it as ours, so uninstall.sh only ever removes this one).
login_profile() {
  echo "# Written by ~/dotfiles (install-apps.sh): Ubuntu's login screen profile, plus system-db:gdm"
  sed '/^user-db:/a system-db:gdm' /usr/share/dconf/profile/gdm
}
check_login_screen() {
  if [[ ! -f /usr/share/dconf/profile/gdm ]]; then   # another login manager, or none (a container)
    echo "    not needed: the login screen isn't GNOME's (GDM)"; return 0
  fi
  [[ -f "$GDM_SETTINGS" ]] || return 1
  if ! cmp -s <(login_settings) "$GDM_SETTINGS" || ! cmp -s <(login_profile) "$GDM_PROFILE" \
     || ! cmp -s "$SETUP/wallpaper/login-blurred.jpg" "$LOGIN_BG"; then
    echo "    set up, but different from the saved version"
    return 1
  fi
}

check_nvidia_driver() {
  if ! has_nvidia; then
    if grep -qi legion /sys/class/dmi/id/product_version 2>/dev/null; then
      # Legion laptops with "Hybrid-iGPU only" mode hide the NVIDIA card from Linux.
      echo "    no NVIDIA card visible. On this Legion it's probably hidden by the GPU mode:"
      echo "    restart, press F2 for the BIOS, set GPU Working Mode to Hybrid, then run this again"
    else
      echo "    not needed: this computer has no NVIDIA graphics card"
    fi
    return 0
  fi
  installed 'nvidia-driver-*'
}

# NVIDIA driver version number (595, ...): from the running driver, or the installed package.
nvidia_major() {
  local v
  v="$(nvidia-smi --query-gpu=driver_version --format=csv,noheader 2>/dev/null | head -1 | cut -d. -f1)"
  # When the driver isn't running, nvidia-smi prints its error message as output: only a number counts.
  [[ "$v" =~ ^[0-9]+$ ]] || v=""
  [[ -n "$v" ]] || v="$(dpkg-query -W -f='${Package} ${Status}\n' 'nvidia-driver-*' 2>/dev/null \
    | awk '/install ok installed/ {print $1}' | grep -oE '[0-9]+' | head -1)"
  echo "$v"
}
STEAM_SHORTCUT="$HOME/.local/share/applications/steam.desktop"
check_steam_nvidia() {
  if ! installed steam-installer || ! has_nvidia; then
    echo "    not needed: $(installed steam-installer && echo "no NVIDIA graphics card" || echo "Steam isn't installed")"
    return 0
  fi
  local major; major="$(nvidia_major)"
  [[ -n "$major" ]] && installed "libnvidia-gl-$major:i386" \
    && grep -q '^PrefersNonDefaultGPU=true' "$STEAM_SHORTCUT" 2>/dev/null \
    && ! grep -q '^Name=Install Steam$' "$STEAM_SHORTCUT"
}

# Firewall: blocks connections from outside (nothing you start yourself is affected).
check_firewall() { grep -qx 'ENABLED=yes' /etc/ufw/ufw.conf 2>/dev/null; }

check_no_snap_firefox() {
  ! snap list firefox >/dev/null 2>&1 && ! installed firefox
}
is_done() { if [[ "$1" == check_* ]]; then "$1"; else installed "$1"; fi; }

# added_candidates: "item|label" for each thing on this computer the dotfiles may have added
# (what dot uninstall --apps can offer), with the item as the record writes it (lib.sh:
# ADDED_FILE). For a computer set up before the record was kept: dot check's fixes ask you
# which of these the dotfiles added.
added_candidates() {
  local entry choice name p pkgs desk uuid id
  for entry in "${APPS[@]}"; do
    IFS='|' read -r choice name _ <<< "$entry"
    [[ -n "${APP_PARTS[$choice]:-}" ]] || continue
    pkgs="${APP_PARTS[$choice]%%|*}"
    for p in $pkgs; do installed "$p" && { echo "$choice|${name%% (*}"; break; }; done
  done
  # Not the ones Ubuntu's own desktop includes (like Backups), as in uninstall.sh
  desk="$(apt-cache depends ubuntu-desktop ubuntu-desktop-minimal 2>/dev/null | awk '/(Depends|Recommends):/ {print $2}')"
  for p in $(list_of apt-packages.txt); do
    installed "$p" && ! grep -qxF "$p" <<< "$desk" && echo "pkg:$p|$p (Ubuntu app)"
  done
  for p in "${TOOLS[@]}"; do
    case "$p" in git|curl|gum|gh|stow|flatpak) continue ;; esac   # general tools stay anyway
    installed "$p" && echo "pkg:$p|$p (terminal tool)"
  done
  if have flatpak; then
    while IFS=$'\t' read -r id name; do
      grep -qxF "$id" "$SETUP/flatpaks.txt" && echo "flatpak:$id|$name (Flatpak)"
    done < <(flatpak list --app --columns=application,name 2>/dev/null)
  fi
  for uuid in $(list_of gnome-extensions.txt); do
    [[ -d "$HOME/.local/share/gnome-shell/extensions/$uuid" ]] && echo "extension:$uuid|$uuid (GNOME extension)"
  done
  grep -qx 'ENABLED=yes' /etc/ufw/ufw.conf 2>/dev/null && echo "firewall|the firewall (switched on)"
  if have snap && ! snap list firefox >/dev/null 2>&1; then echo "snapfirefox|Ubuntu's Snap Firefox (removed)"; fi
  return 0
}
