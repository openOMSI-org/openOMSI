# Companies' address service

A Cloudflare Worker with one Durable Object (the same shape as `../serverlist`) that lets a
player with a company's invitation code find the computer of the company's owner. It is the
only server the companies need, and it knows almost nothing:

* the **SHA-256 of the invitation code** (never the code),
* the owner's **public key**,
* the owner's **address**, a tunnel (`https://….trycloudflare.com`), and when it last said so.

It never sees a company's name, its fleet, its members or a player's name. The owner's
computer answers the player's launcher itself (`crates/omsi-company/src/join.rs`), through that
tunnel, while the company is open.

```
POST /v1/register  {hash, key, address, ts, sig}  -> {ttl, interval}    (also the beat, once a minute)
POST /v1/unlist    {hash, key, ts, sig}           -> 204
GET  /v1/resolve/<hash>                           -> {address}  |  404
```

`sig` is the owner's Ed25519 signature (hex) over `"openOMSI company " + purpose + "\0" +
message`, with the purpose `register.v1` and the message `hash|address|ts`, or `unlist.v1` and
`hash|ts`. `ts` is the owner's clock in seconds and must be within five minutes of the
service's.
Each accepted signed operation must have a timestamp greater than the previous one for the
same code hash. The service retains that timestamp after `unlist` for the clock-skew window,
so an old registration cannot put a removed address back. A new registration needs a later
timestamp. Request bodies are limited to 2 KB while their bytes are read.

## What keeps it honest

* **The owner's own signature.** Nobody lists an address for a key they do not hold, and the
  first key that registers a code keeps it for as long as the entry lives: a code cannot be
  moved by somebody else.
* **The service is not the one to trust.** A player's launcher does not believe the address it
  is given: the computer there must show that it knows the invitation code (which the service
  never had) and sign with the owner's key before the launcher says a word of the player's
  name (`Joiner::check_hello`). A service that lied, or was broken into, could only send
  players to a computer that fails that check.
* **Alive.** An entry is forgotten 3 minutes after its last beat; beats faster than every 10 s
  are refused.
* **Abuse.** At most 5 companies per source address (an IPv6 sender counts as its /64) and 5000
  in all, 20 registrations and 30 lookups a minute per source, bodies of 2 KB, addresses that are
  plain `https` host names (no IP addresses, no local names, no port, no path). The service
  fetches no address anybody gives it.
* **Privacy.** Nothing about a player is received. The sender's address is kept as a text key
  for the limits of the entry it made, and goes with the entry.
* `unlist` answers 204 whatever there was, so nobody can find out which codes exist, and a
  lookup of a code that is not there answers the same as one that is wrong.

## Tests and deploy

`node --test logic.test.mjs` runs the rules (including a signature made by the Rust side, so
that both ends check the same bytes). `.github/workflows/services.yml` deploys it on every push
to `main` that touches `services/` (Worker `openomsi-companies`, at
`https://companies.openomsi.org`). By hand: `npx wrangler login` once, then `npx wrangler
deploy` in this folder. The address goes into `SERVICE` in `crates/omsi-launcher-core/src/
company_net.rs`; a player who runs a service of their own sets `OPENOMSI_COMPANIES_SERVICE`.
