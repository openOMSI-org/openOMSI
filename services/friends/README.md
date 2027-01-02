# Friends

A Cloudflare Worker that keeps the friends lists of the players who signed in, and tells friends who
is online, on which map, and how to join (`crates/omsi-launcher-api/src/friends.rs`, the launcher's
*Friends* page). Nobody needs it to play: session codes and servers work without an account.

## Signing in

1. The launcher opens a port on its own computer and `GET /steam?port=&challenge=` in the browser.
2. Steam's own page asks for the password (OpenID 2.0, `steam.js`). The Worker asks Steam whether the
   answer is genuine, and takes it only for this very address and once.
3. The browser goes back to the launcher with a code that works once, for two minutes, and only
   with the secret behind the challenge. A sign-in link sent by somebody else gives nothing away by
   itself: the code goes to the player's own computer. A player who then also sends that address on,
   within the two minutes, hands over their friends list (never their Steam account).

Every buyer of OMSI 2 has a Steam account: the boxed edition and Aerosoft's download are activated on
Steam too.

## The badge "Owns OMSI 2"

Signing in proves who somebody is, not that they own the game. For that the launcher sends an
ownership ticket: Steam's signed statement that an account owns an app. The Worker checks Valve's
signature, the date, the app and that it is the account of the sign-in. It comes from the Steam program
(`openomsi --steam-ticket`) or from the account the launcher downloads OMSI 2 with.

* Valve does not document the ticket or its key. If Valve changes them, nobody gets a new badge;
  signing in and the lists go on.
* It is a badge and no condition. Do not make it one before it has been tried with add-ons,
  Family Sharing and Linux.
* A ticket is not kept, only that there was one.

## What it holds

* **An account**: a keyed hash of the SteamID, a number made from it, the friend code (the player can
  change it), the chosen name, the badge, and the time it was last used. The SteamID itself is not kept; the key is in the same
  database, so the hash protects against a leaked copy of a table, not against who runs the service.
* **Links**: friends, open requests, blocked players. Whoever has a player's friend code sees their name
  and badge once they send a request; who is online, only friends see.
* **Hashes of the sign-in tokens.** The token itself is only on the player's computer. One not used for
  180 days ends, so a sign-out without a connection ends then at the latest.
* **In memory only, while the launcher is connected**: the map's folder name and the short code of a
  session the player hosts, only if they turned that on. The service gets no address, bus or position, but whoever has an
  ordinary session code gets to the host's address.
* **In memory only, while the player is in a session**: a hash of the host's public key and of
  their number in the session (`crates/omsi-net/src/friend_seat.rs`). Friends get it, and their game marks
  the player whose number gives the same hash, whatever name they play under. Only who knows the host's
  key can read it, and the key cannot be found by trying. A host gives its key to everybody who asks to
  join, a dedicated server thus to anybody: a friend who asks the public servers can find out on which one
  the player is, and under which name.
* An account not used for two years is deleted, and at once when the player asks. What stays is that
  somebody else blocked it, under half of the SteamID's keyed hash: the same Steam account gets the same
  number again, and is still blocked. Cloudflare can restore a Durable Object's database for thirty
  days more.
* Cloudflare's rate limiter counts requests per address for a minute; the Worker keeps an address in
  memory for an hour at most to limit new accounts, and request logs are off (`wrangler.toml`).

## Load

One WebSocket per launcher that is open and signed in, hibernated by Cloudflare while nothing
happens. A launcher speaks when its status changes and pings every two minutes, which the runtime
answers without waking the object. One object holds at most 32 768 connections, eight open ones of one
account. Those it closed count until the other end has closed them too: with 64 in all, the account gets a 429
and the launcher tries again later. After an outage launchers try again after 5 seconds, then ever more rarely, up to 10 minutes.

## Deploy

`.github/workflows/services.yml` deploys it as the others; nothing to set by hand. `node --test` tries
the rules (Node 22.15 or later). To try the launcher against a local copy:
`npx wrangler dev --local-upstream 127.0.0.1:8787` (without it Steam sends the browser to the real
address), and `OMSI_FRIENDS_URL=http://127.0.0.1:8787` for the launcher.
