#!/usr/bin/env bash
# Set up a freshly installed Ubuntu with these dotfiles, in one command:
#
#   bash <(wget -qO- https://raw.githubusercontent.com/ronaldo-kwan/dotfiles/main/bootstrap.sh)
#
# (wget, because a fresh Ubuntu has it but not curl.) It installs git and gh,
# downloads the dotfiles to ~/code/github/dotfiles (no GitHub sign-in needed: the repo is public)
# and sets the computer up: it installs the dot app's .deb pinned in the repo (dist/app.pin)
# and runs dot fresh. Options are passed on, e.g. ... bootstrap.sh) --yes
#
# The website (site/) adds what you picked in front of the command:
#   DOTFILES_CHOICES='terminal desktop app:chrome ...'   what to set up (default: everything)
#   DOTFILES_SKIP='claude-md app:steam'                  or: everything except these
#   DOTFILES_GIT_NAME='...' DOTFILES_GIT_EMAIL='...'      your name and email for git
#   DOTFILES_REF='v1.1.0'                                set up from that release, not main
#
# Using your own fork? Point it there:
#   DOTFILES_REPO=https://github.com/YOU/dotfiles.git bash <(wget -qO- https://raw.githubusercontent.com/YOU/dotfiles/main/bootstrap.sh)

set -euo pipefail

# Is this a system these dotfiles are made for? Ubuntu 26.04 with GNOME carries on without
# a word. Another Ubuntu version, an Ubuntu-based system (Mint, Pop!_OS) or another desktop
# says why and asks first (Enter = no; DOTFILES_ANY_SYSTEM=1 carries on, --yes doesn't, since
# the website's commands have it). Anything else stops before
# changing anything. OS_RELEASE_FILE is for tests. (dot fresh checks the same way:
# crates/dot/tests/parity_fresh.rs compares them.)
check_system() {
  local id like ver name problems=() a
  # shellcheck source=/dev/null
  IFS='|' read -r id like ver name < <(. "${OS_RELEASE_FILE:-/etc/os-release}" 2>/dev/null
    echo "${ID:-}|${ID_LIKE:-}|${VERSION_ID:-}|${PRETTY_NAME:-this system}")
  if [[ "$id" != ubuntu && " $like " != *" ubuntu "* ]]; then
    printf '\n✘ These dotfiles are for Ubuntu 26.04 with GNOME; this is %s.\n  Nothing was changed.\n' "$name"
    exit 1
  fi
  [[ "$id" != ubuntu ]] && problems+=("$name is based on Ubuntu, but these dotfiles are made for Ubuntu 26.04 itself.")
  [[ "$id" == ubuntu && "$ver" != 26.04 ]] && problems+=("This is Ubuntu $ver; these dotfiles are made and tested for 26.04. App sources and GNOME extensions may not work.")
  if [[ -n "${XDG_CURRENT_DESKTOP:-}" && "${XDG_CURRENT_DESKTOP^^}" != *GNOME* ]]; then
    problems+=("The desktop is $XDG_CURRENT_DESKTOP, not GNOME: the desktop look, extensions and dock won't apply.")
  elif [[ -z "${XDG_CURRENT_DESKTOP:-}" ]] && ! command -v gnome-shell >/dev/null 2>&1; then
    problems+=("GNOME isn't installed: the desktop look, extensions and dock won't apply.")
  fi
  (( ${#problems[@]} )) || return 0
  echo
  for a in "${problems[@]}"; do printf '! %s\n' "$a"; done
  [[ -n "${DOTFILES_ANY_SYSTEM:-}" ]] && { echo "  Carrying on (DOTFILES_ANY_SYSTEM is set)."; return 0; }
  a=""; if [[ -t 0 ]]; then read -rp "Carry on anyway? [y/N] " a || true; fi
  [[ "$a" =~ ^[Yy] ]] || { echo "Nothing was changed."; exit 0; }
}
check_system
export DOTFILES_SYSTEM_CHECKED=1   # dot fresh doesn't ask again

REPO="${DOTFILES_REPO:-https://github.com/ronaldo-kwan/dotfiles.git}"
DIR="${DOTFILES_DIR:-$HOME/code/github/dotfiles}"   # also where .bashrc and the app look

printf '\n\e[1mSetting up this computer from %s\e[0m\n' "$REPO"
echo "First: git and gh (GitHub, used later). Asks for your password."
# A failed refresh (for example a wrong clock) isn't fatal: the installer's package
# lists still work for these, and dot fresh fixes the clock and updates fully.
sudo apt-get update -qq || echo "  (couldn't refresh the package lists; carrying on)"
# (A new Ubuntu is often updating itself: wait for that, up to 15 minutes, don't stop.)
sudo apt-get -o DPkg::Lock::Timeout=900 install -y -qq git gh

# Remember what was picked on the website, so later runs (dot install, dot check) follow it.
if [[ -n "${DOTFILES_CHOICES:-}${DOTFILES_SKIP:-}" ]]; then
  mkdir -p "$HOME/.config/dotfiles"
  { echo "# What to set up, picked on the dotfiles website (-name = skipped). Delete for everything."
    for c in ${DOTFILES_CHOICES:-}; do echo "$c"; done
    for c in ${DOTFILES_SKIP:-}; do echo "-$c"; done; } > "$HOME/.config/dotfiles/choices"
  echo "Your choices are saved in ~/.config/dotfiles/choices"
elif [[ -f "$HOME/.config/dotfiles/choices" ]]; then
  # Nothing picked this time means everything: choices from an earlier run would
  # otherwise still leave parts out (the app reads the file when nothing is given).
  rm -f "$HOME/.config/dotfiles/choices"
  echo "Choices from an earlier run removed: this run sets up everything"
fi

# DOTFILES_REF: set up from a release (the website's "The latest release": v1.1.0) instead
# of the newest version. main is put back to that release, so it's an ordinary branch that's
# just behind GitHub: dot pull later brings it up to date like on any other computer.
REF="${DOTFILES_REF:-}"
[[ "$REF" != -* ]] || { echo "DOTFILES_REF can't start with -: $REF"; exit 1; }
if [[ -d "$DIR/.git" ]]; then
  echo "Updating $DIR"
  # On a release from an older bootstrap.sh (not on a branch): back to main first.
  git -C "$DIR" symbolic-ref -q HEAD >/dev/null || git -C "$DIR" checkout --quiet main
  if [[ -n "$REF" ]]; then git -C "$DIR" fetch --quiet --tags origin; else git -C "$DIR" pull --ff-only; fi
else
  echo "Downloading the dotfiles to $DIR"
  git clone --quiet "$REPO" "$DIR"
fi
if [[ -n "$REF" ]]; then
  if [[ -n "$(git -C "$DIR" log --oneline '@{u}..' 2>/dev/null)" ]]; then
    echo "$DIR has commits that aren't on GitHub yet; save them first (dot push), then run this again."
    exit 1
  fi
  git -C "$DIR" checkout --quiet -B main "$REF^{commit}" --
  echo "Setting up from $REF (dot pull later brings it up to date)"
fi
# The dot app (a window, and dot's commands): a release's .deb, pinned in the repo
# (dist/app.pin, from scripts/pin-release.sh), installed only if its SHA-256 is the pinned
# one (scripts/install-app.sh does the same later, on a computer set up before the app). It
# then sets this computer up: dot fresh. Without a pin, a release from before the app
# (DOTFILES_REF) sets up with its own bash scripts, below.
if [[ -f "$DIR/dist/app.pin" ]]; then
  pinned="$(cat "$DIR/dist/app.pin")"
  # A release's own .deb is pinned after its tag, by a later commit: the tag's own pin is the
  # release before it. So look for the commit on GitHub's main that pinned this one.
  if [[ -n "${REF:-}" ]]; then
    for c in $(git -C "$DIR" log --format=%H origin/main -- dist/app.pin); do
      p="$(git -C "$DIR" show "$c:dist/app.pin" 2>/dev/null)" || continue
      if grep -qxF "tag=$REF" <<< "$p"; then pinned="$p"; break; fi
    done
  fi
  pin() { sed -n "s/^$1=//p" <<< "$pinned" | head -n 1; }
  url="$(pin url)" sum="$(pin sha256)"
  if [[ "$url" != https://* || ! "$sum" =~ ^[0-9a-f]{64}$ ]]; then
    echo "dist/app.pin isn't readable (it needs a url and a sha256). Nothing was installed."
    exit 1
  fi
  deb="$(mktemp -d)/${url##*/}"
  echo "Downloading the dot app ($(pin tag))"
  wget -qO "$deb" "$url" || { echo "Couldn't download $url. Nothing was installed."; exit 1; }
  if [[ "$(sha256sum "$deb" | cut -d' ' -f1)" != "$sum" ]]; then
    echo "The download isn't the pinned dot app (its SHA-256 differs), so it isn't used. Nothing was installed."
    exit 1
  fi
  echo "✔ The download is the pinned dot app (its SHA-256 matches)"
  sudo apt-get -o DPkg::Lock::Timeout=900 install -y -qq "$deb"
  rm -f "$deb"
  DOTFILES="$DIR" exec dotfiles fresh "$@"
fi
# Releases before v2.0.0 had their scripts at the top of the repo, not in bin/.
if [[ -x "$DIR/bin/fresh-install.sh" ]]; then exec "$DIR/bin/fresh-install.sh" "$@"; fi
if [[ -x "$DIR/fresh-install.sh" ]]; then exec "$DIR/fresh-install.sh" "$@"; fi
echo "$DIR has no dot app pinned (dist/app.pin), so nothing can set it up. A fork needs a"
echo "release of its own first: scripts/pin-release.sh (docs/maintenance.md, Releases)."
exit 1
