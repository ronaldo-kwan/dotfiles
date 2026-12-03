#!/usr/bin/env bash
# Pins the dot app's .deb from a release (made by .github/workflows/release.yml when a v3.*
# tag is pushed): downloads the .deb and its .sha256 from GitHub, checks that they match and
# that GitHub's build provenance says the release workflow made it from this repo, then writes
# dist/app.pin. bootstrap.sh reads that pin, downloads the same .deb, and installs it only if
# its checksum is the pinned one. Then commit and push the pin (docs/maintenance.md, Releases).
#   bash scripts/pin-release.sh v3.0.0
# Needs gh, signed in (gh auth login).

set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

tag="${1:-}"
[[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "usage: bash scripts/pin-release.sh <tag, like v3.0.0>" >&2; exit 2; }
repo="${PIN_REPO:-ronaldo-kwan/dotfiles}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

echo "Downloading the .deb from $repo's release $tag"
gh release download "$tag" --repo "$repo" --pattern 'dotfiles_*_amd64.deb*' --dir "$tmp"
debs=("$tmp"/dotfiles_*_amd64.deb)
[[ ${#debs[@]} == 1 && -f "${debs[0]}" ]] || { echo "the release $tag has no single dotfiles_*_amd64.deb" >&2; exit 1; }
deb="${debs[0]##*/}"

want="$(cut -d' ' -f1 "$tmp/$deb.sha256")"
got="$(sha256sum "$tmp/$deb" | cut -d' ' -f1)"
[[ "$want" =~ ^[0-9a-f]{64}$ && "$want" == "$got" ]] || { echo "$deb doesn't match the release's $deb.sha256: not pinned" >&2; exit 1; }
echo "✔ checksum matches the release's"

# Made by the release workflow from this repo, on GitHub (not uploaded by hand).
gh attestation verify "$tmp/$deb" --repo "$repo" >/dev/null \
  || { echo "$deb has no build provenance from $repo's release workflow: not pinned" >&2; exit 1; }
echo "✔ built by $repo's release workflow (gh attestation verify)"

mkdir -p dist
cat > dist/app.pin <<EOF
# The dot app that bootstrap.sh installs on a new computer: this release's .deb, used only if
# its SHA-256 is this one. Written by scripts/pin-release.sh (docs/maintenance.md, Releases).
tag=$tag
url=https://github.com/$repo/releases/download/$tag/$deb
sha256=$got
EOF
echo "✔ pinned in dist/app.pin: $deb"
echo "Commit and push it: git add dist/app.pin && git commit -m \"Pin the dot app $tag\" && git push"
