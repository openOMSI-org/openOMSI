# Companies

A Cloudflare Worker that keeps the bus companies several players run together
([the plan](../../docs/COMPANY_PLAN.md)). It keeps the books; it does not run the world, and nobody needs it for a
company of their own in the career.

**Not online yet.** `.github/workflows/services.yml` does not deploy it, and no game calls it.

## Who asks

A device is an Ed25519 key made on it. No password, and Steam is not needed. Every request carries the public key, the
time and a signature over the path, the time and the body (`whoAsks` in `logic.js`): it cannot be changed, sent to
another company, or used after five minutes.

A player is one device or several (`players.js`). Their id in a company is a number drawn at random, never a key, so a
device that was removed is nobody and cannot become the player again. A second device is added in one of two ways:

* **Steam.** The launcher shows its sign-in of `services/friends`, and this Worker asks that one whose it is. The same Steam
  account is the same player on every device, also when all others are lost. A player has at most ten devices; with Steam
  an eleventh gets in, the one unused the longest goes, and the other devices have to sign in to the friends service again.
* **A code** from a device the player has: good once, for ten minutes. Whoever gets it becomes this player, so the
  launcher has to say that it is for nobody else.

A player can remove a device. With a Steam account linked, this needs the Steam sign-in, and it ends the sign-ins of
the friends service on the other devices: a stolen one cannot come back with what it holds. Without Steam, whoever
loses their only device loses their place, and a director can let them in again.

Two members of a company cannot have names that look alike (`looks` in `crates/omsi-campaign/src/members.rs`), and
the answer says which members signed in through Steam. It does not say with which account.

## The rules

They are the game's own (`crates/omsi-campaign`, built by `build.sh` as `rules.wasm`): roles and rights, joining,
buses, contracts, money. An order has a number drawn by the game, so one sent twice counts once. What a
member gets to see is decided there too (`Shared::seen_by`).

One Durable Object for each company handles its requests one after the other: two members cannot buy the same bus.

## Driving together

A company has one room a map (`rooms.js`): an ordinary session that a member's game hosts. Who asks first opens it, the
next get its code. The host's game says every minute that it is still there. A game that goes on with the room after its
host left takes its place here at once; a room nobody speaks for is forgotten after two and a half minutes.

## A company as a file

A director can save the company: its buses, hired drivers, lines and purse, without members, messages, history and
invitation. Whoever has the file can go on with it as a new company and its director, here or with another copy of this
service that has the same secret. The service seals each file with the secret `SAVE_KEY` (`wrangler secret put`) and reads
only what it sealed, so nobody writes themselves a fortune. When the service's people close or rename a company, every file up to then is refused, also those of the
company it was made from: they hold the same names. That one is not touched, and can be saved anew. `look` tells its number
(`origin`), so that it can be looked at as well. The marks for this stay when a company is deleted: its number and a time.

Without the secret nothing is saved or read. A new secret makes the older files worthless.

## When something is reported

Each name in a company has a button that writes an e-mail to the project, as for a player in a session. It names the
company, and the member if it is about one. With the secret `MODERATE_TOKEN` (`wrangler secret put`), whoever answers it can look at the
names and texts, replace a name (the company's takes its words and picture with it), put a person out (`remove`), or delete the whole company (`close`):

    curl https://companies.openomsi.org/v1/moderate -H "Authorization: Bearer $TOKEN" \
      -d '{"company": "<number>", "do": "look"}'        # or "rename", with "member" or "bus": "<number>" for one;
                                                         # "remove" with "member", with "duty" for a shift or with "note"
                                                         # for a message or one in a logbook (its number, as "look" tells it); "close"

Without the secret nobody can.

## What it holds

* **For each company**: its name, depots, buses, hired drivers, contracts, purse, the last 400 entries of its books, its
  members and those who wait (the player's number, chosen name, role, day of joining), and the numbers of the last 1000 orders.
* **What it says about itself**: 300 letters, a colour and a picture (a PNG of at most 32 KB and 256 x 256 points, read whole
  by the rules before it is kept). Only members are told them.
* **Its messages**: at most 30, of 280 letters, for sixty days, with who wrote them. They go when their writer leaves. The
  same for the logbook of each bus: at most 12 notes of 200 letters.
* **Each member's last eight weeks with the company**: trips, distance, average mark, pay and bonus. Every member sees them;
  they go when the member leaves. Also the shifts they want to drive each week, and which one they cannot drive.
* **What was done**: who joined, drove, bought, sold or repaired what, the last 200 of the last thirty days. Members see it.
  The number of somebody who has left is taken out at once, here, in the books and on the shifts they drove.
* **For each map its members drive on now**: who hosts, how many they are, and the session's code, which can hold the host's
  address as any code does. Only members are told it. It is deleted a few minutes after the room is over, and at once when that member leaves.
* **For each player who linked a device**: the public keys and kinds of their devices with the day of last use, and the friends
  service's number for their Steam account, not the SteamID. For everybody, the companies they are in. A player in no
  company can have all of it deleted (`/v1/player/forget`); it goes by itself after two years without use. A company that
  is deleted is taken off its members' lists at once.
* A company is deleted at once when its last member leaves, and when nobody opened it for a year. Cloudflare can restore
  a Durable Object's database for thirty days more.
* Cloudflare's rate limiter counts requests per address for a minute. To limit new companies and
  requests to join, the Worker counts them per address for a day, and for an IPv6 address also per /48, which has twenty times
  as many: a hash of the address with a random key, both deleted within two days. Request logs are off (`wrangler.toml`).

## Before it opens

- [x] A way to report a name, and to take a company down.
- [x] A save of a company as a file, for its director.
- [ ] The privacy page of the website names it.

## Try it

`node --test` tries who asks. `trial.mjs` runs the whole service in Cloudflare's own engine on this computer.
