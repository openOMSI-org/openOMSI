#!/bin/sh
# Start the openOMSI dedicated server in this terminal: ./start.sh /path/to/OMSI2 [server.cfg]
# (the OMSI 2 folder: a complete original installation, as the players have it). The
# launcher's terminal mode runs openomsi-server, writes server.log beside server.cfg and
# starts the server again after a crash.
set -eu
here="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
[ $# -ge 1 ] || { echo "usage: $0 /path/to/OMSI2 [server.cfg]" >&2; exit 1; }
exec "$here/openomsi-server-launcher" --cli --root "$1" --config "${2:-$here/server.cfg}"
