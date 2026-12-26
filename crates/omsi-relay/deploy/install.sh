#!/bin/bash
# On the relay, as root, from the folder that holds omsi-relay and these files.
set -euo pipefail
cd "$(dirname "$0")"
command -v caddy >/dev/null || DEBIAN_FRONTEND=noninteractive apt-get -y -qq install caddy >/dev/null
install -m 644 90-relay.conf /etc/sysctl.d/
sysctl -q -p /etc/sysctl.d/90-relay.conf
for p in 27000 27100:27599; do for t in udp tcp; do ufw allow $p/$t >/dev/null; done; done
install -m 755 omsi-relay /usr/local/bin/omsi-relay.new
mv /usr/local/bin/omsi-relay.new /usr/local/bin/omsi-relay
install -m 644 omsi-relay.service /etc/systemd/system/
systemctl daemon-reload
systemctl enable -q omsi-relay
systemctl restart omsi-relay
install -m 644 Caddyfile /etc/caddy/Caddyfile
systemctl reload-or-restart caddy
