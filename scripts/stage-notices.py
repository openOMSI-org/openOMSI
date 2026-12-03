#!/usr/bin/env python3
"""Stage known project notices verbatim; not a complete dependency license bundle."""
import argparse
from pathlib import Path
import shutil

ROOT = Path(__file__).resolve().parents[1]
FILES = [
    "LICENSE",
    "NOTICE.md",
    "CONTRIBUTORS.md",
    "docs/optional-passengers/MAYCON-LICENSE.txt",
    "docs/NVIDIA_DLSS_THIRD_PARTY_NOTICES.txt",
    "crates/omsi-render/src/fsr1-LICENSE.txt",
    "crates/omsi-render-mx/src/fsr1-LICENSE.txt",
    "assets/fonts/Inter-LICENSE.txt",
    "apple/Resources/Fonts/Inter-LICENSE.txt",
    "launcher/ui/fonts/Inter-LICENSE.txt",
    "site/static/fonts/Inter-LICENSE.txt",
    "assets/icons/material/LICENSE.txt",
    "launcher/patches/glib/LICENSE",
    "launcher/patches/glib/COPYRIGHT",
    "launcher/ui/vendor/htm-LICENSE.txt"
]
parser = argparse.ArgumentParser()
parser.add_argument("destination", type=Path)
args = parser.parse_args()
args.destination.mkdir(parents=True, exist_ok=True)
for name in FILES:
    source = ROOT / name
    target = args.destination / (name if "/" not in name else name.replace("/", "__"))
    shutil.copyfile(source, target)
    if target.read_bytes() != source.read_bytes():
        raise RuntimeError(f"Notice mismatch: {name}")
