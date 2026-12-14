#!/usr/bin/env python3
"""The signed manifest of a release (see crates/omsi-platform/src/updater/signed.rs).

    make-manifest.py <version> <folder of the release files> > openOMSI-<version>-manifest.json

Every file of the folder with its size and SHA-256; for a .zip also the SHA-256 of every
file in it, as the updater unpacks it: folders, links, macOS' __MACOSX folder and ._ files
and names that would leave the folder are left out, as the updater leaves them out. The
output is written once and signed as it is (release.yml): its bytes are what the signature
covers, so it is never reformatted after signing.
"""
import hashlib
import json
import os
import stat
import sys
import zipfile


def sha256_of(read, size=1 << 20):
    h = hashlib.sha256()
    while True:
        b = read(size)
        if not b:
            return h.hexdigest()
        h.update(b)


def archive_files(path):
    files = {}
    with zipfile.ZipFile(path) as z:
        for info in z.infolist():
            name = info.filename.replace("\\", "/")
            if info.is_dir() or name.endswith("/"):
                continue
            if stat.S_ISLNK(info.external_attr >> 16):
                continue
            parts = [p for p in name.split("/") if p not in ("", ".")]
            if not parts or name.startswith("/") or ".." in parts or ":" in parts[0]:
                continue
            if parts[0] == "__MACOSX" or parts[-1].startswith("._"):
                continue
            rel = "/".join(parts)
            with z.open(info) as f:
                files[rel] = sha256_of(f.read)
    return files


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    version, folder = sys.argv[1], sys.argv[2]
    assets = {}
    for name in sorted(os.listdir(folder)):
        path = os.path.join(folder, name)
        if not os.path.isfile(path) or name.startswith("openOMSI-" + version + "-manifest"):
            continue
        with open(path, "rb") as f:
            entry = {"size": os.path.getsize(path), "sha256": sha256_of(f.read)}
        if name.lower().endswith(".zip"):
            entry["files"] = archive_files(path)
        assets[name] = entry
    if not assets:
        sys.exit("no release files in " + folder)
    manifest = {"format": 1, "version": version, "assets": assets}
    sys.stdout.write(json.dumps(manifest, indent=1, sort_keys=True) + "\n")


main()
