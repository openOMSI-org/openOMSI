// The rules of the backup tunnels, apart from Cloudflare's runtime so that `node --test` can
// try them (logic.test.mjs).
import { Limiter, hex, networkOf } from "../serverlist/logic.js";

export const MAX_OPEN = 150; // a free zone holds 200 DNS records
export const MAX_PER_SOURCE = 4;
export const MAX_PER_NETWORK = 30; // an IPv6 /48, which many customers of one provider may share
export const OPENS_PER_HOUR = 12;
export const GRACE_MS = 15 * 60 * 1000; // a tunnel nobody runs is deleted after this
export const SWEEP_MS = 5 * 60 * 1000;
export const SWEEP_MAX = 8; // a free Worker makes 50 requests a run, a deletion takes 4
export const PROBE_MAX = 12;
const PREFIX = "t:";
const NAME = /^p-[0-9a-f]{16}$/;

const random = (n) => crypto.getRandomValues(new Uint8Array(n));
const sha256 = async (text) => hex(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text))));

// The body's text, null once it is over `max` bytes: the rest is not read.
export async function readCapped(request, max) {
  if (!request.body) return "";
  const reader = request.body.getReader();
  const parts = [];
  let n = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) return new TextDecoder().decode(await new Blob(parts).arrayBuffer());
    n += value.length;
    if (n > max) { await reader.cancel().catch(() => {}); return null; }
    parts.push(value);
  }
}

// A server's status page lists its whole fleet: up to 256 buses with 128 paints each.
export const MAX_PAGE = 2 << 20;

// Whether a game answers at `url` (its gateway's status page, `ServerInfo` in
// crates/omsi-net/src/ws.rs).
export async function probe(url, ask = fetch) {
  try {
    const r = await ask(url + "/status", { redirect: "manual", signal: AbortSignal.timeout(8000) });
    if (r.status !== 200) return false;
    const text = await readCapped(r, MAX_PAGE);
    // (too long to read: something answers, and a tunnel in use is not to be closed)
    if (text === null) return true;
    const j = JSON.parse(text);
    return typeof j?.name === "string" && "max_players" in j;
  } catch {
    return false;
  }
}

// `api(method, path, body)` gives the result of a Cloudflare API call, null for a 404, and
// throws for anything else. `probe(url)` says whether a game answers there.
export class Tunnels {
  constructor(storage, api, probe, { account, zone, domain }) {
    Object.assign(this, { storage, api, probe, domain });
    this.tunnels = `/accounts/${account}/cfd_tunnel`;
    this.records = `/zones/${zone}/dns_records`;
    this.account = account;
    this.turn = Promise.resolve();
  }

  // One at a time: what `f` reads in the storage still holds when it writes. No API calls in it.
  locked(f) {
    const r = this.turn.then(f);
    this.turn = r.catch(() => {});
    return r;
  }

  // Count the request and take a place: {t}, or the refusal.
  async reserve(ip, keyHash, now) {
    if (!(await this.storage.getAlarm())) await this.storage.setAlarm(now + SWEEP_MS);
    // (a secret salt: without one, hashing every IPv4 address finds the one behind a hash)
    let salt = await this.storage.get("salt");
    if (!salt) await this.storage.put("salt", (salt = hex(random(32))));
    const source = await sha256(salt + ip), network = await sha256(salt + networkOf(ip));
    const limiter = new Limiter(OPENS_PER_HOUR, 60 * 60 * 1000);
    limiter.hits = new Map((await this.storage.get("hits")) || []);
    limiter.sweep(now);
    const allowed = limiter.allow(source, now);
    await this.storage.put("hits", [...limiter.hits]);
    if (!allowed) return { status: 429, body: { error: "too many tunnels from this address: try again later" } };
    const open = [...(await this.storage.list({ prefix: PREFIX })).values()];
    if (open.filter((t) => t.source === source).length >= MAX_PER_SOURCE) return { status: 429, body: { error: `at most ${MAX_PER_SOURCE} tunnels per address` } };
    if (open.filter((t) => t.network === network).length >= MAX_PER_NETWORK) return { status: 429, body: { error: "too many tunnels from this network: try again later" } };
    if (open.length >= MAX_OPEN) return { status: 503, body: { error: "every tunnel is taken" } };
    const t = { name: "p-" + hex(random(8)), source, network, key: keyHash, created: now, tunnel: null };
    await this.storage.put(PREFIX + t.name, t);
    return { t };
  }

  async open(ip, now) {
    const key = hex(random(24));
    const keyHash = await sha256(key);
    const { t, ...refused } = await this.locked(() => this.reserve(ip, keyHash, now));
    if (!t) return refused;
    const secret = btoa(String.fromCharCode(...random(32)));
    try {
      t.tunnel = (await this.api("POST", this.tunnels, { name: t.name, tunnel_secret: secret, config_src: "local" })).id;
      await this.storage.put(PREFIX + t.name, t);
      await this.api("POST", this.records, { type: "CNAME", name: this.host(t), content: `${t.tunnel}.cfargotunnel.com`, proxied: true });
    } catch (e) {
      await this.remove(t).catch(() => {});
      throw e;
    }
    const token = btoa(JSON.stringify({ a: this.account, t: t.tunnel, s: secret }));
    return { status: 200, body: { name: t.name, key, url: "https://" + this.host(t), token } };
  }

  async close(body) {
    const name = String(body?.name);
    const t = NAME.test(name) ? await this.storage.get(PREFIX + name) : null;
    if (t && t.key === await sha256(String(body.key))) await this.remove(t);
    return { status: 204 };
  }

  host(t) { return `${t.name}.${this.domain}`; }

  // (the entry goes last: a deletion that fails half way is tried again by the sweep)
  async remove(t) {
    for (const r of (await this.api("GET", `${this.records}?name.exact=${this.host(t)}`)) || []) await this.api("DELETE", `${this.records}/${r.id}`);
    if (t.tunnel) {
      await this.api("DELETE", `${this.tunnels}/${t.tunnel}/connections`);
      await this.api("DELETE", `${this.tunnels}/${t.tunnel}`);
    }
    await this.locked(() => this.storage.delete(PREFIX + t.name));
  }

  // Ask the tunnels not asked for longest whether a game still answers: cloudflared outlives a
  // game that crashed. One that does not, twice in a row, is stale.
  async probeSome(live, now) {
    const old = live.filter((t) => t.key && t.created < now - GRACE_MS).sort((a, b) => (a.probed || 0) - (b.probed || 0));
    await Promise.all(old.slice(0, PROBE_MAX).map(async (t) => {
      t.silent = (await this.probe("https://" + this.host(t))) ? 0 : (t.silent || 0) + 1;
      t.probed = now;
      const { seen, ...entry } = t;
      // (closed meanwhile: not written back)
      await this.locked(async () => { if (await this.storage.get(PREFIX + t.name)) await this.storage.put(PREFIX + t.name, entry); });
    }));
  }

  // Delete the tunnels nobody runs any more, also those no entry knows.
  async sweep(now) {
    const entries = await this.storage.list({ prefix: PREFIX });
    const all = new Map([...entries.values()].map((t) => [t.name, t]));
    for (const c of await this.api("GET", `${this.tunnels}?is_deleted=false&include_prefix=p-&per_page=200`)) {
      if (!NAME.test(c.name)) continue;
      const t = all.get(c.name) || { name: c.name, created: Date.parse(c.created_at) };
      const live = c.status === "healthy" || c.status === "degraded";
      all.set(c.name, { ...t, tunnel: c.id, seen: live ? now : c.conns_inactive_at ? Date.parse(c.conns_inactive_at) : 0 });
    }
    await this.probeSome([...all.values()].filter((t) => t.seen === now), now);
    const stale = [...all.values()].filter((t) => t.silent >= 2 || Math.max(t.created, t.seen || 0) < now - GRACE_MS);
    for (const t of stale.slice(0, SWEEP_MAX)) {
      try { await this.remove(t); all.delete(t.name); } catch (e) { console.error("openOMSI tunnels:", t.name, e); }
    }
    await this.locked(() => this.settle(all.size, now));
  }

  // Look again later while anything is left (also what was opened during the sweep).
  async settle(left, now) {
    const hits = new Limiter(OPENS_PER_HOUR, 60 * 60 * 1000);
    hits.hits = new Map((await this.storage.get("hits")) || []);
    hits.sweep(now);
    if (left || hits.hits.size || (await this.storage.list({ prefix: PREFIX })).size) {
      await this.storage.put("hits", [...hits.hits]);
      await this.storage.setAlarm(now + SWEEP_MS);
      return;
    }
    // (nothing left to limit: the next salt is a new one)
    await this.storage.delete("hits");
    await this.storage.delete("salt");
  }
}
