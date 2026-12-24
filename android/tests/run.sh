#!/bin/sh
# The tests of the Android app's Java code that needs no Android: any JDK runs them.
set -eu
cd "$(dirname "$0")/.."
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
javac -d "$out" java/org/openomsi/game/FolderIds.java tests/FolderIdsTest.java
java -cp "$out" org.openomsi.game.FolderIdsTest
