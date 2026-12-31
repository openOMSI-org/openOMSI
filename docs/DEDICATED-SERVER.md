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
and its console's commands typed there ([The console](#the-console)). The server's own web panel is the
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

### Start scripts, services and containers from before

The server was the game itself once: `openomsi --root <folder> --server <server.cfg>`. That
command still works in the server's package and in the container: `openomsi` there starts
`openomsi-server-launcher --cli`, which takes `--server` for `--config`, and `--server-map <map>`
(this map instead of `server.cfg`'s) and `--list-maps` as before. Unpack the new package over the old
one, so that `openomsi` is replaced too: the old one left there would go on running the old
version. The game's own package has no server in it; its `openomsi --server` starts one that lies beside
it and else says where to get it. New scripts should start the launcher.

`--cli` never asks anything, and neither does a machine with no screen (Linux with no
display, a container): the container in `docker/server` runs the launcher this way, with the
setup in `server.cfg` and the environment.

## The openOMSI Server app

`openomsi-server-app` (or `run-server.cmd`) opens the server's whole panel in a window of its
own, as the desktop launcher does for the game. Put it beside the launcher: it starts
`openomsi-server-launcher --app`, which serves the panel on this machine only (`127.0.0.1`)
and keeps the server. The panel is in English and
Portuguese (chosen by the system's language, and at its top), works with the keyboard alone and
with a screen reader, and has six pages:

- **Server**: what is still missing before the first start (the OMSI 2 folder, the map, the admin
  password), each with a button that goes there; start, restart and stop; the join code and the
  address to hand to the players; the map, the players, the session's time and weather, and
  whether the machine keeps up; the weather and the time to change now.
- **Players**: who is connected, with a search, their bus, line and time on the server. *Open* on
  one gives a message only they read, repair, refuel, wash, freeing a stuck bus, silencing their
  voice, kick, and a ban until the restart, for 1, 7 or 30 days or for good, on this server or on
  every one of yours. Below, the bans, each with unban, and what the admins did, with what came
  of it.
- **Mods**: the buses players brought that the server lacks, with their author, size and who
  drives them. Nobody else gets one before you approve it; a refused one is deleted. The tab
  counts those that wait. Only with [`mod_sharing = 1`](SERVER.md#passing-mods-on).
- **Chat**: what the players write (the last 300 lines, kept in memory only) and a line to write
  to all of them. A name opens that player. The tab counts the lines not read yet.
- **Settings**: every key of `server.cfg`, by topic, each with what it does and when it counts. A
  search finds one by any word of it, in both languages; the rarely needed ones are hidden until
  *Show the advanced ones*. A value the server would not take is said beside its field and not
  saved. Saving puts what can change into the running server at once; for the rest the panel names
  what is waiting and offers to build the world again (the players stay connected) or to restart
  the server.
- **Console**: the server's output and a line for its commands.

The panel reaches the running server through the server's own administration on its web port
(`admin_web = local`, the default), logged in with the admin password of `server.cfg`.
Without a password it can still start, stop and configure the server, but not change its
weather or time, nor moderate. Closing the window stops the server.

`openomsi-server-launcher --web` serves the same panel and opens it in the browser instead,
beside its terminal (`--port N` picks its port, `--no-browser` only prints its address). The address holds a key that
is new at every start: the panel opens only with the whole address. On a computer you share, use
`--no-browser` and open the address yourself: a browser started with it shows it in the list of processes.

## The console

The same commands work in the terminal and on the panel's Console page. `help` lists them by
topic and `help <word>` those that have to do with that word. For the settings:

| Command | What it does |
|---|---|
| `settings [word]` | The settings with their values, or those that have to do with the word (`settings weather`). Passwords only say whether they are set. |
| `get <key>` | One setting: its value, what it is for and what it may be. |
| `set <key> <value>` | Writes it into `server.cfg`, with the comments left as they are, and puts it into the running server when that can be done at once. |
| `reload` | Reads a `server.cfg` changed by hand. What can change does, and the keys still waiting for a restart are named. |
| `restart` | Builds the world again from `server.cfg`, in the background: the players stay connected and drive on, and the new world comes when it is ready. |
| `restart server` | Stops the whole server and starts it anew: for the name, the map, the ports and the like. Only under the launcher. |
| `update` | Says whether a newer version is out. |
| `update install` | Fetches the newer version, checks it and starts the server again with it ([Updating](#updating)). Only under the launcher. |
| `update back` | Starts the server again as the version before the last update; once more returns to the newer one. Only under the launcher. |
| `update download` | Only fetches and checks it, without installing. |

## Updating

The server never updates by itself: an owner types `update install`, in the terminal or on the
Console page. The server downloads the release's package for its system, checks it against the
release's signed manifest, says goodbye to the players and ends. The launcher checks the package
again, puts its files in place and starts the new server. The players have to rejoin, and need a
game of a version that fits the new server.

- `server.cfg`, `launcher.cfg`, the OMSI 2 folder, the mods and the logs are not touched.
- It is the whole update or none of it: when a file cannot be replaced, the ones before it go back.
- When the new version ends with an error within its first two minutes, the launcher returns to the
  one before by itself and says so in the log.
- The replaced files are kept in `.headless-updates` beside the server, for `update back`. Only the
  last version is kept.
- The launcher's own new version counts from its next start.
- A server run without the launcher, or by a service of its own, is updated by hand: `update
  download`, stop it, and unpack the package over it.
- Versions before the one that brought these commands cannot do it: put that one in place by hand.

## Stopping and the log

*Stop*, *Restart* and closing the window ask the server to stop, so that it says goodbye to the
players and ends its files; one that has not done so after six seconds is ended. `server.log` is
begun anew at every start and past `log_max_mb`; `log_keep` older ones stay as `server.1.log` (the
newest), `server.2.log` and so on.

Two keys of older `server.cfg` files do nothing here: `radius` (this server loads the
map around the players by itself) and `ai_max_parked` (it makes no parked cars).

## How much of the map has traffic

With traffic or passengers on, the server reads the map round the players as they drive and
keeps what it has read: the vehicles' routes run over it, so it does not take tiles away again. It
stops at 512 tiles of 300 m. A player who drives on into a part that was never read finds no
traffic and nobody at the stops there, and the server says so once a minute, in the
terminal, the log and the panel's *Console* page. `restart` there builds the world again around the
players, who stay connected. Without traffic there is no such limit.

## The server alone

```text
openomsi-server <OMSI2 folder> <server.cfg> [--server-map MAP] [--free-roam] [--ticks N]
```

`--free-roam` runs a relay with no world (for testing); `--ticks N` stops after N steps.

## Network traffic

The server passes each player's state (position, speed, doors, about 20 times a second) on
at the full rate only to the players within 2 km of that bus. Players farther away get it 4
times a second: the city map and the players list still follow it, and a bus coming closer
is back at the full rate with its next state. Sounds and script variables (door positions,
display texts) go only to the players within 650 m.

What the players send goes on as it arrives, also while the server waits for its next step, not
once per step. A game that says in its hello that it reads them gets all that is due to it packed
in one datagram; an older game (or one started with `OMSI_NO_STATE_BATCH`) gets each datagram on
its own, so every game version that can join can still join.

Passing things on between two steps works on Linux and macOS. A server on Windows still does it at
its steps, 60 a second.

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
