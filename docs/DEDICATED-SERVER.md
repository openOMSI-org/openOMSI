# openomsi-server and its launcher

`openomsi-server` is the dedicated server as a program of its own: no window, no sound, no
graphics, and only the C library to link. It simulates the world (traffic, timetable buses,
people) and hosts the players exactly as before; the game itself keeps hosting a LAN session
from its own menu.

`openomsi-server-launcher` starts it and keeps it running. Put both programs in the same
folder. The server is made to run in a terminal; the openOMSI Server app
(`openomsi-server-app`, on Windows) is the other way to run it, with its whole panel in a
window.

## In the terminal (the default)

Start `openomsi-server-launcher` (double-click on Windows, or `start.cmd`/`start.sh` with the
folder and `server.cfg`). With a screen, the first time it asks in its terminal for:

- the folder of your original OMSI 2 (it asks again until the folder is a complete one);
- the map, from the ones installed there;
- the server's name, its UDP port, the port of its status page and the most players;
- the admin password (12 characters or more).

It writes them into `launcher.cfg` and `server.cfg` beside it. `--setup` asks again. Then
the server runs in that terminal: its output there and in `server.log` beside `server.cfg`,
and its console's commands typed there (`help` lists them). The server's own web panel is the
panel of this mode: `http://127.0.0.1:<web_port>/admin/` with the admin password (the server
says the address when it starts; `admin_web` in `server.cfg` decides who reaches it).

A server that crashes is started again after five seconds, at most `--max-restarts N` times
an hour (10 by default); `--no-restart` turns that off. A server that stops within 15 seconds
of starting three times in a row is not started again: the folder, the map or `server.cfg`
needs fixing. `OMSI_ROOT` and `OPENOMSI_SERVER_CFG` stand for `--root` and `--config`, and
`OPENOMSI_SERVER_BIN` for where `openomsi-server` is.

```text
openomsi-server-launcher --cli --root /path/to/OMSI2 --config /path/to/server.cfg
```

`--cli` never asks anything, and neither does a machine with no screen (Linux with no
display, a container): the container in `docker/server` runs the launcher this way, with the
setup in `server.cfg` and the environment.

## The openOMSI Server app

`openomsi-server-app` (or `run-server.cmd`) opens the server's whole panel in a window of its
own, as the desktop launcher does for the game. Put it beside the launcher: it starts
`openomsi-server-launcher --app`, which serves the panel on this machine only (`127.0.0.1`)
and keeps the server. The panel shows:

- whether the server runs, its version and its UDP port, with start, stop and restart;
- the map, the players (of the most), the session's time and its weather;
- the weather and the session's time to change, and a message to every player;
- the players connected, each with kick and ban (the reason is asked, and shown to the
  player), and the bans, each with unban;
- the settings (the OMSI 2 folder and the main keys of `server.cfg`) to change and save;
- the server's log, following the newest lines.

The panel reaches the running server through the server's own administration on its web port
(`admin_web = local`, the default), logged in with the admin password of `server.cfg`.
Without a password it can still start, stop and configure the server, but not change its
weather or time, nor moderate. Closing the window stops the server.

`openomsi-server-launcher --web` serves the same panel and opens it in the browser instead,
beside its terminal (`--port N` picks its port, `--no-browser` only prints its address).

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
