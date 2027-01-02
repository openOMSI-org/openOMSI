// The public server list of openOMSI (see README.md beside this file). A server with
// `public_server = 1` registers here and says it is alive every minute; the launcher and the
// game read the list. One Durable Object keeps the listings in its storage (an object evicted
// from memory loses what it held there: see `ListingStore`); a listing lives three
// minutes past its last heartbeat. A listing is shown only after the service has read the
// server's own status page and found the challenge it gave at registration there.
//
//   POST /v1/register   {name, motd, map, max_players, version, protocol, web_port, address?, icon?}
//                       -> {id, token, challenge, ttl, interval}
//   POST /v1/heartbeat  {id, token, players, map}  -> {verified: bool, error?}
//   POST /v1/unlist     {id, token}                -> 204
//   GET  /v1/servers    -> {servers: [{id, address, name, motd, map, players, max_players, version, protocol, has_icon, age}]}
//   GET  /v1/servers/<id>/icon.png

import { DurableObject } from "cloudflare:workers";
import { connect } from "cloudflare:sockets";
import { TTL_MS, MIN_BEAT_MS, givenUp, expired, REVERIFY_MS, MAX_LISTINGS, MAX_PER_SOURCE, MAX_PER_NETWORK, REGISTERS_PER_HOUR, MAX_BODY, Limiter, ListingStore, checkRegistration, checkIcon, statusProves, sourceKey, networkOf, shown, hex, readStatus, STATUS_TIMEOUT_MS } from "./logic.js";
import { MAX_PAGE, readCapped } from "../tunnels/logic.js";

const CORS = {
  "Access-Control-Allow-Origin": "*",
  "Access-Control-Allow-Methods": "GET, OPTIONS",
  "Access-Control-Allow-Headers": "Content-Type",
};

function json(body, status = 200, extra = {}) {
  return new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json", ...CORS, ...extra } });
}

async function tunnelStatus(address) {
  const r = await fetch(address + "/status", { redirect: "manual", signal: AbortSignal.timeout(STATUS_TIMEOUT_MS), headers: { "User-Agent": "openOMSI-serverlist/1" } });
  if (r.status !== 200) throw new Error("the status page answered " + r.status);
  const text = await readCapped(r, MAX_PAGE);
  if (text === null) throw new Error("the status page is too big");
  return text;
}

const SETTLE_MS = 60 * 1000;

const randomHex = (n) => hex(crypto.getRandomValues(new Uint8Array(n)));

async function sha256(text) {
  return hex(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text))));
}

export class List extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.env = env;
    this.listings = new ListingStore(ctx.storage);
    // (no request is served before the listings are back from storage)
    ctx.blockConcurrencyWhile(() => this.listings.load());
    // (a source is kept as a hash for the limits only, and forgotten with its listings)
    this.registers = new Limiter(REGISTERS_PER_HOUR, 60 * 60 * 1000);
    this.swept = 0;
  }

  forget(now) {
    for (const [id, l] of [...this.listings]) if (expired(l, now)) this.listings.delete(id).catch(() => {});
    if (now - this.swept > 60000) { this.registers.sweep(now); this.swept = now; }
  }

  // Whether one more fits beside those `counts` picks: one not proved in TTL_MS gives its place up.
  async room(counts, max, now) {
    const held = [...this.listings.values()].filter(counts);
    if (held.length < max) return true;
    const idle = held.filter((o) => !o.verifiedAt && o.registered < now - TTL_MS).sort((a, b) => a.registered - b.registered)[0];
    if (idle) await this.listings.delete(idle.id);
    return !!idle;
  }

  async register(body, ip) {
    const now = Date.now();
    this.forget(now);
    const source = await sha256("src" + sourceKey(ip)), network = await sha256("net" + networkOf(sourceKey(ip)));
    if (!this.registers.allow(source, now)) return { status: 429, body: { error: "too many registrations from this address: try again later" } };
    const checked = checkRegistration(body, ip, this.env);
    if (checked.error) return { status: 400, body: { error: checked.error } };
    const l = checked.listing;
    let icon = null;
    if (body.icon !== undefined) {
      icon = checkIcon(body.icon);
      if (!icon) return { status: 400, body: { error: "the icon is not a PNG of 64x64 or less and 16 KB" } };
    }
    // the same address again (a restart): the old listing stays until the new one has proved
    // itself (`heartbeat`); an address somebody else's listing holds is not taken over by a
    // registration (it would be unlisted by anyone who knew the address)
    for (const [id, o] of this.listings) {
      if (o.address !== l.address) continue;
      if (o.source !== source && o.verified) return { status: 409, body: { error: "this address is listed already" } };
      if (o.source === source && !o.verifiedAt && o.registered < now - SETTLE_MS) await this.listings.delete(id);
    }
    if (!(await this.room((o) => o.source === source && o.address !== l.address, MAX_PER_SOURCE, now))) return { status: 429, body: { error: `at most ${MAX_PER_SOURCE} servers per address` } };
    if (!(await this.room((o) => o.network === network, MAX_PER_NETWORK, now))) return { status: 429, body: { error: "too many servers from this network: try again later" } };
    if (!(await this.room(() => true, MAX_LISTINGS, now))) return { status: 503, body: { error: "the list is full" } };
    const id = randomHex(8), token = randomHex(24), challenge = randomHex(16);
    await this.listings.save({ id, tokenHash: await sha256(token), challenge, ...l, icon, source, network, players: 0, registered: now, beat: now, verified: false, verifiedAt: 0, lastTry: 0, tries: 0, error: "not checked yet" });
    return { status: 200, body: { id, token, challenge, ttl: TTL_MS / 1000, interval: 60 } };
  }

  async verify(l, now) {
    l.lastTry = now;
    try {
      const text = l.address.startsWith("https:") ? await tunnelStatus(l.address) : await readStatus(connect, l.address);
      let status;
      // (JSON.parse's own message quotes the page, and the error goes back to whoever registered)
      try { status = JSON.parse(text); } catch { throw new Error("the status page is not JSON"); }
      if (statusProves(status, l.challenge, l.name)) { l.verified = true; l.verifiedAt = now; l.tries = 0; l.error = ""; return; }
      l.verified = false;
      l.error = "the status page did not show the list's challenge (is public_server = 1 and the server running with it?)";
    } catch (e) {
      l.verified = false;
      l.error = "the service could not read " + l.address + "/status (" + (e && e.message ? String(e.message).slice(0, 60) : "failed") + "): the web port must be reachable from the internet, or use the tunnel";
    }
    l.tries = (l.tries || 0) + 1;
  }

  async heartbeat(body) {
    const now = Date.now();
    this.forget(now);
    const l = this.listings.get(String(body.id));
    if (!l) return { status: 404, body: { error: "unknown listing" } };
    if (l.tokenHash !== await sha256(String(body.token))) return { status: 403, body: { error: "wrong token" } };
    if (now - l.beat < MIN_BEAT_MS && l.verified) return { status: 429, body: { error: "too fast: one heartbeat a minute" } };
    l.beat = now;
    const p = Number(body.players);
    if (Number.isFinite(p)) l.players = Math.max(0, Math.min(l.max_players || 1000, Math.trunc(p)));
    if (!l.verified && now - l.lastTry > 15000) await this.verify(l, now);
    else if (l.verified && now - l.verifiedAt > REVERIFY_MS) await this.verify(l, now);
    // (the check fetches the server's page, and other requests run meanwhile: one that took
    // the listing away - an unlist, a register of the same address - must not see it written
    // back from this stale copy)
    if (this.listings.get(l.id) !== l) return { status: 404, body: { error: "unknown listing" } };
    await this.listings.save(l);
    if (l.verifiedAt === now) for (const o of [...this.listings.values()]) if (o !== l && o.address === l.address) await this.listings.delete(o.id);
    if (givenUp(l)) return { status: 400, body: { verified: false, error: "tried again in 10 minutes: " + l.error } };
    return { status: 200, body: l.verified ? { verified: true } : { verified: false, error: l.error } };
  }

  async unlist(body) {
    const l = this.listings.get(String(body.id));
    if (l && l.tokenHash === await sha256(String(body.token))) await this.listings.delete(l.id);
    return { status: 204 };
  }

  list() {
    const now = Date.now();
    this.forget(now);
    const out = shown(this.listings.values())
      .map((l) => ({ id: l.id, address: l.address, name: l.name, motd: l.motd, map: l.map, players: l.players, max_players: l.max_players, version: l.version, protocol: l.protocol, has_icon: !!l.icon, age: Math.round((now - l.beat) / 1000) }));
    return { servers: out };
  }

  icon(id) {
    const l = this.listings.get(id);
    return l && l.verified && l.icon ? l.icon : null;
  }
}

export default {
  async fetch(request, env, ctx) {
    try {
      return await handle(request, env, ctx);
    } catch (e) {
      console.error("openOMSI serverlist:", e);
      return json({ error: "unavailable" }, 503, { "Retry-After": "120" });
    }
  },
};

async function bodyOf(request) {
  const text = await readCapped(request, MAX_BODY);
  if (text === null) return null;
  try {
    const b = JSON.parse(text);
    return b && typeof b === "object" ? b : null;
  } catch {
    return null;
  }
}

async function handle(request, env, ctx) {
  const url = new URL(request.url);
  const list = env.LIST.get(env.LIST.idFromName("openomsi"));
  if (request.method === "OPTIONS") return new Response(null, { status: 204, headers: CORS });
  const ip = request.headers.get("CF-Connecting-IP") || "";
  if (request.method === "POST" && ["/v1/register", "/v1/heartbeat", "/v1/unlist"].includes(url.pathname)) {
    // (the game sends no Origin, a browser always does: a web page would register its visitor's address)
    if (request.headers.has("Origin")) return json({ error: "not from a web page" }, 403);
    const b = await bodyOf(request);
    if (!b) return json({ error: "not a JSON object (or too big)" }, 400);
    const r = url.pathname === "/v1/register" ? await list.register(b, ip) : url.pathname === "/v1/heartbeat" ? await list.heartbeat(b) : await list.unlist(b);
    return r.status === 204 ? new Response(null, { status: 204, headers: CORS }) : json(r.body, r.status);
  }
  if (request.method === "GET" && url.pathname === "/v1/servers") {
    // (cached at the edge for a few seconds: the launchers of everybody ask the same)
    const cache = caches.default;
    const key = new Request(url.origin + "/v1/servers");
    const hit = await cache.match(key);
    if (hit) return hit;
    const out = json(await list.list(), 200, { "Cache-Control": "public, max-age=15" });
    ctx.waitUntil(cache.put(key, out.clone()));
    return out;
  }
  const m = url.pathname.match(/^\/v1\/servers\/([0-9a-f]{16})\/icon\.png$/);
  if (request.method === "GET" && m) {
    const b64 = await list.icon(m[1]);
    if (!b64) return new Response("no icon\n", { status: 404, headers: { "Content-Type": "text/plain", ...CORS } });
    const bin = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
    return new Response(bin, { headers: { "Content-Type": "image/png", "Cache-Control": "public, max-age=300", "X-Content-Type-Options": "nosniff", ...CORS } });
  }
  return new Response("openOMSI server list: GET /v1/servers\n", { status: url.pathname === "/" ? 200 : 404, headers: { "Content-Type": "text/plain", ...CORS } });
}
