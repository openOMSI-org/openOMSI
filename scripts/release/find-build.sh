#!/bin/sh
# Print the id of the six-hourly run that built this commit of main as <version>, waiting
# while it still runs. Prints nothing when the commit has to be built.
#   find-build.sh <version>
# Needs GITHUB_REPOSITORY, GH_TOKEN (actions: read) and the history (CI: fetch-depth: 0).
set -eu
api="repos/$GITHUB_REPOSITORY/actions"
gh api "$api/workflows/release.yml/runs?branch=main&event=schedule&per_page=30" \
  --jq '.workflow_runs[] | "\(.id) \(.head_sha)"' |
while read -r id sha; do
  [ "$id" != "${GITHUB_RUN_ID:-}" ] || continue
  git merge-base --is-ancestor "$sha" HEAD 2>/dev/null || continue
  # (commits since that only touch what no package holds start no build of their own)
  git diff --quiet "$sha" HEAD -- . ':!CHANGELOG.md' ':!docs/*.md' ':!services' ':!.github/ISSUE_TEMPLATE' || exit 0
  git diff --quiet "$sha" HEAD -- docs/SERVER.md || exit 0
  while state=$(gh api "$api/runs/$id" --jq '"\(.status) \(.conclusion)"') && [ "${state% *}" != completed ]; do
    echo "Waiting for the build of $sha (run $id, ${state% *})" >&2
    sleep 30
  done
  [ "$state" = "completed success" ] || exit 0
  # (a run that found the commit built already has no files, and a release tagged since a
  # build gives this commit a later version)
  files=$(gh api "$api/runs/$id/artifacts?per_page=100" --jq '.artifacts[] | select(.expired | not) | .name')
  for name in "version-$1" windows-x64 windows-arm64 macos-x64 macos-arm64 linux-x64 linux-arm64 android; do
    printf '%s\n' "$files" | grep -qxF "$name" || continue 2
  done
  echo "$id"
  exit 0
done
