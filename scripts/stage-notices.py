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
    "crates/omsi-audio/data/hrtf-LICENSE.txt",
    "assets/fonts/Inter-LICENSE.txt",
    "apple/Resources/Fonts/Inter-LICENSE.txt",
    "launcher/ui/fonts/Inter-LICENSE.txt",
    "assets/icons/material/LICENSE.txt",
    "launcher/patches/glib/LICENSE",
    "launcher/patches/glib/COPYRIGHT",
    "launcher/ui/vendor/htm-LICENSE.txt"
]
parser = argparse.ArgumentParser()
parser.add_argument("destination", type=Path)
args = parser.parse_args()
args.destination.mkdir(parents=True, exist_ok=True)
shutil.copyfile(ROOT / "LICENSE", args.destination / "LICENSE")
notice = (ROOT / "NOTICE.md").read_bytes()
parts = [notice, b"\n\n## Included attribution and license texts\n"]
seen = {}
for name in FILES:
    if name in ("LICENSE", "NOTICE.md"):
        continue
    source = ROOT / name
    if not source.is_file():
        raise FileNotFoundError(f"Required attribution source is missing: {name}")
    data = source.read_bytes()
    if data in seen:
        parts.append(f"\n### {name}\nIdentical text: {seen[data]}\n".encode())
        continue
    seen[data] = name
    parts.extend([f"\n### {name}\n\n".encode(), data, b"\n"])
bundle = b"".join(parts)
target = args.destination / "NOTICE.md"
target.write_bytes(bundle)
