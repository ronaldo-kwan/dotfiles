#!/usr/bin/env bash
# Quick checks of the helpers every script shares (lib.sh) and of the app table in
# install-apps.sh. Changes nothing outside a temporary folder; needs no network or sudo.
# Run by GitHub's checks (.github/workflows/check.yml), or by hand:
#   bash scripts/test-helpers.sh
# shellcheck disable=SC2034  # DOTFILES_CHOICES and DOTFILES_SKIP are set here for chosen (lib.sh)
# shellcheck disable=SC2016  # many tests pass a literal $NAME on purpose, for the code under test to expand

set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
export HOME="$T/home" NO_COLOR=1 DOT_PLAIN=1 UI_LOG="$T/ui.log"   # no saved choices, no colours
# UTF-8 whatever the terminal's locale: the spinner and panel count their ✔ ⠋ … as one
# character each, which they only are in UTF-8 (without a locale set, they're bytes).
export LC_ALL=C.UTF-8
# Nothing from whatever started this, either: its answers (YES_ALL) and its progress panel
# (UI_PANEL_FILE, UI_DEPTH), which the terminal tests below would draw too: run from dot
# check's fixes (a dot push and its checks), that panel made a 40-column test 161 wide.
unset DOTFILES_CHOICES DOTFILES_SKIP DRY_RUN YES_ALL UI_DEPTH UI_PANEL_FILE FIX_ASK
mkdir -p "$HOME"
# shellcheck source=bin/lib.sh
source "$ROOT/bin/lib.sh"
# shellcheck source=bin/install-apps.sh
source "$ROOT/bin/install-apps.sh"   # only loads APPS, APP_PARTS and the checks

fails=0 n=0
# t "what" command...: one check; passes when the command succeeds
t() {
  local what="$1"; shift
  n=$((n + 1))
  if "$@"; then printf '  ✔ %s\n' "$what"; else printf '  ✘ %s\n' "$what"; fails=$((fails + 1)); fi
}
same() { [[ "$1" == "$2" ]] || { printf '      expected: %q\n      got:      %q\n' "$2" "$1"; return 1; }; }
not() { ! "$@"; }
# load_fn <script> <function>: just that function, from a script that runs as soon as it
# starts if sourced.
# shellcheck source=/dev/null  # (a function cut from the script; shellcheck checks the script itself)
load_fn() { source <(sed -n "/^$2() {/,/^}/p" "$ROOT/$1"); }

# The sections run in five groups at once (about 2 seconds instead of 6): each group in
# the background, in a folder and home of its own (lib.sh loaded again for that home), its
# output kept and shown afterwards, in order. A section can use what an earlier section of
# its own group set up, not another group's.
group_start() {
  T="$T/group$1"; export HOME="$T/home" UI_LOG="$T/ui.log"
  mkdir -p "$HOME" "$T/bin" "$T/state"   # home, stand-in commands, records
  # shellcheck source=bin/lib.sh
  source "$ROOT/bin/lib.sh"
  # shellcheck source=bin/install-apps.sh
  source "$ROOT/bin/install-apps.sh"
  fails=0 n=0
}
group_end() { printf '##counts %s %s\n' "$n" "$fails"; }
GROUPS_OUT="$T/groups"; mkdir -p "$GROUPS_OUT"

{ group_start 1
echo "Choices"
DOTFILES_CHOICES="" DOTFILES_SKIP=""
t "nothing chosen means everything" chosen app:steam
DOTFILES_CHOICES="terminal pkg:vlc" DOTFILES_SKIP=""
t "a chosen group" chosen terminal
t "an unchosen group" not chosen desktop
t "chosen_any finds pkg:" chosen_any pkg:
t "entry_chosen pkg:* = any Ubuntu app" entry_chosen 'pkg:*'
t "entry_chosen of an unchosen app" not entry_chosen app:chrome
DOTFILES_CHOICES="" DOTFILES_SKIP="app:steam"
t "a skipped app" not chosen app:steam
t "everything else with a skip list" chosen app:chrome

echo "Lists in setup/"
mkdir -p "$T/setup"   # a sample setup/, given as SETUP to each command that reads it
printf '# a comment\nvlc   # the player\n\n-snapd   # kept off on purpose\n  gimp\n' > "$T/setup/apt-packages.txt"
t "list_of drops comments, blanks and -name" same "$(SETUP="$T/setup" list_of apt-packages.txt | tr '\n' ' ')" "vlc gimp "
DOTFILES_CHOICES="pkg:gimp" DOTFILES_SKIP=""
t "chosen_from keeps only chosen entries" same "$(SETUP="$T/setup" chosen_from apt-packages.txt pkg:)" "gimp"
DOTFILES_CHOICES="" DOTFILES_SKIP=""

echo "Config files (stow packages)"
mapfile -d '' -t files < <(config_files "${PACKAGES[@]}")
t "config_files lists every file in the packages" \
  same "${#files[@]}" "$(for p in "${PACKAGES[@]}"; do find "$STOW_DIR/$p" -type f; done | wc -l)"
t "each is <package>/<path in home>, and exists" \
  bash -c 'for f in "${@:2}"; do [[ -f "$1/$f" && "$f" == */* ]] || exit 1; done' _ "$STOW_DIR" "${files[@]}"
t "bash/.bashrc is linked as ~/.bashrc" bash -c 'printf "%s\n" "${@:2}" | grep -qx "bash/.bashrc"' _ x "${files[@]}"

echo "Dry runs"
t "run only prints in a dry run" same "$(DRY_RUN=1 run touch "$T/x"; [[ -e "$T/x" ]] && echo made)" "    would run: touch $T/x"
t "run runs otherwise" bash -c 'source "$1/bin/lib.sh"; run touch "$2/y"; [[ -e "$2/y" ]]' _ "$ROOT" "$T"
t "run_quiet hides output when it runs" same "$(run_quiet echo hello)" ""
t "did is silent in a dry run" same "$(DRY_RUN=1 did "made it")" ""
t "did says what changed otherwise" same "$(did "made it")" "    made it"
t "copy_into only says so in a dry run" \
  same "$(DRY_RUN=1 copy_into "$T/c" "$ROOT/LICENSE"; [[ -e "$T/c" ]] && echo made)" "    would copy 1 file(s) into $T/c"

echo "apt-get labels"
labels() { apt_wait() { :; }; quiet() { echo "$1"; }; apt_get "$@"; }
t "update"       same "$(labels update)" "Refreshing package lists"
t "full-upgrade" same "$(labels -y full-upgrade)" "Upgrading all packages"
t "install"      same "$(labels install -y /tmp/x/chrome.deb vlc)" "Installing chrome.deb vlc"
t "remove"       same "$(labels remove -y firefox)" "Removing firefox"
t "a dry run prints the command" same "$(DRY_RUN=1 apt_get install -y gum)" "    would run: sudo apt-get install -y gum"

echo "Downloads"
printf 'hello\n' > "$T/src.txt"
sum="$(sha256sum "$T/src.txt" | cut -d' ' -f1)"
kept() { fetch_checked "file://$T/src.txt" "$sum" "$T/ok.txt" && same "$(cat "$T/ok.txt")" hello; }
refused() {
  not fetch_checked "file://$T/src.txt" 0000 "$T/bad.txt" 2>/dev/null \
    && [[ ! -e "$T/bad.txt" ]] && not compgen -G "$T/bad.txt.*" >/dev/null   # no file, no leftover
}
t "fetch_checked keeps a matching file" kept
t "fetch_checked refuses a changed file" refused
dry_kept() { DRY_RUN=1 fetch_checked "file://$T/src.txt" "$sum" "$T/dry.txt" >/dev/null && [[ -f "$T/dry.txt" ]]; }
t "fetch_checked still downloads and checks in a dry run" dry_kept

echo "Other helpers"
printf 'path=@HOME@/x\n' > "$T/saved"
t "fill_home" same "$(fill_home "$T/saved")" "path=$HOME/x"
git init -q "$T/repo" && git -C "$T/repo" -c user.name=t -c user.email=t@e commit -q --allow-empty -m init
t "repo_state of a clean repo without upstream" same "$(repo_state "$T/repo")" ""
touch "$T/repo/new"
t "repo_state with a new file" same "$(repo_state "$T/repo")" "uncommitted"
# keep_sudo, with a fake sudo that logs what it's asked: `sudo -n true` succeeds when sudo
# needs no password (exit code from $NOPASS_RC), `sudo -v` would ask for one.
mkdir -p "$T/fakesudo"
printf '#!/bin/sh\necho "$*" >> "%s"\n[ "$1" = -n ] && exit "${NOPASS_RC:-1}"\nexit 0\n' "$T/sudo.log" > "$T/fakesudo/sudo"
chmod +x "$T/fakesudo/sudo"
sudo_asks() {   # sudo_asks <NOPASS_RC>: keep_sudo's first sudo command, and whether it ran sudo -v
  : > "$T/sudo.log"
  PATH="$T/fakesudo:$PATH" NOPASS_RC="$1" bash -c 'source "$1/bin/lib.sh"; keep_sudo' _ "$ROOT" || echo failed
  printf '%s; ' "$(head -1 "$T/sudo.log")"; grep -qx -- -v "$T/sudo.log" && echo "asked" || echo "not asked"
}
t "keep_sudo: no password question when sudo needs none (sudo-rs asks on -v even then)" same "$(sudo_asks 0)" "-n true; not asked"
t "keep_sudo: asks for the password when sudo needs one" same "$(sudo_asks 1)" "-n true; asked"

echo "Progress panel (in a terminal)"
# The pinned step list only shows in a real terminal, which GitHub's checks don't have, so
# this runs two steps in one made by `script`. A step with a spinner after a quick one used
# to fail with "exit code 1" and no message (a panel redraw under set -e).
if have script; then
  cat > "$T/panel.sh" <<EOF
set -uo pipefail
source "$ROOT/bin/lib.sh"
fast() { :; }
slow() { quiet "a quiet command" sleep 0.3; echo "    SPINNER-STEP-FINISHED"; }
run_steps "Fast step|fast" "Step with a spinner|slow"
summary
EOF
  # As if started on its own (UI_DEPTH would make it a nested script, which has no panel).
  panel="$(script -qc "stty rows 40 cols 100; env -u NO_COLOR -u DOT_PLAIN -u UI_LOG -u UI_DEPTH TERM=xterm-256color bash '$T/panel.sh'" /dev/null 2>&1 | tr -d '\r')"
  t "the panel shows (its · marks a step still to come)" grep -q '· Step with a spinner' <<< "$panel"
  t "a spinner step after a quick step finishes" grep -q 'SPINNER-STEP-FINISHED' <<< "$panel"
  # The script's own EXIT trap still runs after the panel's, even with a ' in it.
  printf '%s\n' 'set -uo pipefail' "source \"$ROOT/bin/lib.sh\"" \
    "trap 'echo \"OWN-TRAP: it'\\''s here, code \$?\"' EXIT" \
    'fast() { :; }; run_steps "One step|fast"; summary; exit 3' > "$T/trap.sh"
  traps="$(script -qc "stty rows 40 cols 100; env -u NO_COLOR -u DOT_PLAIN -u UI_LOG -u UI_DEPTH TERM=xterm-256color bash '$T/trap.sh'" /dev/null 2>&1 | tr -d '\r')"
  t "the script's own EXIT trap runs too (with a ' in it, and its exit code)" grep -q "OWN-TRAP: it's here, code 3" <<< "$traps"
  # In a narrow window the spinner line must still fit on one line (a longer one wraps,
  # leaving a copy at every redraw): its label is cut to the width.
  printf 'source "%s/bin/lib.sh"\nquiet "Installing 9 Flatpak apps (already installed ones are skipped)" sleep 0.3\n' "$ROOT" > "$T/narrow.sh"
  script -qc "stty rows 30 cols 40; env -u NO_COLOR -u DOT_PLAIN -u UI_LOG -u UI_DEPTH TERM=xterm-256color bash '$T/narrow.sh'" "$T/narrow.out" >/dev/null 2>&1
  widest="$(python3 -I -c '
import re, sys
raw = open(sys.argv[1], "rb").read().decode("utf-8", "replace").split("\n", 1)[1]
plain = re.sub(r"\x1b\[[0-9;?]*[A-Za-z]", "", raw)
frames = [f for f in plain.split("\r") if re.search("[\u280b-\u283f]", f)]
print(max((len(f.rstrip()) for f in frames), default=0))' "$T/narrow.out")"
  t "the spinner line fits a 40-column window (widest: $widest)" bash -c '(( $1 > 0 && $1 < 40 ))' _ "$widest"
else
  echo "  (skipped: no script command)"
fi

echo "Terminal configs"
# Every custom-shader the Ghostty config names is a file next to it (Ghostty only logs a
# missing or broken shader, so nothing else would notice).
shaders_exist() {
  local s ok=0
  while read -r s; do
    [[ -f "$ROOT/home/ghostty/.config/ghostty/$s" ]] || { echo "      missing: $s"; ok=1; }
  done < <(sed -n 's/^custom-shader *= *//p' "$ROOT/home/ghostty/.config/ghostty/config")
  return "$ok"
}
t "Ghostty's shaders are in the ghostty package" shaders_exist

echo "NVIDIA"
# When the driver isn't running, nvidia-smi prints its error message as output; the driver
# version must then come from the installed package (or be empty), never be that message.
mkdir -p "$T/bin"
printf '#!/bin/sh\necho "NVIDIA-SMI has failed because it could not communicate with the NVIDIA driver."\nexit 9\n' > "$T/bin/nvidia-smi"
chmod +x "$T/bin/nvidia-smi"
major="$(PATH="$T/bin:$PATH" nvidia_major)"
t "nvidia_major ignores nvidia-smi's error text (got: ${major:-empty})" bash -c '[[ -z "$1" || "$1" =~ ^[0-9]+$ ]]' _ "$major"

echo "Installed packages (lib.sh installed)"
# One dpkg-query for all of them, read again only once dpkg's database has changed. Faked
# here: dpkg-query prints $T/dpkg/list, and $T/dpkg/status stands in for the database.
mkdir -p "$T/dpkg"
printf '#!/bin/sh\ncat "%s"\n' "$T/dpkg/list" > "$T/dpkg/dpkg-query"; chmod +x "$T/dpkg/dpkg-query"
printf 'install ok installed\tgum\tamd64\ndeinstall ok config-files\tvlc\tamd64\ninstall ok installed\tnvidia-driver-580\tamd64\ninstall ok installed\tlibnvidia-gl-580\ti386\n' > "$T/dpkg/list"
# fake_dpkg <command>: run it with the fake dpkg-query and database (only for that command).
fake_dpkg() { PATH="$T/dpkg:$PATH" DPKG_STATUS_FILE="$T/dpkg/status" "$@"; }
pkg_ask() (   # pkg_ask <expected answer: 1 installed, 0 not> <package>...
  DPKG_READ_FD=""
  want="$1"; shift
  for p in "$@"; do got=0; fake_dpkg installed "$p" && got=1; [[ "$got" == "$want" ]] || { echo "      $p: got $got"; exit 1; }; done
)
: > "$T/dpkg/status"
t "installed: by name, name:arch and pattern" pkg_ask 1 gum gum:amd64 libnvidia-gl-580:i386 'nvidia-driver-*'
t "installed: removed (config files left), unknown, other arch, no match" pkg_ask 0 vlc nosuch gum:i386 'steam*'
# In one shell: answers come from the list until the database changes, then it's read again.
pkg_change() (
  DPKG_READ_FD=""
  : > "$T/dpkg/status"; sleep 0.05
  fake_dpkg installed gum || exit 1
  printf 'install ok installed\tvlc\tamd64\n' > "$T/dpkg/list"   # the database not touched: still the old list
  if ! { fake_dpkg installed gum && ! fake_dpkg installed vlc; }; then echo "      read again without a change"; exit 1; fi
  sleep 0.05; : > "$T/dpkg/status"                                 # an install: read again
  if ! { fake_dpkg installed vlc && ! fake_dpkg installed gum; }; then echo "      not read again after a change"; exit 1; fi
  ( sleep 0.05; : > "$T/dpkg/status"; printf 'install ok installed\tgum\tamd64\n' > "$T/dpkg/list"; fake_dpkg installed gum )
  fake_dpkg installed gum || { echo "      a subshell's read hid the change from this shell"; exit 1; }
)
t "installed: read again only after dpkg's database changes, also seen past a subshell" pkg_change

echo "Login screen"
# Its theme, accent and font come from setup/gnome-desktop.dconf; if a name there changed,
# they'd silently go missing.
login_keys() { [[ "$(login_settings | grep -cE '^(color-scheme|accent-color|font-name)=')" == 3 ]]; }
t "the login screen gets the desktop's theme, accent and font" login_keys
profile_ok() { [[ ! -f /usr/share/dconf/profile/gdm || "$(login_profile | grep -cx "system-db:gdm")" == 1 ]]; }
t "its profile is Ubuntu's plus system-db:gdm (where Ubuntu's exists)" profile_ok
t "its background is in the repo" test -f "$SETUP/wallpaper/login-blurred.jpg"

group_end; } > "$GROUPS_OUT/1" 2>&1 &

{ group_start 2
echo "Secret check (.githooks/pre-commit)"
git init -q "$T/secrets"
# hook_on "line": does the secret check stop a commit that adds this line?
hook_on() {
  printf '%s\n' "$1" > "$T/secrets/f.txt"
  git -C "$T/secrets" add f.txt
  local rc=0; (cd "$T/secrets" && bash "$ROOT/.githooks/pre-commit" >/dev/null 2>&1) || rc=$?
  git -C "$T/secrets" rm -q --cached f.txt
  return "$rc"
}
# The made-up secrets are put together here, so this file itself never holds one (CI
# runs the secret check on every file).
gh36="ghp_$(printf 'a%.0s' {1..36})" oai="$(printf 'Ab1_-%.0s' {1..8})" K=Key P=word
t "stops a GitHub token" not hook_on "TOKEN=$gh36"
t "stops a token on a line that ends in false" not hook_on "{\"token\": \"$gh36\", \"debug\": false}"
t "stops a real setting on a line that ends in true" not hook_on "{\"api$K\":\"abcdef123456\",\"enabled\":true}"
t "stops an OpenAI sk-proj- key" not hook_on "OPENAI=sk-proj-$oai"
t "stops an OpenAI sk-svcacct- key" not hook_on "x sk-svcacct-$oai"
t "stops a private key" not hook_on "-----BEGIN OPENSSH PRIVATE ${K^^}-----"
t "stops a password setting" not hook_on "pass$P = hunter2hunter2"
t "lets a placeholder through" hook_on "password = xxxxxxxx"
t "lets a variable through" hook_on 'token: ${GITHUB_TOKEN}'
t "lets <placeholder> through" hook_on 'api_key=<your-api-key>'
t "lets @HOME@ through" hook_on 'password: @HOME@'
t "lets true/false settings through" hook_on '"token": true, "debug": false'
t "lets sk- inside a word through" hook_on "risk-management-of-the-whole-project-today"
g30="$(printf 'Ab1_-%.0s' {1..7})"
t "stops a Google access token (rclone's, say)" not hook_on "x {\"access\":\"ya29.$g30\"}"
t "stops a Google refresh token" not hook_on "refresh: 1//0$g30"
t "lets a URL with 1// in it through" hook_on "see https://example.com/v1//$g30"
a24="$(printf 'Ab1x%.0s' {1..6})" a36="$(printf 'Ab1x%.0s' {1..9})"
t "stops a Stripe live key" not hook_on "STRIPE=sk_live_$a24"
t "stops an npm token" not hook_on "NPM=npm_$a36"
t "stops a Hugging Face token" not hook_on "HF=hf_${a36:2}"
t "lets a Stripe test key through" hook_on "STRIPE_KEY_FOR_TESTS: sk_test_"
t "checks a line that isn't valid UTF-8" not hook_on "$(printf '\xff\xfe ')TOKEN=$gh36"
# --history: a token committed with --no-verify, then removed, is still found.
git init -q "$T/hist"
printf 'TOKEN=%s\n' "$gh36" > "$T/hist/a.txt"
git -C "$T/hist" add a.txt && git -C "$T/hist" -c user.name=t -c user.email=t@t commit -qm add --no-verify
echo clean > "$T/hist/a.txt"
git -C "$T/hist" -c user.name=t -c user.email=t@t commit -qam remove --no-verify
hist_out="$(cd "$T/hist" && bash "$ROOT/.githooks/pre-commit" --history 2>&1)"; hist_rc=$?
t "--history finds a token a later commit removed" same "$hist_rc" 1
t "--history names the file, line and commit" same "$(grep -c 'a.txt:1 (commit [0-9a-f]*) looks like a token' <<< "$hist_out")" 1
t "--history shows nothing of the value" same "$(grep -c "$gh36" <<< "$hist_out")" 0
# hook_file <name>: does the secret check stop a commit that adds a file with this name?
hook_file() {
  mkdir -p "$T/secrets/$(dirname "$1")"; echo "harmless" > "$T/secrets/$1"
  git -C "$T/secrets" add "$1"
  local rc=0; (cd "$T/secrets" && bash "$ROOT/.githooks/pre-commit" >/dev/null 2>&1) || rc=$?
  git -C "$T/secrets" rm -q --cached "$1"
  return "$rc"
}
for f in rclone.conf sub/credentials.json .npmrc .pypirc .pgpass work.ovpn; do
  t "stops a file named $f" not hook_file "$f"
done
t "lets an ordinary file through" hook_file notes/rclone.md

echo "A new computer's installs (Flatpaks in the background, the apps' packages together)"
mkdir -p "$T/fp"; printf '#!/bin/sh\nsleep 30\n' > "$T/fp/flatpak"; chmod +x "$T/fp/flatpak"
fp_bg="$T/fp/bg"
t "flatpaks_installing: nothing started" not env FLATPAKS_BG="$fp_bg" bash -c 'source "$1/bin/lib.sh"; flatpaks_installing' _ "$ROOT"
"$T/fp/flatpak" install x & fp_pid=$!
echo "$fp_pid" > "$fp_bg.pid"
t "flatpaks_installing: a flatpak install that's running" env FLATPAKS_BG="$fp_bg" bash -c 'source "$1/bin/lib.sh"; flatpaks_installing' _ "$ROOT"
kill "$fp_pid" 2>/dev/null; wait "$fp_pid" 2>/dev/null
echo "$$" > "$fp_bg.pid"   # an ID that's in use, but not by flatpak (as after a restart)
t "flatpaks_installing: not some other program with the old ID" not env FLATPAKS_BG="$fp_bg" bash -c 'source "$1/bin/lib.sh"; flatpaks_installing' _ "$ROOT"
# install_queued, with apt stood in for: together, and one at a time when that fails.
queued() (   # queued <fail together: 0/1> <app that fails alone>: what it says and returns
  load_fn bin/install-apps.sh install_queued; load_fn bin/install-apps.sh app_name
  APP_QUEUE="$T/queue"; printf '0|google-chrome-stable\n2|code\n10|vlc qbittorrent\n' > "$APP_QUEUE"
  apt_get() { [[ "$1" == update ]] && return 0; [[ "$*" != *"$FAIL_ALONE"* ]]; }
  apt_get_as() { echo "together: ${*:4}"; [[ "$TOGETHER" == 0 ]]; }   # label install -y <packages>
  warn() { echo "! $*"; }
  TOGETHER="$1" FAIL_ALONE="$2"
  install_queued; echo "rc=$?"
)
t "install_queued: all the apps' packages in one apt run" same "$(queued 0 none | grep -E 'together|rc=')" \
  $'together: google-chrome-stable code vlc qbittorrent\nrc=0'
t "install_queued: if that fails, one at a time, naming the app that failed" same "$(queued 1 code | grep -E "couldn't|rc=")" \
  $"! couldn't install: VS Code"$'\nrc=1'

echo "Checks before pushing (.githooks/pre-push)"
# lint.sh only when the push changes something it checks; the tests every time.
lints() { bash -c 'source "$1/.githooks/pre-push"; needs_lint "${@:2}"' _ "$ROOT" "$@"; }
t "pre-push: a changed script needs lint.sh" lints setup/flatpaks.txt bin/lib.sh
each_lints() { local f; for f in "$@"; do lints "$f" || { echo "      $f"; return 1; }; done; }
t "pre-push: so do dot, the hooks, .bashrc, the cron jobs, Python and the website's scripts" each_lints \
  dot .githooks/pre-push home/bash/.bashrc system/etc/cron.weekly/system-update scripts/brave-settings.py site/docs/docs.js package-lock.json
t "pre-push: saved settings and docs alone don't" not lints setup/flatpaks.txt setup/apps/brave-settings.json docs/maintenance.md README.md
t "pre-push: the Rust app needs lint.sh too (rustfmt, clippy)" each_lints \
  crates/dot/src/main.rs crates/dot-core/Cargo.toml Cargo.toml Cargo.lock
rust_tests() { bash -c 'source "$1/.githooks/pre-push"; needs_rust "${@:2}"' _ "$ROOT" "$@"; }
each_rust() { local f; for f in "$@"; do rust_tests "$f" || { echo "      $f"; return 1; }; done; }
t "pre-push: the Rust tests run when the Rust app changes" rust_tests README.md crates/dot-helper/tests/serve.rs
t "pre-push: ... or a file made from its table" each_rust site/commands.json packaging/dot.bash-completion
t "pre-push: and not for anything else" not rust_tests dot bin/lib.sh setup/flatpaks.txt packaging/io.github.ronaldo_kwan.Dotfiles.desktop
t "pre-push: in another repo (the Obsidian vault) it does nothing" bash -c '
  git init -q "$1/vault" && cd "$1/vault" && echo "refs/heads/main 1111111111111111111111111111111111111111 refs/heads/main 0000000000000000000000000000000000000000" \
    | bash "$2/.githooks/pre-push" origin url >/dev/null' _ "$T" "$ROOT"

echo "What a fix would change (lib.sh diff_lines, check.sh preview_pull)"
printf 'diff --git a/setup/x.json b/setup/x.json\nindex 1..2 100644\n--- a/setup/x.json\n+++ b/setup/x.json\n@@ -1 +1 @@\n-"font": "Arial"\n+"font": "Roboto"\n' > "$T/d.diff"
t "shows the file, then what was removed and added" same "$(diff_lines 10 x < "$T/d.diff")" \
  "$(printf '  setup/x.json:\n    - "font": "Arial"\n    + "font": "Roboto"')"
seq 1 60 | sed 's/^/+line /' | { echo 'diff --git a/f b/f'; cat; } > "$T/long.diff"
t "cuts a long change, and says how to see all of it" same "$(diff_lines 5 'git diff' < "$T/long.diff" | tail -n 1)" \
  "  … and 56 more lines (git diff to see all)"
t "shows nothing for no change" same "$(diff_lines 5 x < /dev/null)" ""
# Two clones of one repo: "laptop" is two commits behind "desktop".
git init -q --bare "$T/remote.git"
git clone -q "$T/remote.git" "$T/laptop" 2>/dev/null
gt() { git -C "$1" -c user.name=t -c user.email=t@t -c commit.gpgsign=false "${@:2}"; }
echo a > "$T/laptop/a" && gt "$T/laptop" add a && gt "$T/laptop" commit -qm first && gt "$T/laptop" push -q origin HEAD 2>/dev/null
git clone -q "$T/remote.git" "$T/desktop" 2>/dev/null
for m in "Add Steam" "Update dock"; do echo "$m" >> "$T/desktop/a"; gt "$T/desktop" commit -qam "$m"; done
gt "$T/desktop" push -q 2>/dev/null; git -C "$T/laptop" fetch -q
load_fn bin/check.sh preview_pull
pulled="$(DOTFILES="$T/laptop" VAULT="$T/none" preview_pull)"
t "lists the commits waiting on GitHub" grep -q 'Add Steam' <<< "$pulled"
t "says how much they change" grep -q '1 file changed, 2 insertions' <<< "$pulled"

echo "Brave Origin's settings (system/etc/brave)"
# (The recommended policy is made from your saved search engine: tested further down.)
policy="$ROOT/system/etc/brave/policies/managed/dotfiles.json"
t "the managed policy file is valid JSON" python3 -c 'import json, sys; json.load(open(sys.argv[1]))' "$policy"
# Every setting in it is explained in docs/apps.md (Brave ignores a misspelt one silently).
undocumented="$(python3 -c 'import json, sys; [print(k) for k in json.load(open(sys.argv[1]))]' "$policy" \
  | while read -r k; do grep -q "\`$k\`" "$ROOT/docs/apps.md" || echo "$k"; done)"
t "every managed setting is in docs/apps.md" same "$undocumented" ""

echo "Brave Origin's own settings (scripts/brave-settings.py)"
bs() { python3 -I "$ROOT/scripts/brave-settings.py" "$@"; }
mkdir -p "$T/brave"
# A made-up profile: kept settings, things Brave changes by itself, and private parts.
cat > "$T/brave/Preferences" <<JSON
{"bookmark_bar": {"show_on_all_tabs": true, "visibility_state": 0, "rendered_on_ntp_count": 3},
 "brave": {"dark_mode": 2, "tabs": {"vertical_tabs_enabled": true},
           "new_tab_page": {"show_clock": true, "p3a_new_tabs_created_daily": [1]},
           "sidebar": {"sidebar_show_option": 1, "sidebar_items": [{"url": "https://secret.example"}]}},
 "download": {"default_directory": "$HOME/Downloads/web"},
 "profile": {"default_content_setting_values": {"notifications": 2},
             "content_settings": {"exceptions": {"cookies": {"https://secret.example,*": {}}}}},
 "signin": {"allowed": true}, "brave_sync_v2": {"seed": "secret-seed"},
 "session": {"startup_urls": ["https://secret.example"]}}
JSON
bs save "$T/brave/Preferences" > "$T/brave/saved.json"
t "keeps the allowlisted settings" python3 -c '
import json, sys; d = json.load(open(sys.argv[1]))
assert d["brave.dark_mode"] == 2 and d["brave.tabs"] == {"vertical_tabs_enabled": True}
assert d["bookmark_bar"] == {"show_on_all_tabs": True, "visibility_state": 0}
assert d["brave.sidebar.sidebar_show_option"] == 1 and d["brave.new_tab_page.show_clock"] is True
assert d["profile.default_content_setting_values"] == {"notifications": 2}' "$T/brave/saved.json"
t "leaves out counters and Brave's own records" not grep -qE 'rendered_on_ntp|p3a' "$T/brave/saved.json"
t "leaves out sites, sync and account details" not grep -qE 'secret|sync|signin|exceptions' "$T/brave/saved.json"
t "stores the home folder as @HOME@" grep -q '"@HOME@/Downloads/web"' "$T/brave/saved.json"
# Putting them back: into a new profile, and into one Brave already has (its other parts stay).
bs restore "$T/brave/saved.json" "$T/brave/new/Default/Preferences"
t "creates a profile Brave hasn't made yet" python3 -c '
import json, os, sys; d = json.load(open(sys.argv[1]))
assert d["brave"]["dark_mode"] == 2 and d["bookmark_bar"]["visibility_state"] == 0
assert d["download"]["default_directory"] == os.path.expanduser("~/Downloads/web")' "$T/brave/new/Default/Preferences"
echo '{"brave": {"dark_mode": 1, "stats": {"x": 1}}, "signin": {"allowed": false}}' > "$T/brave/old.json"
bs restore "$T/brave/saved.json" "$T/brave/old.json"
t "merges into a profile Brave already has" python3 -c '
import json, sys; d = json.load(open(sys.argv[1]))
assert d["brave"]["dark_mode"] == 2 and d["brave"]["stats"] == {"x": 1} and d["signin"] == {"allowed": False}' "$T/brave/old.json"
echo '{"signin.allowed": true, "brave.dark_mode": 1}' > "$T/brave/odd.json"
bs restore "$T/brave/odd.json" "$T/brave/odd-prefs.json"
t "puts back only allowlisted settings from a saved file" python3 -c '
import json, sys; d = json.load(open(sys.argv[1])); assert d == {"brave": {"dark_mode": 1}}, d' "$T/brave/odd-prefs.json"
t "the settings file it writes is readable by you only" same "$(stat -c %a "$T/brave/old.json") $(stat -c %a "$T/brave/new/Default/Preferences")" "600 600"
# Search engines: private windows' is an ordinary setting; normal windows' becomes a policy.
cat > "$T/brave/search.json" <<JSON
{"brave": {"default_private_search_provider_guid": "485bf7d3-0215-45af-87dc-538868000501"},
 "default_search_provider": {"guid": "485bf7d3-0215-45af-87dc-538868000550"},
 "default_search_provider_data": {"template_url_data": {"short_name": "Brave", "keyword": ":br",
   "url": "https://search.brave.com/search?q={searchTerms}", "suggestions_url": "https://search.brave.com/api/suggest?q={searchTerms}",
   "last_visited": "1", "usage_count": 7}}}
JSON
bs save "$T/brave/search.json" > "$T/brave/search-saved.json"
t "saves private windows' engine as a setting" grep -q '"brave.default_private_search_provider_guid": "485bf7d3-0215-45af-87dc-538868000501"' "$T/brave/search-saved.json"
t "saves normal windows' engine: name, keyword and addresses only" python3 -c '
import json, sys; e = json.load(open(sys.argv[1]))["search_engine"]
assert e == {"name": "Brave", "keyword": ":br", "url": "https://search.brave.com/search?q={searchTerms}",
             "suggest_url": "https://search.brave.com/api/suggest?q={searchTerms}"}, e' "$T/brave/search-saved.json"
t "turns it into a recommended policy" python3 -c '
import json, sys; p = json.load(sys.stdin)
assert p["DefaultSearchProviderName"] == "Brave" and p["DefaultSearchProviderEnabled"] is True
assert p["DefaultSearchProviderSearchURL"].startswith("https://search.brave.com/")' < <(bs policy "$T/brave/search-saved.json")
t "no saved engine, no policy" same "$(bs policy "$T/brave/saved.json")" ""
bs restore "$T/brave/search-saved.json" "$T/brave/search-restored.json"
t "never writes normal windows' engine into Brave's settings (Brave would replace it)" python3 -c '
import json, sys; d = json.load(open(sys.argv[1]))
assert "default_search_provider_data" not in d and "default_search_provider" not in d and "search_engine" not in d
assert d["brave"]["default_private_search_provider_guid"].endswith("501")' "$T/brave/search-restored.json"
echo '{"brave": {"dark_mode": 1}}' > "$T/brave/none-picked.json"
t "a profile that picked none keeps the saved engine" same \
  "$(bs save "$T/brave/none-picked.json" "$T/brave/search-saved.json" | python3 -c 'import json, sys; print(json.load(sys.stdin)["search_engine"]["name"])')" Brave
# What opens on start: like the search engine, a policy. A background of your own: its image
# is copied from the dotfiles' wallpapers, or the background left as Brave's.
cat > "$T/brave/start.json" <<JSON
{"session": {"restore_on_startup": 4, "startup_urls": ["https://example.org/"]},
 "brave": {"new_tab_page": {"background": {"type": "custom_image", "selected_value": "mine.jpg", "random": false},
                            "custom_background_image_list": ["mine.jpg"]}}}
JSON
bs save "$T/brave/start.json" > "$T/brave/start-saved.json"
t "saves what opens on start, with its pages" python3 -c '
import json, sys; d = json.load(open(sys.argv[1]))
assert d["startup"] == {"restore_on_startup": 4, "startup_urls": ["https://example.org/"]}, d
assert d["brave.new_tab_page.background"]["selected_value"] == "mine.jpg"' "$T/brave/start-saved.json"
t "puts it back as a recommended policy" python3 -c '
import json, sys; p = json.load(sys.stdin)
assert p == {"RestoreOnStartup": 4, "RestoreOnStartupURLs": ["https://example.org/"]}, p' < <(bs policy "$T/brave/start-saved.json")
t "a profile that picked nothing keeps the saved start choice" same \
  "$(bs save "$T/brave/none-picked.json" "$T/brave/start-saved.json" | python3 -c 'import json, sys; print(json.load(sys.stdin)["startup"]["restore_on_startup"])')" 4
mkdir -p "$T/brave/walls"; echo "an image" > "$T/brave/walls/mine.jpg"
bs restore "$T/brave/start-saved.json" "$T/brave/bg/Default/Preferences" "$T/brave/walls"
t "copies your background image into the profile" same "$(cat "$T/brave/bg/Default/sanitized_background_images/mine.jpg")" "an image"
t "the image is readable by you only" same "$(stat -c %a "$T/brave/bg/Default/sanitized_background_images/mine.jpg")" 600
t "and sets it as the background" python3 -c '
import json, sys; d = json.load(open(sys.argv[1]))["brave"]["new_tab_page"]
assert d["background"]["selected_value"] == "mine.jpg" and d["custom_background_image_list"] == ["mine.jpg"]
assert "session" not in json.load(open(sys.argv[1]))' "$T/brave/bg/Default/Preferences"
bs restore "$T/brave/start-saved.json" "$T/brave/nobg/Default/Preferences" "$T/brave/empty-walls" 2>/dev/null
t "without the image, the background stays Brave's" python3 -c '
import json, sys; d = json.load(open(sys.argv[1])).get("brave", {}).get("new_tab_page", {})
assert "background" not in d and d.get("custom_background_image_list") == [], d' "$T/brave/nobg/Default/Preferences"
# Extensions and themes: Chrome Web Store ones only, as IDs and names.
cat > "$T/brave/ext.json" <<JSON
{"extensions": {"pinned_extensions": ["bbbb"], "settings": {
   "bbbb": {"from_webstore": true, "location": 1, "manifest": {"name": "Bitwarden"}, "preferences": {"secret": "x"}},
   "tttt": {"from_webstore": true, "location": 1, "manifest": {"name": "A Theme", "theme": {"colors": {}}}},
   "cccc": {"from_webstore": false, "location": 5, "manifest": {"name": "Chrome PDF Viewer"}},
   "dddd": {"from_webstore": true, "location": 1, "was_installed_by_default": true, "manifest": {"name": "Default one"}},
   "eeee": {}}},
 "toolbar": {"pinned_actions": ["kActionShowDownloads"]}}
JSON
bs save "$T/brave/ext.json" > "$T/brave/ext-saved.json"
t "saves Web Store extensions and themes, by name" python3 -c '
import json, sys; d = json.load(open(sys.argv[1]))
assert d["extensions"] == [{"id": "tttt", "name": "A Theme", "theme": True}, {"id": "bbbb", "name": "Bitwarden"}], d["extensions"]
assert d["toolbar.pinned_actions"] == ["kActionShowDownloads"] and d["extensions.pinned_extensions"] == ["bbbb"]' "$T/brave/ext-saved.json"
t "never their data" not grep -q secret "$T/brave/ext-saved.json"
t "lists the ones a profile is missing" same "$(bs missing "$T/brave/ext-saved.json" "$T/brave/start.json")" "$(printf 'tttt A Theme\nbbbb Bitwarden')"
t "and none when it has them" same "$(bs missing "$T/brave/ext-saved.json" "$T/brave/ext.json")" ""
# Shields' levels for every site: only the "*,*" entries, never a site's own.
cat > "$T/brave/shields.json" <<JSON
{"brave": {"cosmetic_filtering_migration": true},
 "profile": {"content_settings": {"exceptions": {
   "shieldsAds": {"*,*": {"last_modified": "1", "setting": 2}, "https://secret.example,*": {"setting": 1}},
   "cosmeticFilteringV2": {"*,*": {"setting": {"cosmeticFilteringV2": 1}}},
   "cookies": {"https://secret.example,*": {"setting": 1}}}}}}
JSON
bs save "$T/brave/shields.json" > "$T/brave/shields-saved.json"
t "saves every site's Shields levels" python3 -c '
import json, sys; d = json.load(open(sys.argv[1]))
assert d["shields"] == {"cosmeticFilteringV2": {"cosmeticFilteringV2": 1}, "shieldsAds": 2}, d["shields"]
assert d["brave.cosmetic_filtering_migration"] is True' "$T/brave/shields-saved.json"
t "and not a single site's" not grep -q secret "$T/brave/shields-saved.json"
echo '{"profile": {"content_settings": {"exceptions": {"shieldsAds": {"https://mine.example,*": {"setting": 1}}}}}}' > "$T/brave/shields-old.json"
bs restore "$T/brave/shields-saved.json" "$T/brave/shields-old.json"
t "puts them back, keeping a site's own and the marker Brave needs" python3 -c '
import json, sys; d = json.load(open(sys.argv[1])); ex = d["profile"]["content_settings"]["exceptions"]
assert ex["shieldsAds"] == {"https://mine.example,*": {"setting": 1}, "*,*": {"setting": 2}}, ex
assert ex["cosmeticFilteringV2"]["*,*"] == {"setting": {"cosmeticFilteringV2": 1}}
assert d["brave"]["cosmetic_filtering_migration"] is True' "$T/brave/shields-old.json"
# Content filtering: from Local State, next to the profile's folder, never the rest of it.
mkdir -p "$T/brave/ls/Default"
echo '{"brave": {"dark_mode": 1}}' > "$T/brave/ls/Default/Preferences"
cat > "$T/brave/ls/Local State" <<'JSON'
{"os_crypt": {"encrypted_key": "secret-key"}, "profile": {"info_cache": {"Default": {"user_name": "secret@example.org"}}},
 "brave": {"ad_block": {"checked_all_default_regions": true, "cookie_list_setting_touched": true, "debug_mode": true,
   "custom_filters": "||ads.example.org^",
   "regional_filters": {"AAAA": {"enabled": true}, "BBBB": {"enabled": false}},
   "list_subscriptions": {"https://lists.example.org/mine.txt": {"enabled": true, "title": "Mine", "last_update_attempt": "1", "expires": 7}}},
   "stats": {"secret": 1}}}
JSON
bs save "$T/brave/ls/Default/Preferences" > "$T/brave/ls-saved.json"
t "saves content filtering from Local State" python3 -c '
import json, sys; d = json.load(open(sys.argv[1]))["local_state"]
assert d == {"brave.ad_block.checked_all_default_regions": True, "brave.ad_block.cookie_list_setting_touched": True,
             "brave.ad_block.custom_filters": "||ads.example.org^",
             "brave.ad_block.regional_filters": {"AAAA": {"enabled": True}, "BBBB": {"enabled": False}},
             "brave.ad_block.list_subscriptions": {"https://lists.example.org/mine.txt": {"enabled": True, "name": "Mine"}}}, d' "$T/brave/ls-saved.json"
t "and nothing else from it" not grep -qE 'secret|debug_mode|last_update|title' "$T/brave/ls-saved.json"
t "no Local State, nothing saved from it" not grep -q local_state "$T/brave/saved.json"
# Back into a Local State Brave already has: its other parts, and a subscription's download
# record, stay; and into one Brave hasn't made yet.
mkdir -p "$T/brave/ls2/Default"
cat > "$T/brave/ls2/Local State" <<'JSON'
{"os_crypt": {"encrypted_key": "kept-key"}, "brave": {"ad_block": {"custom_filters": "old",
   "regional_filters": {"CCCC": {"enabled": true}, "BBBB": {"enabled": true}},
   "list_subscriptions": {"https://lists.example.org/mine.txt": {"enabled": false, "last_update_attempt": "9"}}}}}
JSON
bs restore "$T/brave/ls-saved.json" "$T/brave/ls2/Default/Preferences"
t "puts content filtering back into Local State, keeping the rest" python3 -c '
import json, sys; d = json.load(open(sys.argv[1])); ab = d["brave"]["ad_block"]
assert d["os_crypt"] == {"encrypted_key": "kept-key"} and ab["custom_filters"] == "||ads.example.org^"
assert ab["regional_filters"] == {"AAAA": {"enabled": True}, "BBBB": {"enabled": False}, "CCCC": {"enabled": True}}, ab
assert ab["list_subscriptions"] == {"https://lists.example.org/mine.txt": {"enabled": True, "last_update_attempt": "9"}}, ab
assert ab["checked_all_default_regions"] is True' "$T/brave/ls2/Local State"
t "Local State stays readable by you only" same "$(stat -c %a "$T/brave/ls2/Local State")" 600
bs restore "$T/brave/ls-saved.json" "$T/brave/ls3/Default/Preferences"
t "creates Local State if Brave hasn't" python3 -c '
import json, sys; ab = json.load(open(sys.argv[1]))["brave"]["ad_block"]; assert ab["custom_filters"] == "||ads.example.org^"' "$T/brave/ls3/Local State"
echo '{"local_state": {"os_crypt.encrypted_key": "x", "brave.ad_block.debug_mode": true, "brave.ad_block.custom_filters": "a"}}' > "$T/brave/ls-odd.json"
bs restore "$T/brave/ls-odd.json" "$T/brave/ls4/Default/Preferences"
t "puts back only allowlisted Local State settings from a saved file" python3 -c '
import json, sys; d = json.load(open(sys.argv[1])); assert d == {"brave": {"ad_block": {"custom_filters": "a"}}}, d' "$T/brave/ls4/Local State"
t "no saved content filtering, Local State untouched" not test -e "$T/brave/new/Local State"
# (Less the names: a subscription's comes back once Brave downloads it again.)
t "content filtering saved, put back and saved again is the same" same "$(bs save "$T/brave/ls3/Default/Preferences")" \
  "$(python3 -c '
import json, sys; d = json.load(open(sys.argv[1]))
for lists in d["local_state"].values():
    for e in lists.values() if isinstance(lists, dict) else []:
        e.pop("name", None)
json.dump(d, sys.stdout, indent=1, sort_keys=True); print()' "$T/brave/ls-saved.json")"
# Names: from Brave's list catalog (the newest, if there are two), and a subscription's title.
mkdir -p "$T/brave/ls/comp/1.0.1" "$T/brave/ls/comp/1.0.2"
echo '[{"uuid": "AAAA", "title": "Old name"}]' > "$T/brave/ls/comp/1.0.1/list_catalog.json"
echo '[{"uuid": "AAAA", "title": "List A", "desc": "x"}, {"uuid": "ZZZZ", "title": "Not on"}]' > "$T/brave/ls/comp/1.0.2/list_catalog.json"
touch -d '1 hour ago' "$T/brave/ls/comp/1.0.1/list_catalog.json"
bs save "$T/brave/ls/Default/Preferences" > "$T/brave/ls-named.json"
t "saves each filter list's name next to its ID" python3 -c '
import json, sys; d = json.load(open(sys.argv[1]))["local_state"]
assert d["brave.ad_block.regional_filters"] == {"AAAA": {"enabled": True, "name": "List A"}, "BBBB": {"enabled": False}}, d
assert d["brave.ad_block.list_subscriptions"] == {"https://lists.example.org/mine.txt": {"enabled": True, "name": "Mine"}}, d' "$T/brave/ls-named.json"
bs restore "$T/brave/ls-named.json" "$T/brave/ls5/Default/Preferences"
t "and leaves the names out when putting them back" python3 -c '
import json, sys; ab = json.load(open(sys.argv[1]))["brave"]["ad_block"]
assert ab["regional_filters"] == {"AAAA": {"enabled": True}, "BBBB": {"enabled": False}}, ab
assert ab["list_subscriptions"] == {"https://lists.example.org/mine.txt": {"enabled": True}}, ab' "$T/brave/ls5/Local State"
echo '{"translate_allowlists": {"de": "en"}, "translate_blocked_languages": ["fr"], "translate_recent_target": "en", "translate_site_blocklist_with_time": {"secret.example": "1"}, "translate_accepted_count": {"de": 3}}' > "$T/brave/tr.json"
t "saves the languages to always and never translate, not sites or counts" python3 -c '
import json, sys; d = json.load(sys.stdin)
assert d == {"translate_allowlists": {"de": "en"}, "translate_blocked_languages": ["fr"], "translate_recent_target": "en"}, d' < <(bs save "$T/brave/tr.json")
echo '{"custom_links": {"initialized": true, "list": [{"isMostVisited": false, "title": "Mine", "url": "https://example.org/"}, {"isMostVisited": true, "title": "From history", "url": "https://secret.example/"}]}}' > "$T/brave/links.json"
t "saves the new tab shortcuts you added, not ones from your history" python3 -c '
import json, sys; d = json.load(sys.stdin)["custom_links"]
assert d == {"initialized": True, "list": [{"isMostVisited": False, "title": "Mine", "url": "https://example.org/"}]}, d' < <(bs save "$T/brave/links.json")
t "a profile saved, put back and saved again is the same" same "$(bs save "$T/brave/new/Default/Preferences")" "$(cat "$T/brave/saved.json")"

echo "Signing-key files (install-apps.sh key_ok)"
load_fn bin/install-apps.sh key_ok
# Three throwaway keys, made here (no network): A and B are "the maker's", X is someone else's.
export GNUPGHOME="$T/gnupg"; mkdir -m 700 "$GNUPGHOME"
for k in A B X; do
  gpg --batch --quiet --passphrase '' --quick-gen-key "Test $k <$k@test.invalid>" ed25519 sign never 2>/dev/null
  gpg --batch --quiet --export "$k@test.invalid" > "$T/key$k.gpg"
done
fpr_of() { gpg --show-keys --with-colons "$1" 2>/dev/null | awk -F: '$1=="fpr"{print $10; exit}'; }
fA="$(fpr_of "$T/keyA.gpg")" fB="$(fpr_of "$T/keyB.gpg")"
cat "$T/keyA.gpg" "$T/keyB.gpg" > "$T/keyAB.gpg"; cat "$T/keyAB.gpg" "$T/keyX.gpg" > "$T/keyABX.gpg"
gpg --batch --quiet --armor --export A@test.invalid > "$T/keyA.asc"
t "one key, the expected one" key_ok "$T/keyA.gpg" "$fA"
t "an armoured key file works too" key_ok "$T/keyA.asc" "$fA"
t "several keys, exactly the expected ones (in any order)" key_ok "$T/keyAB.gpg" "$fB" "$fA"
t "stops a file with an extra key" not key_ok "$T/keyABX.gpg" "$fA" "$fB" 2>/dev/null
t "stops a file missing an expected key" not key_ok "$T/keyA.gpg" "$fA" "$fB" 2>/dev/null
t "stops someone else's key" not key_ok "$T/keyX.gpg" "$fA" 2>/dev/null
t "stops a file that isn't a key" not key_ok "$ROOT/README.md" "$fA" 2>/dev/null
# signed_source: an update source's package list, signed by the maker's key, either with the
# signature inside (InRelease) or beside it (Release and Release.gpg). Local file:// sources.
load_fn bin/install-apps.sh fetch; load_fn bin/install-apps.sh signed_source
repo_with() {   # repo_with <name> <signing key> <inline|detached|unsigned>
  local d="$T/repos/$1/dists/s"; mkdir -p "$d"; echo "Suite: s" > "$d/Release"
  case "$3" in
    inline) gpg --batch --yes --quiet --local-user "$2@test.invalid" --clearsign -o "$d/InRelease" "$d/Release"; rm "$d/Release" ;;
    detached) gpg --batch --yes --quiet --local-user "$2@test.invalid" --detach-sign -o "$d/Release.gpg" "$d/Release" ;;
  esac
  echo "file://$T/repos/$1"
}
TMP="$T/signed"; mkdir -p "$TMP"
signed() { signed_source "$1" "$T/keyA.gpg" "$fA" "$2" s >/dev/null 2>&1; }
t "signed_source: InRelease signed with the maker's key" signed in "$(repo_with in A inline)"
t "... or Release with its signature in Release.gpg (as Claude Desktop's)" signed det "$(repo_with det A detached)"
t "... which leaves the signed list for the next steps" same "$(cat "$TMP/det.Release")" "Suite: s"
t "stops InRelease signed with someone else's key" not signed inx "$(repo_with inx X inline)"
t "stops Release.gpg from someone else's key" not signed detx "$(repo_with detx X detached)"
t "stops a Release with no signature at all" not signed none "$(repo_with none A unsigned)"
t "... and leaves no unsigned list behind" not test -e "$TMP/none.Release"
gpgconf --kill gpg-agent 2>/dev/null; unset GNUPGHOME   # (its agent would outlive the test)

echo "Saved files put back (install.sh put_file)"
load_fn bin/install.sh put_file
mkdir -p "$T/put"; echo saved > "$T/put/src"; echo mine > "$T/put/conf"
put_file "$T/put/src" "$T/put/conf" >/dev/null
echo changed-by-the-app > "$T/put/conf"
put_file "$T/put/src" "$T/put/conf" >/dev/null
t "the file is the saved one" same "$(cat "$T/put/conf")" saved
t "the first .orig (yours from before) is kept on a second run" same "$(cat "$T/put/conf.orig")" mine
t "the file it replaced the second time is in .prev" same "$(cat "$T/put/conf.prev")" changed-by-the-app

echo "Display settings (install.sh monitors_for_here)"
load_fn bin/install.sh monitors_for_here
mkdir -p "$T/mon"
cat > "$T/mon/two.xml" <<'EOF'
<monitors><configuration>
<monitorspec><connector>DP-1</connector><vendor>DEL</vendor><product>U2720Q</product><serial>@SERIAL@</serial></monitorspec>
<monitorspec><connector>DP-2</connector><vendor>DEL</vendor><product>U2720Q</product><serial>@SERIAL@</serial></monitorspec>
</configuration></monitors>
EOF
# screens "(('connector', 'maker', 'model', 'serial'), [..." ...: what GNOME reports as connected
screens() { printf '#!/bin/sh\necho "(uint32 1, [%s])"\n' "$*" > "$T/bin/gdbus"; chmod +x "$T/bin/gdbus"; }
serials() { PATH="$T/bin:$PATH" monitors_for_here "$1" | grep -o '<serial>[^<]*' | sed 's/<serial>//' | tr '\n' ' '; }
screens "(('DP-1', 'DEL', 'U2720Q', 'AAA'), [()]), (('DP-2', 'DEL', 'U2720Q', 'BBB'), [()])"
t "two identical screens each get their own serial" same "$(serials "$T/mon/two.xml")" "AAA BBB "
screens "(('HDMI-1', 'DEL', 'U2720Q', 'AAA'), [()]), (('HDMI-2', 'DEL', 'U2720Q', 'BBB'), [()])"
t "identical screens that can't be told apart: left alone" not bash -c \
  'source <(sed -n "/^monitors_for_here() {/,/^}/p" "$1/bin/install.sh"); have() { command -v "$1" >/dev/null; }; PATH="$2:$PATH" monitors_for_here "$3" >/dev/null' \
  _ "$ROOT" "$T/bin" "$T/mon/two.xml"
screens "(('eDP-2', 'EDO', 'LEN151WQXGA', 'S1'), [()]), (('HDMI-1', 'MSI', 'MSI MP2412', 'S2'), [()])"
t "a screen on another connector, the only one of its model, still matches" \
  same "$(serials "$SETUP/apps/monitors.xml")" "S1 S2 S1 "

echo "Snapshots (dot save, dot push)"
# A stand-in dconf: `dump` prints one setting, except for a folder with nothing set.
printf '#!/bin/sh\n[ "$1" = dump ] && [ "$2" = /org/gnome/desktop/wm/keybindings/ ] && exit 0\n[ "$1" = dump ] && printf "[/]\\nk=1\\n"\nexit 0\n' > "$T/bin/dconf"
chmod +x "$T/bin/dconf"
dump_ok() { PATH="$T/bin:$PATH" bash "$ROOT/scripts/dump-desktop-settings.sh" > "$T/desktop.dconf" && grep -q '^\[org/gnome/deja-dup\]' "$T/desktop.dconf"; }
t "an empty dconf folder doesn't stop the desktop settings halfway" dump_ok
cp -r "$SETUP" "$T/snap-setup"; before="$(sha256sum < "$T/snap-setup/desktop-settings.dconf")"
printf '#!/bin/sh\nexit 1\n' > "$T/bin/dconf"
snap_rc=0; PATH="$T/bin:$PATH" bash "$ROOT/scripts/snapshot.sh" "$T/snap-setup" >/dev/null 2>&1 || snap_rc=$?
t "a failed read of the desktop settings makes snapshot.sh fail" same "$snap_rc" 1
t "... and leaves the saved desktop-settings.dconf as it was" same "$(sha256sum < "$T/snap-setup/desktop-settings.dconf")" "$before"
t "... with no half-written file left" not test -e "$T/snap-setup/desktop-settings.dconf.new"
mv "$T/bin/dconf" "$T/bin/dconf.off"   # (later checks use no dconf)

echo "What the dotfiles added (dot uninstall removes only these)"
ADDED_FILE="$T/state/added" WEEKLY_JOB="$T/no-weekly-job"   # (this computer may have the real one)
t "without a record, everything counts as added (as before)" was_added app:chrome
added_init
t "a fresh computer's record isn't legacy" not grep -qx legacy "$ADDED_FILE"
t "something not recorded wasn't added" not was_added app:chrome
mark_added app:chrome; mark_added app:chrome
t "something recorded was added" was_added app:chrome
t "recorded once" same "$(grep -cx app:chrome "$ADDED_FILE")" 1
t "a dry run records nothing" bash -c 'DRY_RUN=1; source "$1/bin/lib.sh"; ADDED_FILE="$2"; mark_added pkg:vlc; ! grep -qx pkg:vlc "$2"' _ "$ROOT" "$ADDED_FILE"
ADDED_FILE="$T/state/legacy" old_wallpaper="$T/legacy-home/${WALLPAPER#"$HOME"/}"   # its wallpaper is there
mkdir -p "$(dirname "$old_wallpaper")"; touch "$old_wallpaper"
WALLPAPER="$old_wallpaper" added_init
t "a computer set up before the record is legacy: everything counts" was_added app:steam
ADDED_FILE="$T/state/none"

echo "Why an extension didn't install (install.sh download_extension)"
load_fn bin/install.sh download_extension
# A stand-in curl: exits with $CURL_RC, or answers HTTP $CURL_CODE.
printf '#!/bin/sh\n[ "${CURL_RC:-0}" = 0 ] || exit "$CURL_RC"\nprintf "%%s" "$CURL_CODE"\n' > "$T/bin/curl"; chmod +x "$T/bin/curl"
why() { EXTENSIONS_SITE=https://extensions.gnome.org PATH="$T/bin:$PATH" download_extension x@y 49 "$T/ext.zip"; }
t "no internet says so" same "$(CURL_RC=6 why)" "couldn't reach extensions.gnome.org (no internet?)"
t "no version for this GNOME says so" same "$(CURL_CODE=404 why)" "extensions.gnome.org has no version of it for GNOME 49 (yet)"
t "a site error says so" same "$(CURL_CODE=503 why)" "extensions.gnome.org answered with an error (HTTP 503); try again later"
mv "$T/bin/curl" "$T/bin/curl.off"

echo "Other fixes"
trap_kept() {
  bash -c 'source "$1/bin/lib.sh"; trap "echo stop" TERM; UI_TTY=1
    quiet test true >/dev/null 2>&1 </dev/null; [[ -n "$(trap -p TERM)" ]]' _ "$ROOT"
}
t "quiet() keeps the progress panel's TERM trap" trap_kept
fix_run() {   # fix_run <command>: one dot check fix of a "demo" problem, answered yes
  bash -c 'source "$1/bin/lib.sh"; for f in fix_why fix_step; do source <(sed -n "/^$f() {/,/^}/p" "$1/bin/check.sh"); done
    YES_ALL=1; declare -A FIX_WHY=([demo]=$'"'"'the demo is broken\n'"'"')
    half() { false; echo "    KEPT-GOING"; }
    fix_step demo "A fix" "Fix it?" "$2"; [[ "${FAILED[*]}" == "A fix" ]] && echo MARKED-FAILED' _ "$ROOT" "$1"
}
t "a dot check fix stops at its first error and is marked failed" same "$(fix_run half | grep -cE 'KEPT-GOING|MARKED-FAILED')" 1
t "it shows the fix's problems before asking" grep -q '✘ the demo is broken' <<< "$(fix_run true)"
# Saving, at the end of the fixes: the snapshots, then GitHub, each asked on its own.
t "ask_no: no terminal means no" not bash -c 'source "$1/bin/lib.sh"; YES_ALL=0; ask_no "Push?" < /dev/null' _ "$ROOT"
t "ask_no: yes to everything still says yes" bash -c 'source "$1/bin/lib.sh"; YES_ALL=1; ask_no "Push?" >/dev/null' _ "$ROOT"
saving() {   # saving <fixes> <answer to the snapshots: ok or skip>: the steps the end of dot check offers
  bash -c 'source "$1/bin/lib.sh"
    FIXES=" $2 " ANSWER="$3" DOTFILES=/dots VAULT=/none RESULTS=()
    has_fix() { [[ "$FIXES" == *" $1 "* ]]; }
    repo_state() { echo uncommitted; }
    fix_step() { echo "$1: asked with ${FIX_ASK:-ask}, runs ${*:4}"; RESULTS+=("$ANSWER|$2|0"); }
    eval "$(sed -n "/^# Saving last/,/^summary$/p" "$1/bin/check.sh" | sed "\$d")"' _ "$ROOT" "$1" "$2"
}
t "saving: the snapshots first (Enter = yes), then GitHub (Enter = no)" same "$(saving save ok)" \
  $'save: asked with ask, runs refresh_snapshots\npush: asked with ask_no, runs /dots/dot push --yes'
t "saving: snapshots declined, so the push doesn't refresh them either" same "$(saving save skip | tail -1)" \
  "push: asked with ask_no, runs /dots/dot push --yes --no-snapshot"
t "saving: nothing to refresh, just the push" same "$(saving push ok)" "push: asked with ask_no, runs /dots/dot push --yes"
# SUDO=false: the edit of the source file fails (for any user, root too).
mkdir -p "$T/src"; printf 'Types: deb\nEnabled: no\n' > "$T/src/app.sources"
src_rc=0; (cd "$ROOT" && SOURCES_DIR="$T/src" SUDO=false ./bin/post-upgrade.sh --sources-only >/dev/null 2>&1) || src_rc=$?
t "post-upgrade.sh --sources-only fails when it can't switch a source on" same "$src_rc" 1
sed -n '/^# Remember what was picked/,/^fi$/p' "$ROOT/bootstrap.sh" > "$T/choices.sh"
mkdir -p "$HOME/.config/dotfiles"; echo terminal > "$HOME/.config/dotfiles/choices"
DOTFILES_CHOICES='' DOTFILES_SKIP='' bash "$T/choices.sh" >/dev/null
t "bootstrap.sh with no picks removes earlier choices" not test -e "$HOME/.config/dotfiles/choices"
load_fn bin/install.sh reminder_folder
REMINDER_DROPIN="$T/dropin.conf"
reminder_in() { DOTFILES="$1" reminder_folder >/dev/null; }
reminder_in "$T/my 100% code/dotfiles"
t "dotfiles elsewhere: the reminder's drop-in runs them there" \
  grep -qxF "ExecStart=\"$T/my 100%% code/dotfiles/bin/check.sh\" --notify" "$REMINDER_DROPIN"
reminder_in "$DEFAULT_DOTFILES"
t "back in the default folder: the drop-in is removed" not test -e "$REMINDER_DROPIN"

group_end; } > "$GROUPS_OUT/2" 2>&1 &

{ group_start 3
echo "The dot command"
mkdir -p "$T/dotcopy/bin"; cp "$ROOT/dot" "$T/dotcopy/"; cp "$ROOT/bin/lib.sh" "$T/dotcopy/bin/"
mkdir -p "$T/dotcopy/scripts"
for s in bin/install.sh bin/install-apps.sh bin/fresh-install.sh bin/post-upgrade.sh bin/uninstall.sh bin/check.sh scripts/test-vm.sh; do
  printf '#!/bin/sh\ntouch "%s/ran"\n' "$T/dotcopy" > "$T/dotcopy/$s"; chmod +x "$T/dotcopy/$s"
done
dot_rc() { local rc=0; "$T/dotcopy/dot" "$@" >/dev/null 2>&1 || rc=$?; echo "$rc"; }
for c in install apps fresh upgrade uninstall check vm; do
  t "dot $c --help explains it without starting the script" \
    same "$(dot_rc "$c" --yes --help)|$(test -e "$T/dotcopy/ran" && echo ran)" "0|"
done
t "dot help lists every command" same "$("$T/dotcopy/dot" help | grep -cE '^  (push|pull|check|edit|cd|install|apps|ssh|upgrade|fresh|uninstall|vm|help)\b')" 13
t "dot vm runs the virtual machine test" bash -c '"$1/dot" vm >/dev/null 2>&1; test -e "$1/ran"' _ "$T/dotcopy"
rm -f "$T/dotcopy/ran"
t "an unknown command exits 2" same "$(dot_rc frobnicate)" 2
t "an unknown option exits 2" same "$(dot_rc push --frobnicate)" 2
t "dot push takes --no-snapshot (not a wrong option, exit 2)" bash -c '[[ "$1" != 2 ]]' _ "$(dot_rc push --no-snapshot)"
t "an old name says what replaced it" grep -q "dot push" < <("$T/dotcopy/dot" notes 2>&1)
t "help for a command that doesn't exist exits 2" same "$(dot_rc help frobnicate)" 2
# dot's functions, without running it (shellcheck checks dot itself)
# shellcheck source=/dev/null
source <(sed -n '/^# --- The commands/,/^# --- Run/p' "$ROOT/dot")
t "a typo gets the closest command" same "$(suggest psuh)|$(suggest chek)|$(suggest instal)" "dot push|dot check|dot install"
t "a start that fits several lists them" same "$(suggest pu)" "dot push or dot pull"
t "nothing close: no suggestion" same "$(suggest zzzzz)" ""
t "distance counts edits" same "$(distance kitten sitting)|$(distance push push)" "3|0"
t "auto message: one area" same "$(printf 'setup/gnome-desktop.dconf\nsetup/desktop-settings.dconf\n' | auto_message)" "Update desktop settings"
t "auto message: two areas" same "$(printf 'bash/.bashrc\nsetup/flatpaks.txt\n' | auto_message)" "Update bash config and Flatpak apps"
t "auto message: many areas" same "$(printf 'bash/.bashrc\nsetup/flatpaks.txt\nsetup/dock-favorites.txt\nREADME.md\n' | auto_message)" "Update bash config, Flatpak apps and 2 more"
t "auto message: Brave settings" same "$(printf 'setup/apps/brave-settings.json\n' | auto_message)" "Update Brave settings"
t "auto message: nothing" same "$(auto_message </dev/null)" "Update settings"
t "the menu lists only commands with a label" same "$(menu_items setup | cut -d'|' -f2 | tr '\n' ' ')" "install apps ssh upgrade "
t ".bashrc's completion finds every command" same \
  "$(sed -n 's/^  "\([a-z]\{1,\}\)|.*/\1/p' "$ROOT/dot" | tr '\n' ' ')" "$(names | tr '\n' ' ')"

echo "Setting up from a release"
# A stand-in GitHub repo with a release tag, and bootstrap.sh's part that downloads it.
git init -q -b main "$T/origin" && git -C "$T/origin" -c user.name=t -c user.email=t@e commit -q --allow-empty -m one
git -C "$T/origin" tag v0.1.0 && git -C "$T/origin" -c user.name=t -c user.email=t@e commit -q --allow-empty -m two
sed -n '/^# DOTFILES_REF: set up from/,/^exec /p' "$ROOT/bootstrap.sh" | sed '$d' > "$T/get.sh"
get() { REPO="file://$T/origin" DIR="$T/clone" DOTFILES_REF="${1:-}" bash -e "$T/get.sh" >/dev/null 2>&1; }
on() { echo "$(git -C "$T/clone" symbolic-ref -q --short HEAD)|$(git -C "$T/clone" log -1 --format=%s)"; }
get v0.1.0
t "DOTFILES_REF sets up from that release, on main" same "$(on)" "main|one"
get v0.1.0
t "... again on a computer that already has it" same "$(on)" "main|one"
pushed() { repo_ready "$T/clone" 2>/dev/null; }   # (dot's functions were loaded above)
t "dot push waits for dot pull while GitHub has newer commits" not pushed
get
t "without DOTFILES_REF: main, up to date" same "$(on)" "main|two"
git -C "$T/clone" -c advice.detachedHead=false checkout -q v0.1.0
get
t "a release from an older bootstrap.sh (not on a branch) goes back to main" same "$(on)" "main|two"
git -C "$T/clone" -c advice.detachedHead=false checkout -q v0.1.0
t "dot push won't commit when not on a branch" not pushed
git -C "$T/clone" checkout -q main
git -C "$T/clone" -c user.name=t -c user.email=t@e commit -q --allow-empty -m mine
t "DOTFILES_REF stops when main has commits not on GitHub" not get v0.1.0
t "... and leaves them" same "$(on)" "main|mine"
# bootstrap.sh's part that installs the dot app from the pin, with stand-ins for wget (a local
# file), sudo and dotfiles that write down what they were asked.
sed -n '/^# The dot app (a window/,/^fi$/p' "$ROOT/bootstrap.sh" > "$T/app.sh"
mkdir -p "$T/appdir/dist" "$T/appbin"
printf 'the deb\n' > "$T/app.deb"
good_sum="$(sha256sum "$T/app.deb" | cut -d' ' -f1)"
printf '#!/bin/sh\necho "dotfiles $* in $DOTFILES" > "%s/app.ran"\n' "$T" > "$T/appbin/dotfiles"
chmod +x "$T/appbin/dotfiles"
app() {   # app <url> <sha256>: run that part with this pin; what ran is in $T/app.sudo, $T/app.ran
  printf 'tag=v9.9.9\nurl=%s\nsha256=%s\n' "$1" "$2" > "$T/appdir/dist/app.pin"
  rm -f "$T/app.sudo" "$T/app.ran"
  ( wget() { cp "$T/app.deb" "$2"; }   # wget -qO <file> <url>
    sudo() { echo "sudo $*" > "$T/app.sudo"; }
    export -f wget sudo; export T
    DIR="$T/appdir" PATH="$T/appbin:$PATH" bash -e "$T/app.sh" --yes ) >/dev/null 2>&1
}
deb_url=https://example.invalid/r/dotfiles_9.9.9-1_amd64.deb
app "$deb_url" "$good_sum"
t "app.pin: the pinned .deb is installed" grep -q '^sudo apt-get install -y -qq /.*/dotfiles_9.9.9-1_amd64.deb$' "$T/app.sudo"
t "... then dot fresh sets the computer up, with the options and the dotfiles folder" \
  same "$(cat "$T/app.ran")" "dotfiles fresh --yes in $T/appdir"
nothing_ran() { [[ ! -e "$T/app.sudo" && ! -e "$T/app.ran" ]]; }
wrong_sum() { ! app "$deb_url" "$(printf '0%.0s' {1..64})" && nothing_ran; }
bad_pins() { ! app http://example.invalid/x.deb "$good_sum" && nothing_ran && ! app "$deb_url" "" && nothing_ran; }
t "a download that isn't the pinned one is refused: nothing installed, nothing run" wrong_sum
t "a pin that isn't https, or has no checksum, is refused too" bad_pins
# The website offers the newest v1.2.3 tag (by version, not by name: v1.10.0 > v1.9.0).
for v in v1.2.0 v1.10.0 v1.9.0 test-tag; do git -C "$T/origin" tag "$v"; done
newest="$(python3 -I -B - "$ROOT/scripts/build-site.py" "$T/origin" <<'PY'
import importlib.util, pathlib, sys
spec = importlib.util.spec_from_file_location("build_site", sys.argv[1])
m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
m.ROOT = pathlib.Path(sys.argv[2]); print(m.latest_release())
PY
)"
t "build-site.py finds the latest release" same "$newest" v1.10.0
# The docs site (site/docs/): built from the repo's Markdown and dot's own help (build_docs stops on a
# link to a heading that doesn't exist), and the Markdown comes out as the site shows it.
site_py() {
  python3 -I -B - "$ROOT/scripts/build-site.py" "$@" <<'PY'
import importlib.util, sys
spec = importlib.util.spec_from_file_location("build_site", sys.argv[1])
m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
what = sys.argv[2]
if what == "pages":      # the pages' ids
    print(" ".join(p["id"] for p in m.build_docs()))
elif what == "commands": # the commands in dot's table that the dot page shows
    page = next(p for p in m.build_docs() if p["id"] == "dot")
    print(" ".join(c["name"] for c in m.dot_commands()[0] if f'<code>dot {c["name"]}' in page["html"]))
else:                    # Markdown, as a page in docs/ called t.md
    page = m.Page("t", "docs/t.md")
    print(m.blocks(what.split("\n"), page, {"docs/t.md": {"id": "t", "readme_slugs": set()}}))
PY
}
t "build-site.py builds every docs page, with no broken links" same "$(site_py pages 2>&1)" "start dot new-computer apps brave-phone maintenance files"
t "... and the dot page has every command in dot's table" same "$(site_py commands)" \
  "$(sed -n 's/^  "\([a-z]\{1,\}\)|.*/\1/p' "$ROOT/dot" | tr '\n' ' ' | sed 's/ $//')"
t "... and turns Markdown into the site's HTML" same "$(site_py $'## The `dot` menu\n\n- [ ] Run **dot ssh** ([how](#signed-commits))\n\n> [!TIP]\n> Use <kbd>Tab</kbd>.\n\n| A | B |\n|---|---|\n| `x` | [y](../setup/) |')" \
  '<h2 id="t-the-dot-menu">The <code>dot</code> menu</h2>
<ul><li class=task><input type="checkbox" disabled> Run <strong>dot ssh</strong> (<a href="#t-signed-commits">how</a>)</li></ul>
<div class="alert tip"><p class="alert-title">Tip</p><p>Use <kbd>Tab</kbd>.</p></div>
<div class="tbl"><table><thead><tr><th>A</th><th>B</th></tr></thead><tbody><tr><td><code>x</code></td><td><a href="https://github.com/ronaldo-kwan/dotfiles/tree/main/setup">y</a></td></tr></tbody></table></div>'

# The restart at the end of a new computer's setup: apt refuses it while another update
# runs (the weekly one starts about 10 minutes after a new computer does).
restarts() (   # restarts <times refused>: what restart_now does (stand-ins for sudo and the waits)
  load_fn bin/fresh-install.sh restart_now
  refused="$1" asked=0 waits=0
  sudo() { asked=$((asked + 1)); (( asked > refused )); }
  apt_wait() { waits=$((waits + 1)); }
  sleep() { :; }; warn() { echo "! $*"; }; note() { :; }
  restart_now; echo "rc=$? asked=$asked waits=$waits"
)
t "restart_now: refused twice (apt busy), restarts the third time, waiting for apt each time" \
  same "$(restarts 2)" "rc=0 asked=3 waits=3"
t "restart_now: still refused, says so (and the setup doesn't end in an error)" \
  same "$(restarts 9 | tr '\n' ' ')" "! couldn't restart: something is still installing (systemd-inhibit --list shows what) rc=1 asked=3 waits=3 "

group_end; } > "$GROUPS_OUT/3" 2>&1 &

# (with the weekly reminder: it counts the backups this section leaves in the home folder)
{ group_start 4
echo "dot check: the record and backups"
load_fn bin/check.sh adopt_record
ADDED_FILE="$T/state/adopt"; printf 'legacy\n' > "$ADDED_FILE"
t "a legacy record is noticed" added_is_legacy
adopted() (   # ( ): the stand-ins below stay in here
  added_candidates() { printf 'app:chrome|Google Chrome\npkg:vlc|vlc (Ubuntu app)\n'; }
  ui_gum() { false; }; ask() { [[ "$1" != *vlc* ]]; }   # "you had VLC before"
  adopt_record >/dev/null
)
adopted
t "your answers replace it: only what the dotfiles added" same "$(grep -v '^#' "$ADDED_FILE")" app:chrome
t "... and it's no longer legacy" not added_is_legacy
t "added_candidates runs on this computer" eval 'added_candidates >/dev/null'
load_fn bin/check.sh dotfiles_backups
mkdir -p "$HOME/.config/qBittorrent"
touch "$HOME/.bashrc.orig" "$HOME/.bashrc.orig.20261122-101010" "$HOME/.config/qBittorrent/qBittorrent.conf.prev"
t "dot check lists the backups install.sh made" same "$(dotfiles_backups | sed "s|$HOME/||" | sort | tr '\n' ' ')" \
  ".bashrc.orig .bashrc.orig.20261122-101010 .config/qBittorrent/qBittorrent.conf.prev "

# Backups: on, off, never run (a new computer, nowhere to back up to yet), or behind.
load_fn bin/check.sh backups_state
backups_with() (   # backups_with <periodic> <last-backup, as gsettings shows it> [interval]: what it says
  gsettings() {    # ( ): this stand-in stays in here
    case "$1 ${3:-}" in
      "list-keys "*) return 0 ;;
      "get periodic") echo "$bk_periodic" ;;
      "get last-backup") echo "$bk_last" ;;
      "get periodic-period") echo "${bk_interval:-7}" ;;
    esac
  }
  bk_periodic="$1" bk_last="$2" bk_interval="${3:-}"
  backups_state
)
days_ago() { printf "'%s'" "$(date -d "-$1 days" --iso-8601=seconds)"; }
t "backups: off" same "$(backups_with false "''")" off
t "backups: on, but none has run yet (a new computer) is never, not on" same "$(backups_with true "''")" never
t "backups: on, the last one 3 days ago" same "$(backups_with true "$(days_ago 3)")" "on 3"
t "backups: more than twice the interval ago is late" same "$(backups_with true "$(days_ago 20)" 7)" "late 20"
t "backups: a month-long interval isn't late at 20 days" same "$(backups_with true "$(days_ago 20)" 30)" "on 20"
t "backups: Backups not installed says nothing" same "$(gsettings() { return 1; }; backups_state)" ""

echo "The weekly reminder (check.sh --notify)"
# notify-send is a stand-in, so no real notification pops up.
printf '#!/bin/sh\nexit 0\n' > "$T/bin/notify-send"; chmod +x "$T/bin/notify-send"
remind() { PATH="$T/bin:$PATH" ADDED_FILE="$1" timeout 120 bash "$ROOT/bin/check.sh" --notify 2>/dev/null; }
mkdir -p "$T/state" && printf 'legacy\n' > "$T/state/remind-legacy"
for day in 1 2 3; do touch "$HOME/.bashrc.orig.2026010$day-000000"; done   # 6, with the 3 from above
reminder="$(remind "$T/state/remind-legacy")"
t "it mentions a legacy record" grep -q "which apps you had before" <<< "$reminder"
t "it mentions backups once they pile up (6)" grep -q "6 backups of files the dotfiles replaced" <<< "$reminder"
rm -f "$HOME"/.bashrc.orig.2026010?-000000
printf '# answered\n' > "$T/state/remind-answered"
reminder="$(remind "$T/state/remind-answered")"
t "... but not once the record is answered" not grep -q "which apps you had before" <<< "$reminder"
t "... nor for a few backups (3)" not grep -q "backups of files the dotfiles replaced" <<< "$reminder"

group_end; } > "$GROUPS_OUT/4" 2>&1 &

{ group_start 5
echo "The virtual machine test (scripts/test-vm.sh)"
# Only its pieces that need no machine: the command it pastes, the machine's description
# and the installer's answers. (Run in a bash of their own: sourcing it redefines ok().)
vm() { bash -c 'source "$1/scripts/test-vm.sh"; WORK="$2" ISO=/x.iso ANSWERS_PORT=1234; shift 2; "$@"' _ "$ROOT" "$T/vm" "$@"; }
vm_boot="bash <(wget -qO- https://raw.githubusercontent.com/ronaldo-kwan/dotfiles/main/bootstrap.sh) --yes"
t "test-vm: the website's command for what's on GitHub, with a test git identity" same \
  "$(vm website_command)" "DOTFILES_GIT_NAME=Dotfiles\\ Test DOTFILES_GIT_EMAIL=tester@dotfiles-test.invalid $vm_boot"
t "test-vm: the website's choices go in front, and your own git identity wins" same \
  "$(DOTFILES_CHOICES='terminal desktop' DOTFILES_GIT_NAME=A DOTFILES_GIT_EMAIL=a@b vm website_command)" \
  "DOTFILES_CHOICES=terminal\\ desktop DOTFILES_GIT_NAME=A DOTFILES_GIT_EMAIL=a@b $vm_boot"
xml_ok() { python3 -I -c 'import sys, xml.etree.ElementTree as E; E.fromstring(sys.stdin.read())' <<< "$1"; }
vm_install="$(vm domain_xml install)" vm_normal="$(vm domain_xml normal 1-2-3)"
t "test-vm: the machine's description is valid XML (install and normal)" bash -c "$(declare -f xml_ok); xml_ok \"\$1\" && xml_ok \"\$2\"" _ "$vm_install" "$vm_normal"
t "test-vm: the installer boots with autoinstall and the answers' address" \
  grep -qF "<cmdline>autoinstall ds=nocloud-net;s=http://10.0.2.2:1234/ ---" <<< "$vm_install"
t "test-vm: afterwards it boots the disk, keeping its ID" bash -c '[[ "$1" != *"<kernel>"* && "$1" == *"<uuid>1-2-3</uuid>"* ]]' _ "$vm_normal"
vm answers "$T/vm/answers"
t "test-vm: the answers are cloud-config with a hashed password" \
  bash -c 'head -1 "$1" | grep -qx "#cloud-config" && grep -q "password: '"'"'\$6\\$" "$1" && ! grep -q dotfiles\$ "$1"' _ "$T/vm/answers/user-data"
if python3 -c 'import yaml' 2>/dev/null; then
  t "test-vm: the answers are valid YAML, with what the test needs" python3 -I -c '
import sys, yaml
a = yaml.safe_load(open(sys.argv[1]))["autoinstall"]
assert a["identity"]["username"] == "tester" and a["shutdown"] == "poweroff", a
assert any("qemu-guest-agent" in c for c in a["late-commands"]) and len(a["late-commands"]) == 4, a["late-commands"]' "$T/vm/answers/user-data"
fi

# The download cache: the disk is formatted only when blank, and apt's folder goes on it.
mount_script="$(vm cache_mount_script)"
t "test-vm: the cache disk is formatted only when it's blank" grep -qx 'blkid /dev/vdb >/dev/null 2>&1 || mkfs.ext4 -q -L dotfiles-cache /dev/vdb' <<< "$mount_script"
t "test-vm: apt's download folder goes on the cache disk (owned as apt needs)" bash -c \
  'grep -q "mount --bind /mnt/dotfiles-cache/apt /var/cache/apt/archives" <<< "$1" && grep -q "install -d -o _apt -g root -m 700" <<< "$1"' _ "$mount_script"
t "test-vm: --no-cache is an option, not an unknown command" same \
  "$(bash "$ROOT/scripts/test-vm.sh" --no-cache frobnicate 2>&1; echo "rc=$?")" $'Unknown: frobnicate (test, create, open or delete; and --no-cache)\nrc=2'

echo "App table (install-apps.sh)"
t "every app: entry has its APP_PARTS" bash -c '
  for e in "${@:2}"; do c="${e%%|*}"; [[ "$c" != app:* ]] || [[ " $1 " == *" $c "* ]] || { echo "      missing APP_PARTS for $c"; exit 1; }; done' \
  _ "${!APP_PARTS[*]}" "${APPS[@]}"
t "every APP_PARTS entry is in APPS" bash -c '
  for c in $1; do printf "%s\n" "${@:2}" | grep -q "^$c|" || { echo "      $c is in APP_PARTS but not APPS"; exit 1; }; done' \
  _ "${!APP_PARTS[*]}" "${APPS[@]}"
t "every check and install function in APPS exists" bash -c '
  for e in "${@:2}"; do IFS="|" read -r _ _ check fn _ <<< "$e"
    for f in "$fn" $([[ "$check" == check_* ]] && echo "$check"); do
      grep -q "^$f() {" "$1" || { echo "      no function $f"; exit 1; }; done; done' \
  _ "$ROOT/bin/install-apps.sh" "${APPS[@]}"
t "APP_PACKAGES has each app's packages" bash -c '[[ " $* " == *" google-chrome-stable "* && " $* " == *" steam-launcher "* ]]' _ "${APP_PACKAGES[@]}"
t "every DCONF_FILES file is in setup/" bash -c 'for e in "${@:2}"; do [[ -f "$1/${e%%|*}" ]] || exit 1; done' _ "$SETUP" "${DCONF_FILES[@]}"
group_end; } > "$GROUPS_OUT/5" 2>&1 &

wait
for g in 1 2 3 4 5; do
  grep -v '^##counts ' "$GROUPS_OUT/$g"
  read -r _ gn gfails < <(grep '^##counts ' "$GROUPS_OUT/$g") || { echo "  ✘ group $g stopped before its end"; gn=0 gfails=1; }
  n=$((n + gn)) fails=$((fails + gfails))
done

echo
if (( fails )); then echo "✘ $fails of $n checks failed"; exit 1; fi
echo "✔ all $n checks passed"
