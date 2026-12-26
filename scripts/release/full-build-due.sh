#!/bin/sh
# Print "true" when no other run on main built every platform in the last six hours, or still does.
# A failed one does not count: the push that repairs a platform has to build it.
# Needs GITHUB_REPOSITORY and GH_TOKEN (actions: read).
set -eu
api="repos/$GITHUB_REPOSITORY/actions"
since=$(date -u -d '6 hours ago' +%Y-%m-%dT%H:%M:%SZ)
runs=$(gh api "$api/workflows/release.yml/runs?branch=main&created=%3E%3D$since&per_page=100" \
  --jq '.workflow_runs[] | select((.event == "push" or .event == "schedule") and (.conclusion // "success") == "success") | .id')
for id in $runs; do
  [ "$id" != "${GITHUB_RUN_ID:-}" ] || continue
  # (only such a build notes its version)
  names=$(gh api "$api/runs/$id/artifacts?per_page=100" --jq '.artifacts[].name')
  case "$names" in *version-*) exit 0 ;; esac
done
echo true
