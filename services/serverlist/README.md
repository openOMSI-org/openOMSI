# Public server list

A Cloudflare Worker with one Durable Object (the same shape as `../presence`) that lists the
openOMSI servers whose owners set `public_server = 1` in `server.cfg`. The launcher
(Multiplayer -> Servers -> Public servers) and the game ask it for the list.

```
POST /v1/register   {name, motd, map, max_players, version, protocol, web_port, address?, icon?}
                    -> {id, token, challenge, ttl, interval}
POST /v1/heartbeat  {id, token, players, map}      -> {verified, error?}     (every minute)
POST /v1/unlist     {id, token}                    -> 204
GET  /v1/servers    -> {servers: [{id, address, name, motd, map, players, max_players,
                                   version, protocol, has_icon, age}]}      (cached 15 s)
GET  /v1/servers/<id>/icon.png
```

## What keeps it honest

* **Reachable, and the server's own.** A registration gets a random challenge. The server
  puts it on its own `GET /status` (`list_challenge`); the first heartbeat makes the service
  fetch `<address>/status` and look for it, with the name. Only then is the server listed, and
  the page is read again every 30 minutes. The address is the server's tunnel
  (`https://….trycloudflare.com`, a plain https host name) or **the address the request came
  from** plus the `web_port` it names - nobody can list an address that is not theirs, and
  the service fetches nothing anybody else chose except the https host name of a tunnel (no
  redirects, 5 s, 64 KB). A server without a tunnel is read over a TCP socket
  (`cloudflare:sockets`), because `fetch()` answers 403 (error 1003) for a bare IP address;
  only public addresses and ports from 1024 up are connected to (5 s, 64 KB).
* **Alive.** A listing is forgotten 3 minutes after its last heartbeat; heartbeats faster than
  every 10 s are refused. Updating needs the token the registration returned (kept as a
  SHA-256 only). A server whose page could not be read nine times in a row (3 minutes) gets a
  400, after which the game asks every 10 minutes instead of every 20 s; its listing, never
  shown, is then kept 15 minutes.
* **One place an address.** A server that starts again registers again; its old listing stays in
  the list until the new one has shown its challenge. A registration that never shows it takes
  nothing away.
* **At most 200 in an answer**, which is all a launcher reads (`MAX_ENTRIES` in
  `crates/omsi-serverlist/src/client.rs`). Should more be listed, the first server of each
  network comes before the second of any.
* **Abuse.** At most 8 registrations an hour and 3 listings per source address (IPv6: per /64), 60
  listings per IPv6 /48, 2000 in all. Where one of these is reached, a listing that did not prove itself
  within 3 minutes gives its place to the new one. A `POST` with an `Origin` header, which only a
  browser sends, is refused. Limits:
  bodies of 32 KB, an icon of 16 KB and 64x64 at most, names of 48 characters and messages of
  120 without hidden characters, addresses or invitations; `BLOCKED_TERMS` (a Worker variable,
  comma separated) adds the operator's own words.
* **Privacy.** Nothing about players is sent or kept: only the server's name, message, map,
  player count, version and address. The sender's address and its /48 are kept as hashes for the limits
  and in the listing only as the server's address when it has no tunnel. The listings are
  kept in the Durable Object's storage (Cloudflare may evict the object from memory between
  requests, and its memory goes with it) and deleted with the listing: on unlist, or 3 minutes after
  the last heartbeat (15 for a server that could not be reached).
* **The service is not the only check.** The server's name, message and icon pass the game's
  moderation (`crates/omsi-serverlist`) before it registers, and every launcher and game checks
  each listing again before showing it (a flagged text is covered, an icon is shown only if the
  client cleared it itself). A custom icon is therefore only uploaded when the server's image
  check cleared it, and shown only when the viewer's check does.

## Deploy

As `../presence`: `.github/workflows/services.yml` deploys it from `main`, or `npx wrangler deploy`
in this folder (at `https://servers.openomsi.org`). That address is `DEFAULT_SERVICE` in
`crates/omsi-serverlist/src/lib.rs`; a server can name another with `public_list_url`.
`node --test` tries the rules (Node 22.15 or later; `runtime.mjs` stands in for Cloudflare's runtime).

Open point: the free plan's 100 000 requests a day (a server's heartbeat is one request a
minute, so about 60 servers around the clock leave room for the launchers' reads, which the
15 s edge cache keeps small).
