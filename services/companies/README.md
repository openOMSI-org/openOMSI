# Companies

A Cloudflare Worker that keeps the bus companies several players run together
([the plan](../../docs/COMPANY_PLAN.md)). It keeps the books; it does not run the world, and nobody needs it for a
company of their own in the career.

**Not online yet.** `.github/workflows/services.yml` does not deploy it, and no game calls it.

## Who asks

A player is an Ed25519 key made on their own computer. No account, no password, no Steam. Every request carries the public
key, the time and a signature over the path, the time and the body (`whoAsks` in `logic.js`): it cannot be changed, sent
to another company, or used after five minutes. The public key is the player's id in the company. Whoever loses the
key loses the place in the company; a director can let the same person in again.

## The rules

They are the game's own (`crates/omsi-campaign`, built by `build.sh` as `rules.wasm`): roles and rights, joining,
buses, contracts, money. An order has a number drawn by the game, so one sent twice counts once. What a
member gets to see is decided there too (`Shared::seen_by`).

One Durable Object for each company handles its requests one after the other: two members cannot buy the same bus.

## What it holds

* **For each company**: its name, depots, buses, hired drivers, contracts, purse, the last 400 entries of its books, its
  members and those who wait (public key, chosen name, role, day of joining), and the numbers of the last 1000 orders.
* A company is deleted at once when its last member leaves, and when nobody opened it for a year. Cloudflare can restore
  a Durable Object's database for thirty days more.
* The books keep the public key of a member who has left, as long as their entries are among the last 400.
* Cloudflare's rate limiter counts requests per address for a minute. To limit new companies and
  requests to join, the Worker counts them per address for a day: a hash of the address with a random key, both
  deleted within two days. Request logs are off (`wrangler.toml`).

## Before it opens

- [ ] A way to report a name, and to take a company down.
- [ ] A save of a company as a file, for its director.
- [ ] The privacy page of the website names it.

## Try it

`node --test` tries who asks. `trial.mjs` runs the whole service in Cloudflare's own engine on this computer.
