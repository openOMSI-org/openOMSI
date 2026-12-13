#!/bin/sh
set -eu
cd "$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
version=$1
since=${2:-}

newer() { [ "$1" != "$2" ] && [ "$(printf '%s\n%s\n' "$1" "$2" | sort -V | tail -1)" = "$1" ]; }

# The entries a release adds are the ones that came into the "Unreleased" section since the
# previous release; the sections of the versions below it are history and never count.
unreleased() {
  git show "$1:CHANGELOG.md" 2>/dev/null | awk '/^## Unreleased/ {f = 1; next} /^## / {f = 0} f'
}

added_since() {
  before=$(mktemp) after=$(mktemp)
  unreleased "$1" > "$before"
  unreleased "$2" > "$after"
  diff "$before" "$after" | grep '^>' | sed 's/^> //' | grep -v '^## ' || true
  rm -f "$before" "$after"
}

if [ -z "$since" ]; then
  changes=$(awk -v v="## $version" 'index($0, v) == 1 && (length($0) == length(v) || substr($0, length(v) + 1, 1) == " ") {f = 1; next} f && /^## / {exit} f {print}' CHANGELOG.md)
  if ! printf '%s' "$changes" | grep -q '[^[:space:]]'; then
    # A platform-only hotfix does not advance the baseline for full release notes.
    prev=$(git tag -l 'v*' --sort=-v:refname | grep -E '^v[0-9]+\.[0-9]+\.[0-9]+$' | grep -vx "v$version" | head -1)
    [ -n "$prev" ] && changes=$(added_since "$prev" HEAD)
  fi
else
  start= end=
  for entry in $(grep -n '^## [0-9]' CHANGELOG.md | sed 's/^\([0-9]*\):## \([0-9.]*\).*/\1:\2/'); do
    n=${entry%%:*} v=${entry#*:}
    if [ -z "$start" ] && ! newer "$v" "$version"; then start=$n; fi
    if [ -n "$start" ] && ! newer "$v" "$since"; then end=$n; break; fi
  done
  changes=
  if [ -n "$start" ] && [ "$start" != "$end" ]; then
    changes=$(if [ -n "$end" ]; then sed -n "${start},$((end - 1))p" CHANGELOG.md; else sed -n "${start},\$p" CHANGELOG.md; fi)
  fi
  if ! printf '%s' "$changes" | grep -q '[^[:space:]]' && git rev-parse -q --verify "v$since" >/dev/null && git rev-parse -q --verify "v$version" >/dev/null; then
    changes=$(added_since "v$since" "v$version")
  fi
fi
printf '%s' "$changes" | grep -q '[^[:space:]]' || changes="Small changes and fixes."

echo "**openOMSI $version**"
echo
if [ -z "$since" ]; then
  echo "> **Beta, for testing.** The launcher keeps players on the stable release; this build is for anyone who wants to try what comes next. Report what breaks in an issue, with the version. openOMSI needs an original OMSI 2 installation to run; it contains no game content."
else
  echo "> **Early release, expect bugs.** openOMSI needs an original OMSI 2 installation to run; it contains no game content."
  echo
  echo "Changes since $since:"
fi
echo
printf '%s\n' "$changes"
cat <<NOTES

### Downloads

| Platform | Download |
| --- | --- |
| Windows x64 | \`openOMSI-$version-windows-x64-setup.exe\` (installer) or \`openOMSI-$version-windows-x64.zip\` |
| Windows ARM64 | \`openOMSI-$version-windows-arm64-setup.exe\` (installer) or \`openOMSI-$version-windows-arm64.zip\` |
| macOS (Apple silicon) | \`openOMSI-$version-macos-arm64.dmg\` (disk image) or \`openOMSI-$version-macos-arm64.zip\` |
| macOS (Intel) | \`openOMSI-$version-macos-x64.dmg\` (disk image) or \`openOMSI-$version-macos-x64.zip\` |
| Linux x64 | \`openOMSI-$version-linux-x64.zip\` |
| Linux ARM64 | \`openOMSI-$version-linux-arm64.zip\` |
| Android (arm64, 8.0+) | \`openOMSI-$version-android-arm64.apk\` |
| Dedicated server, Linux | \`openOMSI-$version-server-linux-x64.zip\`, \`openOMSI-$version-server-linux-arm64.zip\` |
| Dedicated server, Windows | \`openOMSI-$version-server-windows-x64.zip\`, \`openOMSI-$version-server-windows-arm64.zip\` |

The SHA-256 of every file is in \`SHA256SUMS\`: \`sha256sum -c SHA256SUMS --ignore-missing\` checks the ones downloaded.
NOTES
