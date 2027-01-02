// Short codes for hosted sessions: `K7M4P2` leads to a session's number, never to an address.
// Apart from Cloudflare's runtime, as logic.js.
import { Limiter, hex, networkOf } from "../serverlist/logic.js";

export const LIVE_MS = 12 * 60 * 1000; // the host says every 5 minutes that it still runs
export const MAX_CODES = 5000;
export const MAX_PER_SOURCE = 4;
export const NEW_PER_HOUR = 12;
export const MISSES = 20;
export const NETWORK_MISSES = 200; // an IPv6 /48, which many customers of one provider may share
export const MISS_WINDOW_MS = 10 * 60 * 1000;
export const SWEEP_MS = 60 * 60 * 1000;
// no vowel (no words), and none of the pairs a blurred stream mixes up: 0/O, 1/I/L, 2/Z, 5/S, 6/G, 8/B
const LETTERS = "CDFHJKMNPQRTVWXY";
const DIGITS = "23456789";
const ALPHABET = LETTERS + DIGITS;
// `K7M4` in streamer mode. With any other session's number its host's address can be found on the
// rendezvous: its code is too long to be found by trying.
const HIDDEN = 4;
const OPEN = 6;
const PREFIX = "c:";
const SESSION = /^[0-9A-F]{12}$/;
const KEY = /^[0-9a-f]{48}$/;

const random = (n) => crypto.getRandomValues(new Uint8Array(n));
const sha256 = async (text) => hex(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text))));

// A letter and a digit at least: neither a port nor a word.
export function draw(length = OPEN, bytes = random) {
  for (;;) {
    const c = [...bytes(length * 4)].map((b) => b & 31).filter((i) => i < ALPHABET.length).slice(0, length).map((i) => ALPHABET[i]).join("");
    if (valid(c)) return c;
  }
}

export function valid(c) {
  return typeof c === "string" && (c.length === HIDDEN || c.length === OPEN) && [...c].every((x) => ALPHABET.includes(x)) && [...c].some((x) => LETTERS.includes(x)) && [...c].some((x) => DIGITS.includes(x));
}

export class Codes {
  constructor(storage, drawn = draw) {
    Object.assign(this, { storage, drawn });
    this.misses = new Limiter(MISSES, MISS_WINDOW_MS);
    this.networkMisses = new Limiter(NETWORK_MISSES, MISS_WINDOW_MS);
    this.opened = new Limiter(NEW_PER_HOUR, 60 * 60 * 1000);
    this.turn = Promise.resolve();
  }

  // One at a time: what `f` reads still holds when it writes.
  locked(f) {
    const r = this.turn.then(f);
    this.turn = r.catch(() => {});
    return r;
  }

  // (a secret salt: without one, hashing every IPv4 address finds the one behind a hash)
  async source(ip) {
    let salt = await this.storage.get("salt");
    if (!salt) await this.storage.put("salt", (salt = hex(random(32))));
    return sha256(salt + ip);
  }

  async live(source, now, all) {
    all ??= await this.storage.list({ prefix: PREFIX });
    return [...all.values()].filter((c) => c.source === source && c.seen > now - LIVE_MS).length;
  }

  // A new code, or the host's own for longer when it names its code and key.
  hold(ip, body, now) {
    return this.locked(async () => {
      const { session, protocol, open, code, key } = body || {};
      if (!SESSION.test(session) || !Number.isInteger(protocol) || protocol < 1 || protocol > 255) return { status: 400, body: { error: "not a session" } };
      if (valid(code) && KEY.test(key)) {
        const own = await this.storage.get(PREFIX + code);
        if (own && own.key === (await sha256(key)) && (own.seen > now - LIVE_MS || (await this.live(own.source, now)) < MAX_PER_SOURCE)) {
          await this.storage.put(PREFIX + code, { ...own, session, protocol, seen: now });
          return { status: 200, body: { code, key } };
        }
      }
      if (!(await this.storage.getAlarm())) await this.storage.setAlarm(now + SWEEP_MS);
      const source = await this.source(ip);
      const all = await this.storage.list({ prefix: PREFIX });
      if ((await this.live(source, now, all)) >= MAX_PER_SOURCE || !this.opened.allow(source, now)) return { status: 429, body: { error: "too many codes from this address: try again later" } };
      if (all.size >= MAX_CODES) return { status: 503, body: { error: "every code is taken" } };
      let fresh;
      do fresh = this.drawn(open ? OPEN : HIDDEN); while (all.has(PREFIX + fresh));
      const secret = hex(random(24));
      await this.storage.put(PREFIX + fresh, { session, protocol, key: await sha256(secret), source, seen: now });
      return { status: 200, body: { code: fresh, key: secret } };
    });
  }

  async find(ip, body, now) {
    const network = networkOf(ip);
    const wrong = (misses, who) => (misses.hits.get(who) || []).filter((t) => t > now - MISS_WINDOW_MS).length;
    this.misses.sweep(now);
    this.networkMisses.sweep(now);
    if (wrong(this.misses, ip) >= MISSES || wrong(this.networkMisses, network) >= NETWORK_MISSES) return { status: 429, body: { error: "too many wrong codes: try again later" } };
    const c = valid(body?.code) ? await this.storage.get(PREFIX + body.code) : null;
    if (!c || c.seen <= now - LIVE_MS) {
      this.misses.allow(ip, now);
      this.networkMisses.allow(network, now);
      return { status: 404, body: { error: "no session has this code" } };
    }
    return { status: 200, body: { session: c.session, protocol: c.protocol } };
  }

  drop(body) {
    return this.locked(async () => {
      const c = valid(body?.code) ? await this.storage.get(PREFIX + body.code) : null;
      if (c && c.key === (await sha256(String(body.key)))) await this.storage.delete(PREFIX + body.code);
      return { status: 204 };
    });
  }

  sweep(now) {
    return this.locked(async () => {
      this.opened.sweep(now);
      let left = 0;
      for (const [k, c] of await this.storage.list({ prefix: PREFIX })) {
        if (c.seen <= now - LIVE_MS) await this.storage.delete(k);
        else left++;
      }
      if (left) await this.storage.setAlarm(now + SWEEP_MS);
      else await this.storage.delete("salt");
    });
  }
}
