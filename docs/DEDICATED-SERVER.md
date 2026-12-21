# openomsi-server and its launcher

`openomsi-server` is the dedicated server as a program of its own: no window, no sound, no
graphics, and only the C library to link. It simulates the world (traffic, timetable buses,
people) and hosts the players exactly as before; the game itself keeps hosting a LAN session
from its own menu.

`openomsi-server-launcher` starts it and keeps it running. Put both programs in the same
folder.

## With a window

Start `openomsi-server-launcher` (double-click on Windows, or `run-server.cmd`).

The first time, it asks in its terminal for:

- the folder of your original OMSI 2 (it asks again until the folder is a complete one);
- the map, from the ones installed there;
- the server's name, its UDP port, the port of its status page and the most players;
- the admin password (12 characters or more).

It writes them into `launcher.cfg` and `server.cfg` beside it. `--setup` asks again.

Then it opens the server's panel in your browser, served on this machine only
(`127.0.0.1`). The panel shows:

- whether the server runs, its version and its UDP port, with start, stop and restart;
- the map, the players (of the most), the session's time and its weather;
- the weather and the session's time to change, and the players connected;
- the settings (the OMSI 2 folder and the main keys of `server.cfg`) to change and save;
- the server's log, following the newest lines.

The panel reaches the running server through the server's own administration on its web port
(`admin_web = local`, the default), logged in with the admin password of `server.cfg`.
Without a password it can still start, stop and configure the server, but not change its
weather or time.

Keep the launcher's terminal open: closing it stops the launcher. `--port N` picks the panel's
port, `--no-browser` only prints its address.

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

The terminal mode never asks anything: the container in `docker/server` runs the launcher
this way, with the setup in `server.cfg` and the environment.

## The server alone

```text
openomsi-server <OMSI2 folder> <server.cfg> [--free-roam] [--ticks N]
```

`--free-roam` runs a relay with no world (for testing); `--ticks N` stops after N steps.

## Network traffic

The server passes each player's state (position, speed, doors, about 20 times a second) on
at the full rate only to the players within 2 km of that bus. Players farther away get it 4
times a second: the city map and the players list still follow it, and a bus coming closer
is back at the full rate with its next state. A game that says in its hello that it reads
them gets the states due to it packed in one datagram instead of one each; an older game (or
one started with `OMSI_NO_STATE_BATCH`) gets them one by one as before, so every game version
that can join can still join.

`OMSI_NET_STATS=<seconds>` has the server (or a game hosting a session) log what it sent and
received in that time, by kind of message. The relay's own measure, with 2 to 16 moving
drivers near one another and 5 km apart:

```
cargo test -p omsi-server --test native_process_relay -- --ignored --nocapture relay_traffic
```

With 16 drivers the server sent some 4,800 datagrams (about 196 KB) a second, whether they
drove side by side or 5 km apart. Now it sends about 500 a second side by side and 300 spread
out; with the 28 bytes of IP and UDP each datagram carries, side by side that is about a third
less on the wire.
