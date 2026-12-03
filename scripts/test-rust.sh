#!/usr/bin/env bash
# The Rust app's tests (cargo test, in crates/). Run by .githooks/pre-push when a push changes
# the Rust app, and by GitHub's checks (the rust job in check.yml). Needs Ubuntu's Rust and
# GTK's development files:
#   sudo apt install cargo rustc rustfmt rust-clippy libgtk-4-dev libadwaita-1-dev libvte-2.91-gtk4-dev
#   sudo apt install stow        (the links parity test compares with install.sh's stow)
#   bash scripts/test-rust.sh
# Without cargo it says so and passes: GitHub's checks still run them.

set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.." || exit 1

if ! command -v cargo >/dev/null; then
  echo "– the Rust tests were skipped: cargo isn't installed (sudo apt install cargo rustc)"
  exit 0
fi
cargo test --workspace --locked --quiet --no-fail-fast   # every failure, not only the first file's
