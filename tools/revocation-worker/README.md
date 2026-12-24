# Licence list server

A Cloudflare Worker that serves the signed list of withdrawn openOMSI licences (see
[Publisher packs](../../docs/PUBLISHER_PACKS.md#withdrawing-a-licence)). It signs a fresh list for
every request, so there is no cron job, no daily upload and nothing to renew. It has no npm
dependencies.

## Set up

You need a free Cloudflare account, Node.js and the `omsi-pack` tool. Run everything in this folder.

1. Create the list key. Do not use your publisher signing key, and keep a backup of the file:
   every licence you issue names its public half.

   ```sh
   omsi-pack revocation-key list-key.jwk
   ```

   It prints the public key, 64 hex characters. Keep it for step 6. Keep `list-key.jwk` out of
   any repository.
2. Sign in: `npx wrangler login`.
3. Create the storage for the withdrawn IDs and paste the printed `id` into `wrangler.toml`:

   ```sh
   npx wrangler kv namespace create REVOKED
   ```

4. Put the (still empty) list there. Without this key the server answers HTTP 500:

   ```sh
   npx wrangler kv key put --binding REVOKED --remote revoked "# one licence ID a line"
   ```

5. Deploy, then store the key as a secret:

   ```sh
   npx wrangler deploy
   npx wrangler secret put LIST_KEY < list-key.jwk
   ```

   `deploy` prints the address, `https://openomsi-licence-list.<your-subdomain>.workers.dev`.
   Open it: it must show `{"list":{...},"signature":[...]}`.
6. Issue each buyer an entitlement with that address, the public key and an ID of their own, for
   example `openssl rand -hex 16`. Note which buyer has which ID; the list holds no names.

   ```sh
   omsi-pack issue shared.oopp signing.pk8 pack-key.bin <expires-unix> entitlement.json \
     --revocation-url https://openomsi-licence-list.<your-subdomain>.workers.dev/ \
     --revocation-key <hex> --revocation-id <id>
   ```

The address is fixed inside every entitlement. If it stops answering for good, those
entitlements stop working when their last list expires.

## Withdraw or restore a licence

In the Cloudflare dashboard open **Storage & Databases > Workers KV**, your namespace, and edit
the value of `revoked`: one ID a line, blank lines and lines starting with `#` are ignored.

- Withdraw: add the buyer's ID.
- Restore: delete the line.

Cloudflare KV can take a minute or more to show an edit everywhere. A game with a list still in
date learns of a withdrawal in the background and applies it the next time it opens the pack.
Then open the address and check the ID is in `revoked`. A line that is not a valid ID makes the
server answer HTTP 500 instead of leaving it out; players keep their last list meanwhile.

`VALID_DAYS` in `wrangler.toml` (default 3, up to 365) is how long a player without a connection
plays on, and also how long a withdrawn player who stays offline keeps playing. Deploy again after
changing it.

## Free plan limits

As Cloudflare's documentation gave them on 24 December 2026:

| Limit | Free plan | Source |
|---|---|---|
| Worker requests | 100,000 a day, reset at 00:00 UTC | [Workers limits](https://developers.cloudflare.com/workers/platform/limits/) |
| CPU time | 10 ms a request | [Workers limits](https://developers.cloudflare.com/workers/platform/limits/) |
| KV reads | 100,000 a day | [KV pricing](https://developers.cloudflare.com/kv/platform/pricing/) |

The game asks at most once a minute for each address while it runs, and only when a withdrawable
pack is opened. Each request costs one Worker request and one KV read. Past a limit the requests
fail until 00:00 UTC. Players then keep the list they have, so nobody is locked out until it is
`VALID_DAYS` old; only a player with no list in date (a first start, say) cannot open the pack
until then. The CPU time of the Worker has not been measured on Cloudflare: it is one Ed25519
signature over at most 48 KiB.

## Test

```sh
node --test test.mjs
```

`WRITE_FIXTURE=1` rewrites the list that the game's own test verifies
(`crates/omsi-pack/tests/fixtures/worker-list.json`).
