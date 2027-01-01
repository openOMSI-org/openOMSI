#!/bin/sh
# Build the dedicated server (Linux, or any Unix) into dist/server - or into the folder
# given as the first argument: openomsi-server and openomsi-server-launcher, with start.sh
# (the terminal) and run-server.sh (a window in the browser, or the terminal with no screen).
# server.cfg is written with its defaults on the first start.
set -eu
repo="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
cd "$repo"
dest="${1:-$repo/dist/server}"
export PATH="$HOME/.cargo/bin:$PATH"
command -v cargo >/dev/null || { echo "Install Rust (https://rustup.rs) first." >&2; exit 1; }
export OPENOMSI_VERSION="${OPENOMSI_VERSION:-$(sh scripts/version.sh 2>/dev/null || echo 0.0.0)}"
cargo build --locked --release -p omsi-server --bin openomsi-server --bin openomsi-server-launcher
mkdir -p "$dest"
cp target/release/openomsi-server target/release/openomsi-server-launcher "$dest/"
strip -S "$dest/openomsi-server" "$dest/openomsi-server-launcher"
cp scripts/server/start.sh "$dest/start.sh"
cp scripts/server/run-server.sh "$dest/run-server.sh"
# (`openomsi --server`, for start scripts from before)
cp scripts/server/openomsi "$dest/openomsi"
cp docs/DEDICATED-SERVER.md "$dest/README.md"
cp docs/SERVER.md "$dest/SERVER.md"
chmod +x "$dest/openomsi" "$dest/start.sh" "$dest/run-server.sh" "$dest/openomsi-server" "$dest/openomsi-server-launcher"
touch "$dest/.openomsi-content"
echo "openOMSI server $OPENOMSI_VERSION in $dest. Start it: $dest/run-server.sh (a window), or $dest/start.sh /path/to/OMSI2"
