#!/bin/sh
set -eu
cd "$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)"
dist="${1:-dist/windows}"
out="${2:-out/openOMSI-setup.exe}"
version="${OPENOMSI_VERSION:-$(sh scripts/version.sh 2>/dev/null || echo 0.0.0)}"
mkdir -p "$(dirname "$out")"
list="${out%.exe}-uninstall.nsh"
for f in "$dist"/*; do
  [ -f "$f" ] && printf 'Delete "$INSTDIR\\%s"\n' "${f##*/}"
done > "$list"
include="$(cd "$(dirname "$list")" && pwd)/$(basename "$list")"
command -v cygpath >/dev/null && include=$(cygpath -w "$include")
# WEBVIEW2_SETUP=<MicrosoftEdgeWebview2Setup.exe>: Microsoft's Evergreen Bootstrapper goes
# into the installer, which runs it where Windows has no WebView2 runtime
set --
if [ -n "${WEBVIEW2_SETUP:-}" ]; then
  wv2="$WEBVIEW2_SETUP"
  command -v cygpath >/dev/null && wv2=$(cygpath -w "$wv2")
  set -- "-DWEBVIEW2_BOOTSTRAPPER=$wv2"
fi
# NSIS_COMPRESSOR=bzip2: four times faster than lzma, for an installer 70 % larger
[ -z "${NSIS_COMPRESSOR:-}" ] || set -- "$@" "-DCOMPRESSOR=$NSIS_COMPRESSOR"
makensis -V2 -NOCD -DDIST="$dist" -DOUT="$out" -DVERSION="$version" -DUNINSTALL_LIST="$include" "$@" scripts/windows/installer.nsi
rm -f "$list"
