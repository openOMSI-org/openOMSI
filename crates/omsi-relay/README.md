# openOMSI's relay

For a host nobody can reach: no open port, and a router that cannot be punched through. The relay
lends it a public port and passes the players' datagrams on, over UDP all the way.

```
player ── UDP 27100-27599 ──┐
player ── TCP (mods) ───────┤ relay ── UDP/TCP 27000 ── host (opens the connection itself)
player ── https /s/<id>-<port>/ws ┘
```

* `src/server.rs`: the relay (`omsi-relay`). `src/agent.rs`: the host's side, used by the game
  (`omsi_net::tunnel::Tunnel::start_relay`) and by `relay-agent`, which puts a running dedicated
  server on the relay: `relay-agent relay.openomsi.net:27000 27015 27025`.
* **Old games join too.** The host posts the web address as it posts a tunnel's. A game that knows
  the relay reads the port from it and tries UDP first.
* **A restart is not noticed much.** A session's token comes from its id, its port and the relay's
  secret, so a host gets the same port back within a second, and its players go on.
* **Only the game.** A player's first datagram is a `HELLO|`, a TCP connection begins with
  `OMSIMODS/`, and of the web gateway only the pages a joining game reads are passed on.
* **A place is for who answers.** A new player's address gets a challenge (`RELAY|...`) and takes a
  place only once it has sent it back. The relay keeps nothing before that and the host hears of
  nobody, so greetings from forged addresses cannot fill a session.
* **No amplifier.** An address gets no larger answer than its question until it has proven, with a
  cookie, that it is there.
* **Limits** (`Config`): sessions and players per address, bytes a second per session, bytes a
  month. Past 90 % of the month no new session is taken and the host uses Cloudflare.
* **What it sees.** [For players](../../docs/RELAY.md). The game's datagrams pass unread. The log holds a session's number, port,
  length and size, no addresses.

## Install

Debian, as root, with a DNS record (not proxied: Cloudflare does not pass UDP) to the machine:

```
cargo build --release -p omsi-relay
cp target/release/omsi-relay crates/omsi-relay/deploy/   # on the machine: that folder
./install.sh
```

`curl localhost:8080/stats` tells the sessions, players and the month's bytes (in and out).
