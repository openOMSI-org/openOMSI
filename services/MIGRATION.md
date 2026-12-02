# Service infrastructure transition (2 December 2026)

## Deployed replacements

The unchanged service code is deployed on Isaac's Cloudflare Workers Free account through Workers Builds, using openOMSI-org/openOMSI main:

| Service | Root directory | HTTPS base URL |
| --- | --- | --- |
| Presence | services/presence | https://openomsi.isaacsa2-santana.workers.dev |
| Server list | services/serverlist | https://openomsi-serverlist.isaacsa2-santana.workers.dev |

Deploy command: `npx wrangler deploy`. Both use the existing SQLite-backed Durable Object migrations and bindings. No paid plan was enabled. These services share the account's free request allowance with its other applications.

The intended stable hostnames are presence.openomsi.net and serverlist.openomsi.net. Binding them remains blocked: the zone is deliberately in Thibaut's account, where the current session cannot create Workers; the personal account's domain selector does not offer that zone. Do not move the zone or alter ownership, billing or administrative roles as part of this migration.

Creating Workers in the zone's account requires product-level Workers Admin access. Deploying existing Workers requires Editor access, and binding the domain also requires Workers Routes Write for the zone. An administrator may create the two Workers and grant the deployment access separately. Existing zone DNS access alone does not authorize Worker creation.

## Compatibility gate

Client defaults and the website's presence endpoint remain unchanged until the stable destinations and migration behavior are validated. Do not stop the old Workers. The two accounts have independent Durable Objects:

- Presence sessions are ephemeral (25 minutes); existing clients still report only to the old service. Switching a website to the new counter alone would omit those players.
- Public server listings persist in the object's storage but expire three minutes after the last heartbeat. Tokens, challenges and registrations cannot simply be transferred between these independent objects. A server configured with a new public_list_url must register again.
- Old clients continue using the original services. The old namespace is outside the current session's Cloudflare access. No transparent compatibility forwarding from that namespace was configured.
- A full switch must document the split between old and new lists or implement a separately reviewed compatibility strategy. Do not claim that a successful empty list proves end-to-end registration and external reachability verification.

## Validation completed

- Presence: GET /players and GET /badge returned the expected JSON contracts.
- With the game's user agent, POST /ping and POST /bye returned 204; an invalid id returned 400.
- Presence OPTIONS returned 204.
- Server list GET /v1/servers returned 200 with an empty servers array.
- Invalid registration returned 400; an unknown heartbeat returned 404.
- The eight existing serverlist logic tests passed, including storage restoration, rate limiting, address validation, moderation and icon validation.
- No production listing was created for these checks. External server ownership verification, listing renewal and restart recovery still require a dedicated integration exercise before changing defaults.

## Website and legacy domain

The main site stays on GitHub Pages at https://openomsi.net, with DNS-only records and HTTPS enforcement. The .github repository contains a separate static bridge for openomsi.org. Its browser redirect preserves paths, query strings and fragments; it is not an HTTP 301 and depends on the old domain's proxy continuing to reach Pages.
