#!/usr/bin/env bash
# The release's version, from its tag (.github/workflows/release.yml; docs/releasing.md).
#
# This repository holds two release lines that never update each other (decided 24 December 2026): the Python
# Huragok's, tagged v0.7.x, and this one's, tagged **`rust-v`** and the workspace's version ([workspace.package] in
# Cargo.toml: every crate's, and what `huragok version` says), **0.8.0 and up**: a full release (rust-v0.8.0) or a
# pre-release (rust-v0.8.0-beta.1, -rc.1, -alpha.1); a -dev build is never released. Refused, before anything is built:
#
# - a tag that isn't `rust-v`: a plain v0.8.0 is the Python line's form, and every Python Huragok before 0.7.2 takes a
#   v0.8.x release as its own update (a beta with `beta` on; a full release that's GitHub's "Latest" with it off);
# - a version below 0.8.0: those numbers are the Python line's.
#
# Prints GitHub's step outputs:
#
#   version=0.8.0-beta.1
#   prerelease=true
#
# **Every beta is a GitHub pre-release** (the rule): a version with anything after its numbers is one, as the
# updater ranks it (updates::version), and hosts with `beta` off are never offered it.
#
#   tools/release-version.sh rust-v0.8.0-beta.1
#   tools/release-version.sh rust-v0.8.0-beta.1 0.8.0-beta.1    # a version given: for testing this script
set -euo pipefail

prefix="rust-v"
tag="${1:?usage: tools/release-version.sh <tag> (as rust-v0.8.0-beta.1)}"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

fail() {
  echo "::error::$1" >&2
  exit 1
}

if [ $# -ge 2 ]; then
  version="$2"
else
  version="$(cargo metadata --manifest-path "$root/Cargo.toml" --no-deps --format-version 1 --locked |
    python3 -c 'import json, sys; print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"] == "huragok"))')"
fi

if [[ ! "$version" =~ ^([0-9]+)\.([0-9]+)\.([0-9]+)(-(alpha|beta|rc)\.[0-9]+)?$ ]]; then
  fail "Cargo.toml's version is $version: a release is X.Y.Z or X.Y.Z-beta.N (-rc.N, -alpha.N), never a -dev build. Set [workspace.package] version first."
fi
major=$((10#${BASH_REMATCH[1]}))
minor=$((10#${BASH_REMATCH[2]}))
if [ "$major" -eq 0 ] && [ "$minor" -lt 8 ]; then
  fail "Cargo.toml's version is $version: this Huragok's releases are 0.8.0 and up. Below that the numbers are the Python version's (v0.7.x), and a release of them would be offered to Python Huragoks."
fi
case "$tag" in
  "$prefix"*) ;;
  v[0-9]*)
    fail "the tag $tag is the Python version's form: this Huragok's release is tagged $prefix$version. Every Python Huragok before 0.7.2 would take a release tagged v$version as its own update."
    ;;
  *)
    fail "the tag $tag isn't $prefix<version>: Huragok says it's $version, so its release's tag is $prefix$version."
    ;;
esac
if [ "$tag" != "$prefix$version" ]; then
  fail "the tag $tag isn't $prefix$version, Cargo.toml's version: Huragok says it's $version, so its release's tag is $prefix$version."
fi
if [[ "$version" == *-* ]]; then
  prerelease=true
else
  prerelease=false
fi
echo "version=$version"
echo "prerelease=$prerelease"
