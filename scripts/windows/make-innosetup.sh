#!/bin/sh
# Build the optional Inno Setup Windows installer from a prepared dist/windows folder.
# Needs Inno Setup 6 (ISCC on PATH, or set ISCC to its full path). No binary assets are
# generated: the script and the icon it uses are both already in the repository.
set -eu
cd "$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)"
dist="${1:-dist/windows}"
out="${2:-out/openOMSI-setup.exe}"
version="${OPENOMSI_VERSION:-$(sh scripts/version.sh 2>/dev/null || echo 0.0.0)}"
[ -f "$dist/openomsi.exe" ] || { echo "No openomsi.exe in $dist; build the game first." >&2; exit 1; }

compiler="${ISCC:-}"
if [ -z "$compiler" ]; then
  for candidate in ISCC iscc; do
    if command -v "$candidate" >/dev/null 2>&1; then
      compiler=$candidate
      break
    fi
  done
fi
[ -n "$compiler" ] || { echo "Inno Setup compiler not found: install Inno Setup 6 or set ISCC." >&2; exit 1; }

# Inno Setup is a Windows program: it resolves the defines against its own script folder,
# so every path must be absolute before it is converted to a native Windows path.
native() {
  case $1 in
    /* | [A-Za-z]:[\\/]*) ;;
    *) set -- "$PWD/$1" ;;
  esac
  if command -v cygpath >/dev/null 2>&1; then cygpath -w "$1"; else printf '%s\n' "$1"; fi
}
mkdir -p "$(dirname "$out")"
base=${out##*/}
base=${base%.exe}
"$compiler" \
  "/DDistDir=$(native "$dist")" \
  "/DVersion=$version" \
  "/DOutputDir=$(native "$(dirname "$out")")" \
  "/DOutputName=$base" \
  "/DIconFile=$(native assets/icons/app/openomsi.ico)" \
  scripts/windows/installer.iss
