#!/bin/sh
# Build openOMSI for macOS (the Mac it runs on: Apple silicon or Intel) and pack it as
# dist/macos/openOMSI.app. The game binary is the bundle's executable; started with no
# arguments it opens the launcher window. Needs Rust (https://rustup.rs) and the Xcode
# Command Line Tools (xcode-select --install).
set -eu
cd "$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
export PATH="$HOME/.cargo/bin:$PATH"
[ "$(uname -s)" = Darwin ] || { echo "Run this script on macOS." >&2; exit 1; }
xcode-select -p >/dev/null 2>&1 || { echo "Run xcode-select --install, then run this script again." >&2; exit 1; }
command -v cargo >/dev/null 2>&1 || { echo "Install Rust from https://rustup.rs, then run this script again." >&2; exit 1; }
target="${OPENOMSI_TARGET:-$(rustc -vV | sed -n 's/^host: //p')}"
version="${OPENOMSI_VERSION:-$(sh scripts/version.sh 2>/dev/null || echo 0.0.0)}"
export OPENOMSI_VERSION="$version"
cargo build --locked --release --target "$target" -p omsi-app -p omsi-launcher-core
out=dist/macos
app="$out/openOMSI.app"
# (only the bundle is replaced: the folders beside it are the content folder with the mods)
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "target/$target/release/openomsi" "$app/Contents/MacOS/openomsi"
cp "target/$target/release/openomsi-launcher" "$app/Contents/MacOS/openomsi-launcher"
cp "assets/steam_redist/libsteam_api.dylib" "$app/Contents/MacOS/"
# the desktop launcher (launcher/, Tauri on WebKit), stamped with the release version (its
# About window and the Info.plist inside it said tauri.conf.json's)
TAURI_CONFIG="{\"version\":\"${version%%-*}\"}" cargo build --locked --release --target "$target" --manifest-path launcher/src-tauri/Cargo.toml
cp "launcher/src-tauri/target/$target/release/openomsi-launcher-app" "$app/Contents/MacOS/openomsi-launcher-app"
cp assets/icons/app/openomsi.icns "$app/Contents/Resources/openomsi.icns"
# (the bundle's version is numbers only: a test build's -pr<number> is left out there)
sed -e "s/@VERSION@/${version%%-*}/g" scripts/macos/Info.plist > "$app/Contents/Info.plist"
python3 scripts/stage-notices.py "$app/Contents/Resources/notices"
# Use the same local signing identity across rebuilds so Keychain can recognise
# the game and its launchers. Leave it unset for the usual ad hoc build.
identity=${OPENOMSI_MAC_SIGN_IDENTITY:--}
for helper in libsteam_api.dylib openomsi-launcher openomsi-launcher-app; do
    codesign --force --sign "$identity" "$app/Contents/MacOS/$helper"
done
codesign --force --sign "$identity" "$app"
codesign --verify --deep --strict "$app"
printf '\nopenOMSI %s built. Play: open "%s/%s"\n' "$version" "$PWD" "$app"
