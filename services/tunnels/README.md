# Backup tunnels

A hosting game opens a free Cloudflare quick tunnel (`https://….trycloudflare.com`). Cloudflare
gives no guarantee for those, and on 15 December 2026 their addresses stopped resolving for
hours. When the quick tunnel's address does not answer, the game asks this Worker for a
named tunnel at `https://p-<id>.openomsi.net` instead (`crates/omsi-net/src/tunnel.rs`).

```
POST /v1/open   -> {name, key, url, token}     (token: what cloudflared runs the tunnel with)
POST /v1/close  {name, key} -> 204
```

* **Few requests.** Two a session; nothing is sent while it runs. The Durable Object looks every
  five minutes, while tunnels are open, which of them nobody runs, and deletes those after
  15 minutes. It also reads the `/status` of twelve running ones in turn, and deletes a tunnel
  where no game answered twice in a row: `cloudflared` outlives a game that crashed.
* **New names.** One takes some 4 s to appear in DNS, and a resolver asked too early remembers it
  as missing for 30 minutes: the game waits 20 s before it tells the address to anybody.
* **Limits.** 4 tunnels at once and 12 an hour per source address (IPv6: per /64), 30 at once
  per IPv6 /48, 150 in all: a free zone holds 200 DNS records. `/v1/open` refuses a request with an `Origin`
  header, which only a browser sends. The source address and its /48 are kept as salted
  hashes, for as long as its tunnel is open and for an hour after its last opening.
* **Abuse.** Whoever holds a token can serve anything at its address. The zone is not the one of
  the website for that reason, and a response header rule on it (below) keeps a browser from
  running or submitting anything on a `p-…` page.

## Short codes

A hosted session is joined with `OPENOMSI-K7M4P2`, and one hosted in streamer mode with a code a
viewer can read off a stream, `OPENOMSI-K7M4` (`crates/omsi-net/src/short_code.rs`).

```
POST /v1/code/hold  {session, protocol, open?, code?, key?} -> {code, key}
POST /v1/code/find  {code} -> {session, protocol}
POST /v1/code/drop  {code, key} -> 204
```

* **No address.** A code leads to the session's number, and that to what its host signed on the
  rendezvous: only the tunnel's address in streamer mode, else the host's own as well. That is why
  the code of an open session has six characters, too many to try. No address is stored here; the
  source address of the request is kept as a salted hash, for as long as the code lives.
* **Lifetime.** The host holds its code every five minutes and drops it when the session ends;
  after 12 minutes without a word it is not found any more.
* **Limits.** 20 wrong codes in 10 minutes per source address and 200 per IPv6 /48, then none is answered; 4 codes at
  once and 12 an hour per source, 5000 in all.

## Deploy

`.github/workflows/services.yml` deploys it as the others. A deploy that fails leaves the version
before it running. `wrangler rollback` cannot go back past the migration `v2` (`CodeBook`): to undo
it, put the code before it back with the class, its binding and `v2` still there. Games whose host
gets no short code give the long one. Once, by hand:

* the secret `CF_API_TOKEN` (`npx wrangler secret put CF_API_TOKEN`): an API token with
  *Account / Cloudflare Tunnel / Edit* and *Zone / DNS / Edit* on `openomsi.net` only;
* on `openomsi.net`, Rules / Response header transform: when `starts_with(http.host, "p-")`, set
  `Content-Security-Policy` to `sandbox; default-src 'none'`. A server's web panel
  (`admin_web = remote`) therefore does not work at a backup address.

`node --test` tries the rules (Node 22.15 or later).
