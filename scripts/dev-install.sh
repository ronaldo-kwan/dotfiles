#!/usr/bin/env bash
# Builds the Rust app's .deb from this folder and installs it, the way a release installs:
# /usr/bin/dotfiles (which .bashrc's dot runs), the root helper in /usr/libexec/dotfiles,
# its polkit policy, the app launcher, the icon and tab completion. Needed after changing
# the helper or the policy (pkexec only starts the installed helper); for the rest,
# cargo run -p dot is enough.
#   bash scripts/dev-install.sh           build and install (asks for your password)
#   bash scripts/dev-install.sh --no-install   only build: target/debian/dotfiles_*.deb
# Needs Ubuntu's Rust, GTK's development files and cargo-deb:
#   sudo apt install cargo rustc libgtk-4-dev libadwaita-1-dev libvte-2.91-gtk4-dev
#   cargo install --locked cargo-deb --version 3.8.0
# To remove it again: sudo apt remove dotfiles

set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
export PATH="$HOME/.cargo/bin:$PATH"   # where cargo install puts cargo-deb

install=1
case "${1:-}" in
  "") ;;
  --no-install) install=0 ;;
  *) echo "usage: bash scripts/dev-install.sh [--no-install]" >&2; exit 2 ;;
esac

for tool in cargo cargo-deb; do
  command -v "$tool" >/dev/null || { echo "$tool isn't installed (see the top of this script)" >&2; exit 1; }
done

cargo build --release --locked -p dot -p dot-helper
rm -f target/debian/dotfiles_*.deb
deb="$(cargo deb -p dot --no-build --locked)"
echo "Built $deb"
(( install )) || exit 0
sudo apt-get install -y --reinstall "./${deb#"$PWD"/}"
echo "Installed. Try: dot helper-ping (in a new terminal, so .bashrc sees the app)"
