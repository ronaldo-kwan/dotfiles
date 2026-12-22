#!/usr/bin/env bash
# Installs the dot app (the dotfiles command, its window and its root helper) pinned in
# dist/app.pin: downloads that release's .deb, checks its SHA-256 is the pinned one, and
# installs it with apt (asks for your password). For a computer set up before the app, or
# one whose app is older than the pinned one (dot check says so). On a new computer,
# bootstrap.sh does the same with its own copy of this (it runs before the repo is
# downloaded): keep the two alike.
#   bash ~/code/github/dotfiles/scripts/install-app.sh
# APP_PIN=<file> reads another pin (for tests).

set -euo pipefail
DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PIN="${APP_PIN:-$DIR/dist/app.pin}"

if [[ ! -f "$PIN" ]]; then
  echo "No dot app is pinned in this repo (dist/app.pin). Build it from here instead: bash $DIR/scripts/dev-install.sh"
  exit 1
fi
pin() { sed -n "s/^$1=//p" "$PIN" | head -n 1; }
url="$(pin url)" sum="$(pin sha256)"
if [[ "$url" != https://* || ! "$sum" =~ ^[0-9a-f]{64}$ ]]; then
  echo "dist/app.pin isn't readable (it needs a url and a sha256). Nothing was installed."
  exit 1
fi
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
deb="$tmp/${url##*/}"
echo "Downloading the dot app ($(pin tag))"
if command -v wget >/dev/null; then ok() { wget -qO "$deb" "$url"; }; else ok() { curl -fsSL -o "$deb" "$url"; }; fi
ok || { echo "Couldn't download $url. Nothing was installed."; exit 1; }
if [[ "$(sha256sum "$deb" | cut -d' ' -f1)" != "$sum" ]]; then
  echo "The download isn't the pinned dot app (its SHA-256 differs), so it isn't used. Nothing was installed."
  exit 1
fi
echo "✔ The download is the pinned dot app (its SHA-256 matches)"
sudo apt-get -o DPkg::Lock::Timeout=900 install -y -qq "$deb"   # waits for Ubuntu's own updates
echo "✔ The dot app $(pin tag) is installed (dot runs it, in this terminal: dotfiles)"
