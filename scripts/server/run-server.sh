#!/bin/sh
# The openOMSI dedicated server with a window in the browser (on a desktop), or in this
# terminal where there is no screen: openomsi-server-launcher. See README.md.
here="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
exec "$here/openomsi-server-launcher" "$@"
