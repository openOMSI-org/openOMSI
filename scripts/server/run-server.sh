#!/bin/sh
# The openOMSI dedicated server in this terminal (its console and commands), or with its
# panel in the browser with --web: openomsi-server-launcher. See README.md.
here="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
exec "$here/openomsi-server-launcher" "$@"
