#!/usr/bin/env bash
# Builds the depot into crates/omsi-cfg/src/builtin: make.sh <work folder of props.py, with its raw/tex>
set -euo pipefail
cd "$(dirname "$0")/../.."
work=$1
# (the scripts and CREDITS.txt there are written by hand)
out="crates/omsi-cfg/src/builtin/Sceneryobjects/openOMSI Depot"
rm -rf "$out"/{model,texture,sound,*.sco}
mkdir -p "$out/texture"
node tools/depot/textures.mjs "$work/raw/tex" "$out/texture" >/dev/null
cp "$work"/d_props*.jpg "$work/d_leaf.png" "$out/texture/"
python3 tools/depot/sounds.py "$out/sound"
python3 tools/depot/build.py "$work/props.json" "$out"
python3 tools/depot/map.py "$out/places.json"
rm "$out/places.json"
