#!/bin/sh
# Print the version of the checked-out commit: MAJOR.MINOR.PATCH.
#   MAJOR.MINOR  the VERSION file (edited by hand)
#   PATCH        the release tagged on this commit, or one more than the last release
#                v<MAJOR.MINOR>.* (0 when there is none yet)
# See docs/VERSIONING.md. Needs the tags (CI: fetch-depth: 0).
set -eu
cd "$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
base=$(tr -d ' \r\n' < VERSION)
last() { git tag -l "$@" "v$base.*" 2>/dev/null | sed "s/^v$base\.//" | grep -E '^[0-9]+$' | sort -n | tail -1; }
if [ "${1:-}" = --android-hotfix ]; then
  patch=$(last)
  [ -n "$patch" ] || { echo "An Android hotfix needs a base release tag." >&2; exit 1; }
  release="$base.$patch"
  revision=$(git tag -l "v$release.*" | sed "s/^v$release\.//" | grep -E '^[1-9][0-9]*$' | sort -n | tail -1)
  previous="v$release"
  [ -z "$revision" ] || previous="$previous.$revision"
  if [ "$(git rev-parse "$previous^{commit}")" = "$(git rev-parse HEAD)" ] && [ -n "$revision" ]; then
    # Reuse an existing tag if publication is retried on the same commit.
    echo "$release.$revision"
    exit 0
  fi
  if ! git merge-base --is-ancestor "$previous" HEAD || [ "$(git rev-parse "$previous^{commit}")" = "$(git rev-parse HEAD)" ]; then
    echo "An Android hotfix must follow $previous on main." >&2
    exit 1
  fi
  echo "$release.$((${revision:-0} + 1))"
  exit 0
fi
n=$(last --points-at HEAD)
if [ -z "$n" ]; then
  n=$(last)
  if [ -n "$n" ]; then n=$((n + 1)); else n=0; fi
  # Skip the reserved patch number; never rename an already tagged release.
  if [ "$n" -eq 67 ]; then n=68; fi
fi
echo "$base.$n"
