#!/usr/bin/env bash
# Shows the dot app's window (crates/dot-gui) in a web browser, without touching this desktop:
# builds the app (cargo build -p dot), starts GTK's Broadway backend (gtk4-broadwayd), and runs
# the window there with a scratch HOME and a scratch clone of this repo as DOTFILES, on a D-Bus
# and runtime folder of its own, with settings kept in memory. The bus starts no services (no
# portals, gvfs or keyring: on a runtime folder of its own they mount there and outlive it). Open the address it prints. Ctrl+C (or closing the window) stops it
# all and removes the scratch folder.
#   bash scripts/see-window.sh             build, start, and wait
#   bash scripts/see-window.sh --dry-run   only print what it would run
# Reload the page before each click: Broadway drops the input after the page changes, so a
# click on a page that hasn't been reloaded may do nothing.
# The window is built from this folder as it is, but the scratch DOTFILES is a git clone, so
# it has what's committed here, not what isn't yet.
# Needs gtk4-broadwayd (sudo apt install libgtk-4-bin), dbus-run-session and the Rust app's
# build tools (see scripts/test-rust.sh).

set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PORT=8085 BROADWAY=:5
URL="http://127.0.0.1:$PORT"
APP="${CARGO_TARGET_DIR:-$ROOT/target}/debug/dot"

dry=0
case "${1:-}" in
  "") ;;
  --dry-run) dry=1 ;;
  *) echo "usage: bash scripts/see-window.sh [--dry-run]" >&2; exit 2 ;;
esac

if (( dry )); then
  tmp="${TMPDIR:-/tmp}/see-window.XXXXXX"
else
  command -v gtk4-broadwayd >/dev/null \
    || { echo "gtk4-broadwayd isn't installed. Install it with: sudo apt install libgtk-4-bin" >&2; exit 1; }
  for tool in dbus-run-session cargo git; do
    command -v "$tool" >/dev/null || { echo "$tool isn't installed (see the top of this script)" >&2; exit 1; }
  done
  if (exec 3<>"/dev/tcp/127.0.0.1/$PORT") 2>/dev/null; then
    echo "Something is already listening on port $PORT (an earlier see-window.sh?)" >&2; exit 1
  fi
  tmp="$(mktemp -d "${TMPDIR:-/tmp}/see-window.XXXXXX")"
  broadwayd=""
  cleanup() {
    if [[ -n "$broadwayd" ]]; then kill "$broadwayd" 2>/dev/null || true; wait "$broadwayd" 2>/dev/null || true; fi
    rm -rf "$tmp"
  }
  trap cleanup EXIT
  trap 'exit 130' INT TERM
fi

# run <command...>: run it, or with --dry-run print it.
run() {
  if (( dry )); then local line; printf -v line '%q ' "$@"; echo "${line% }"; else "$@"; fi
}

run cargo build -p dot --locked --quiet
run git clone --quiet "$ROOT" "$tmp/dotfiles"
run mkdir -p "$tmp/home"
run install -d -m 700 "$tmp/run"   # XDG_RUNTIME_DIR, for Broadway's socket and the D-Bus
# A session bus like dbus's own session.conf, without its service folders: nothing to start.
bus_conf='<busconfig><type>session</type><listen>unix:tmpdir=/tmp</listen><policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy></busconfig>'
if (( dry )); then printf "echo '%s' > %s\n" "$bus_conf" "$tmp/bus.conf"; else echo "$bus_conf" > "$tmp/bus.conf"; fi

if (( dry )); then
  echo "XDG_RUNTIME_DIR=$tmp/run gtk4-broadwayd --port $PORT $BROADWAY &"
else
  XDG_RUNTIME_DIR="$tmp/run" gtk4-broadwayd --port "$PORT" "$BROADWAY" >"$tmp/broadwayd.log" 2>&1 &
  broadwayd=$!
  for _ in $(seq 50); do
    (exec 3<>"/dev/tcp/127.0.0.1/$PORT") 2>/dev/null && break
    kill -0 "$broadwayd" 2>/dev/null || { echo "gtk4-broadwayd stopped:" >&2; cat "$tmp/broadwayd.log" >&2; exit 1; }
    sleep 0.1
  done
fi

echo "The dot window: $URL (reload the page before each click, and Ctrl+C here stops it)"
# Only the scratch HOME and DOTFILES, and nothing of this desktop's display, bus or folders.
run env -u DISPLAY -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS -u SSH_AUTH_SOCK \
  -u XDG_CONFIG_HOME -u XDG_DATA_HOME -u XDG_CACHE_HOME -u XDG_STATE_HOME \
  HOME="$tmp/home" DOTFILES="$tmp/dotfiles" XDG_RUNTIME_DIR="$tmp/run" \
  GDK_BACKEND=broadway BROADWAY_DISPLAY="$BROADWAY" GSETTINGS_BACKEND=memory \
  dbus-run-session --config-file="$tmp/bus.conf" -- "$APP" --gui
