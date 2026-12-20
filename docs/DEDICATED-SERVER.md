# openomsi-server and its launcher

`openomsi-server` is the dedicated server as a program of its own: no window, no sound, no
graphics, and only the C library to link. It simulates the world (traffic, timetable buses,
people) and hosts the players exactly as before; the game itself keeps hosting a LAN session
from its own menu.

`openomsi-server-launcher` starts it and keeps it running. Put both programs in the same
folder.

## With a window

Start `openomsi-server-launcher` (double-click on Windows). It opens a page in your browser,
served on this machine only (`127.0.0.1`), where you:

1. choose the OMSI 2 folder and the `server.cfg` to use (written with its defaults when
   missing);
2. pick the map and change the main keys: name, message of the day, players, ports, AI
   traffic, timetable buses, passengers, the tunnel and the admin password (at least 12
   characters; it is never shown again);
3. start, stop and restart the server and read its output.

The launcher remembers the folders in `launcher.cfg` beside it. Keep its terminal open: closing
it stops the launcher. `--port N` picks the page's port, `--no-browser` only prints its
address.

## In a terminal, a service or Docker

```text
openomsi-server-launcher --cli --root /path/to/OMSI2 --config /path/to/server.cfg
```

The server's output goes to the terminal and to `server.log` beside `server.cfg`. A server
that crashes is started again after five seconds, at most `--max-restarts N` times an hour
(10 by default); `--no-restart` turns that off. A server that stops within 15 seconds of
starting three times in a row is not started again: the folder, the map or `server.cfg` needs
fixing. Without a screen (Linux with no display, a container) the launcher takes this mode
by itself. `OMSI_ROOT` and `OPENOMSI_SERVER_CFG` stand for `--root` and `--config`, and
`OPENOMSI_SERVER_BIN` for where `openomsi-server` is.

The container in `docker/server` runs the launcher this way.

## The server alone

```text
openomsi-server <OMSI2 folder> <server.cfg> [--free-roam] [--ticks N]
```

`--free-roam` runs a relay with no world (for testing); `--ticks N` stops after N steps.

## Network traffic

The server passes each player's state (position, speed, doors, about 20 times a second) on
at the full rate only to the players within 2 km of that bus. Players farther away get it 4
times a second: the city map and the players list still follow it, and a bus coming closer
is back at the full rate with its next state. The states themselves are unchanged, so every
game version that can join can still join.

`OMSI_NET_STATS=<seconds>` has the server (or a game hosting a session) log what it sent and
received in that time, by kind of message. The relay's own measure, with 2 to 16 moving
drivers near one another and 5 km apart:

```
cargo test -p omsi-server --test native_process_relay -- --ignored --nocapture relay_traffic
```

With 16 drivers it gave, before the relay by interest, some 4,800 datagrams (about 196 KB) a
second from the server whether they drove side by side or 5 km apart; spread out, about
1,000 (44 KB) a second now. Side by side it is still every state to everyone.
