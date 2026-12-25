#!/usr/bin/env bash
# A release's notes (.github/workflows/release.yml; docs/releasing.md), on standard output:
#
# 1. docs/changelog.md's section for the version (`## 0.8.0-beta.1`). A beta with no section of its own takes its
#    release's (`## 0.8.0`), said as a beta's. Links to the docs point at the tag's copies on GitHub (a release page
#    isn't in docs/, so a relative link there goes nowhere): the tag is `rust-v<version>`, as every release of this
#    Huragok's is (decided 24 December 2026; tools/release-version.sh).
# 2. That this is the Rust Huragok, whose releases share the page with the Python version's and never update into
#    them; which file is whose, and how to open an unsigned one the first time (D3).
#
#   tools/release-notes.sh 0.8.0-beta.1 > notes.md
#
# REPOSITORY (GitHub's GITHUB_REPOSITORY) names the repository the links point into.
set -euo pipefail

version="${1:?usage: tools/release-notes.sh <version> (as 0.8.0-beta.1)}"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
changelog="$root/docs/changelog.md"
repository="${REPOSITORY:-${GITHUB_REPOSITORY:-LittleGroove/Project-Reclaimer-Huragok}}"
tag="rust-v$version"
docs="https://github.com/$repository/blob/$tag/docs"

fail() {
  echo "::error::$1" >&2
  exit 1
}

[ -f "$changelog" ] || fail "there's no docs/changelog.md: a release's notes are its section there"

# The lines under `## <version>`, up to the next `## `, without blank lines at either end
section() {
  awk -v heading="## $1" '
    { line = $0; sub(/[ \t\r]+$/, "", line) }
    line == heading { found = 1; next }
    found && /^## / { exit }
    found { sub(/\r$/, ""); print }
  ' "$changelog" | sed -e '/./,$!d' | sed -e ':a' -e '/^\n*$/{$d;N;ba' -e '}'
}

notes="$(section "$version")"
release="${version%%-*}"
if [ -z "${notes//[[:space:]]/}" ] && [ "$release" != "$version" ]; then
  notes="$(section "$release")"
  if [ -n "${notes//[[:space:]]/}" ]; then
    notes="**A beta of $release** (a pre-release: only a Huragok with \`beta\` on is offered it). What $release brings so far:"$'\n\n'"$notes"
  fi
fi
if [ -z "${notes//[[:space:]]/}" ]; then
  fail "docs/changelog.md has no \"## $version\" section$([ "$release" != "$version" ] && echo " (nor \"## $release\")"): write what changed there first"
fi

# [text](guide.md) -> [text](https://github.com/<repository>/blob/rust-v<version>/docs/guide.md); anchors and addresses
# kept
printf '%s\n' "$notes" | sed -E "s|\]\(([^)#:/][^):]*)\)|]($docs/\1)|g"

cat <<EOF

---

**This is the Rust Huragok** (its releases are tagged \`rust-v\`, from 0.8.0). The Python Huragok's releases, tagged
\`v0.7.x\`, share this page: neither version is ever offered the other's. Moving from the Python version is done once,
by hand: [Moving over from the Python version]($docs/guide.md#moving-over-from-the-python-version).

**Which file is yours** (one per system; \`SHA256SUMS.txt\` holds each file's SHA-256):

| System | File |
|---|---|
| Windows (x64) | \`huragok-$version-windows-x64.exe\` |
| macOS (Apple Silicon, macOS 11 or later) | \`huragok-$version-macos-arm64.zip\` |
| Linux (x64) | \`huragok-$version-linux-x64.tar.gz\` |

**Huragok isn't signed**, so the first start asks you to trust it:

- **Windows:** SmartScreen says "Windows protected your PC". Click **More info**, then **Run anyway**.
- **macOS:** unzip it. On macOS 15 or later, open \`Huragok.app\` once (it's blocked), then click **Open Anyway** in
  **System Settings, Privacy & Security**. On macOS 14 or earlier, right-click \`Huragok.app\` and choose **Open**. Or, in
  Terminal: \`xattr -dr com.apple.quarantine Huragok.app\`
- **Linux:** \`tar -xzf huragok-$version-linux-x64.tar.gz\`, then \`./huragok\`.
EOF
