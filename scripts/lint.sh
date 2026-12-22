#!/usr/bin/env bash
# Looks for mistakes in the scripts without running them: syntax (bash -n, sh -n),
# the linter shellcheck (every level, with .shellcheckrc), pyflakes for the Python, and
# node --check and ESLint (eslint.config.mjs) for the website's scripts, and for em dashes
# and semicolons in the project's writing, which doesn't use them. Changes nothing but node_modules/, where npm puts ESLint
# the first time (from package-lock.json).
# When cargo is installed, also rustfmt and clippy for the Rust app (crates/). Without it
# they're skipped, and GitHub's rust job runs them.
# Run by GitHub's checks (.github/workflows/check.yml) on Ubuntu 26.04, so the same
# versions as here, or by hand:
#   sudo apt install shellcheck pyflakes3 nodejs npm
#   sudo apt install cargo rustc rustfmt rust-clippy libgtk-4-dev libadwaita-1-dev libvte-2.91-gtk4-dev   (Rust)
#   bash scripts/lint.sh

set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.." || exit 1

missing=()
for tool in shellcheck pyflakes3 node npm; do command -v "$tool" >/dev/null || missing+=("$tool"); done
if (( ${#missing[@]} )); then
  echo "Missing: ${missing[*]}. Install them with: sudo apt install shellcheck pyflakes3 nodejs npm"
  exit 1
fi

bash_files=(bootstrap.sh dot scripts/*.sh .githooks/pre-commit .githooks/pre-push .githooks/commit-msg home/bash/.bashrc
            packaging/dot.bash-completion)
sh_files=(system/etc/cron.*/*)
rc=0
step() {   # step "what" command...: run one check, and say how it went
  if "${@:2}"; then printf '✔ %s\n' "$1"; else printf '✘ %s\n' "$1"; rc=1; fi
}
syntax() {
  local f ok=0
  for f in "${bash_files[@]}"; do bash -n "$f" || ok=1; done
  for f in "${sh_files[@]}"; do sh -n "$f" || ok=1; done
  return "$ok"
}
node_check() {   # every site script, saved or not yet committed
  local f ok=0
  while IFS= read -r f; do [[ ! -e "$f" ]] || node --check "$f" || ok=1; done \
    < <(git ls-files --cached --others --exclude-standard 'site/*.js')
  return "$ok"
}
eslint() {
  # The exact versions in package-lock.json. --ignore-scripts: packages run nothing on install.
  if [[ ! -x node_modules/.bin/eslint ]] || [[ package-lock.json -nt node_modules/.package-lock.json ]]; then
    npm ci --ignore-scripts --no-audit --no-fund --loglevel=error || return 1
  fi
  node_modules/.bin/eslint site
}

no_em_dashes() {   # in our own text, saved or not yet committed: not what dot push saves (setup/), nor others' licences
  local rc=0
  git grep -nI --untracked -e $'\xe2\x80\x94' -e '&mdash;' -- . ':!setup' ':!licenses' ':!package-lock.json' ':!scripts/lint.sh' || rc=$?
  (( rc == 1 ))   # none found (0: some, more: git couldn't look)
}

step "syntax (bash -n, sh -n)" syntax
step "no em dashes" no_em_dashes
step "no semicolons in the writing" python3 scripts/no-semicolons.py
# One shellcheck per file, all at once (it uses one core): quicker than one shellcheck for
# them all.
shellcheck_all() {
  printf '%s\0' "${bash_files[@]}" "${sh_files[@]}" | xargs -0 -n 1 -P "$(nproc)" shellcheck -x -S style
}
step "shellcheck $(shellcheck --version | sed -n 's/^version: //p')" shellcheck_all
step "pyflakes (scripts/*.py)" pyflakes3 scripts/*.py
step "node --check (site/**/*.js)" node_check
step "ESLint (site/**/*.js)" eslint
if command -v cargo >/dev/null; then
  step "rustfmt (crates/)" cargo fmt --all --check
  step "clippy (crates/)" cargo clippy --workspace --all-targets --locked --quiet -- -D warnings
else
  echo "– rustfmt and clippy skipped: cargo isn't installed"
fi
exit "$rc"
