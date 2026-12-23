// The companies' address service's rules, apart from Cloudflare's runtime so that `node --test`
// can try them (logic.test.mjs). A company's owner, with the company open, says every minute
// where it can be reached (a tunnel's https address); a player with the invitation code asks
// where. The service knows the hash of the code, a public key and an address: no name, no
// member, no company. Who it really is that answers at the address is the joiner's check
// (omsi-company's `join`), not the service's.

export const TTL_MS = 3 * 60 * 1000; // an entry is forgotten this long after its last beat
export const MIN_BEAT_MS = 10 * 1000; // a beat faster than this is refused
export const SKEW_S = 5 * 60; // how far a signed time may be from the service's clock
export const MAX_ENTRIES = 5000;
export const MAX_PER_SOURCE = 5; // entries one address may hold at once
export const BEATS_PER_MINUTE = 20; // registrations and beats one address may make
export const RESOLVES_PER_MINUTE = 30; // lookups one address may make
export const MAX_BODY = 2 * 1024;

const HEX64 = /^[0-9a-f]{64}$/;
const HEX128 = /^[0-9a-f]{128}$/;

export const isHash = (v) => typeof v === "string" && HEX64.test(v);
export const isKey = (v) => typeof v === "string" && HEX64.test(v);

// A host name a tunnel gives (https, port 443, a real name: no address, no local name).
export function tunnelAddress(a) {
  if (typeof a !== "string" || a.length > 120) return null;
  let u;
  try { u = new URL(a); } catch { return null; }
  if (u.protocol !== "https:" || u.port !== "" || u.username || u.password || u.search || u.hash) return null;
  if (u.pathname !== "/") return null;
  const h = u.hostname.toLowerCase();
  if (!/^[a-z0-9]([a-z0-9-]*[a-z0-9])?(\.[a-z0-9]([a-z0-9-]*[a-z0-9])?)+$/.test(h)) return null;
  if (/^\d+(\.\d+)*$/.test(h) || h.endsWith(".local") || h.endsWith(".internal") || h.endsWith(".localhost") || h === "localhost") return null;
  return "https://" + h;
}

// What a signature covers: the purpose, a zero, the message (the same framing as omsi-company's
// `keys::framed`).
export function framed(purpose, message) {
  return new TextEncoder().encode("openOMSI company " + purpose + "\0" + message);
}

export function unhex(s) {
  const out = new Uint8Array(s.length / 2);
  for (let i = 0; i < out.length; i++) out[i] = parseInt(s.slice(2 * i, 2 * i + 2), 16);
  return out;
}

export function hex(bytes) {
  return [...bytes].map((b) => b.toString(16).padStart(2, "0")).join("");
}

// Whether `sig` is `key`'s Ed25519 signature of the framed message. (WebCrypto's "Ed25519", in
// Workers and in Node 20 and up.)
export async function verifies(key, purpose, message, sig, subtle = globalThis.crypto.subtle) {
  if (!isKey(key) || typeof sig !== "string" || !HEX128.test(sig)) return false;
  try {
    const k = await subtle.importKey("raw", unhex(key), { name: "Ed25519" }, false, ["verify"]);
    return await subtle.verify({ name: "Ed25519" }, k, unhex(sig), framed(purpose, message));
  } catch {
    return false;
  }
}

// The messages that are signed.
export const registerMessage = (hash, address, ts) => `${hash}|${address}|${ts}`;
export const unlistMessage = (hash, ts) => `${hash}|${ts}`;

// A time (seconds) the service takes for now, give or take SKEW_S.
export function fresh(ts, nowMs) {
  return Number.isInteger(ts) && Math.abs(ts - Math.floor(nowMs / 1000)) <= SKEW_S;
}

// Whom a sender counts as for the limits: the address, and for IPv6 the /64 it belongs to.
export function sourceKey(ip) {
  if (typeof ip !== "string" || !ip.includes(":")) return String(ip);
  const [head, tail = ""] = ip.toLowerCase().split("::");
  const a = head ? head.split(":") : [];
  const b = ip.includes("::") && tail ? tail.split(":") : [];
  const groups = ip.includes("::") ? [...a, ...Array(Math.max(0, 8 - a.length - b.length)).fill("0"), ...b] : a;
  return groups.slice(0, 4).map((g) => g.replace(/^0+(?=.)/, "")).join(":") + "::/64";
}

// A sliding window of events per key, in memory.
export class Limiter {
  constructor(max, windowMs) { this.max = max; this.windowMs = windowMs; this.hits = new Map(); }
  allow(key, now) {
    const list = (this.hits.get(key) || []).filter((t) => t > now - this.windowMs);
    if (list.length >= this.max) { this.hits.set(key, list); return false; }
    list.push(now);
    this.hits.set(key, list);
    return true;
  }
  sweep(now) {
    for (const [k, v] of this.hits) if (!v.some((t) => t > now - this.windowMs)) this.hits.delete(k);
  }
}

// The entries (one per code hash), in the Durable Object's storage as well as in memory: an
// object evicted from memory loses what it held there, so every change is written and the
// memory is only the copy the object reads from.
export const ENTRY_PREFIX = "entry:";
const REPLAY_PREFIX = "replay:";

export class EntryStore {
  constructor(storage) { this.storage = storage; this.map = new Map(); this.replay = new Map(); }
  async load() {
    this.map.clear();
    for (const e of (await this.storage.list({ prefix: ENTRY_PREFIX })).values()) this.map.set(e.hash, e);
    this.replay = await this.storage.list({ prefix: REPLAY_PREFIX });
  }
  get size() { return this.map.size; }
  get(hash) { return this.map.get(hash); }
  values() { return this.map.values(); }
  [Symbol.iterator]() { return this.map[Symbol.iterator](); }
  // Each state change is ONE storage transaction, and the memory copy follows only once it
  // has committed: a failure leaves storage and memory as they were, so a retry starts from
  // a state that has always been valid (an entry never lacks the replay record of the update
  // that made it, and a tombstone never outlives a failed delete).
  async commit(puts, deletes = []) {
    await this.storage.transaction(async (txn) => {
      for (const [key, value] of puts) await txn.put(key, value);
      for (const key of deletes) await txn.delete(key);
    });
  }
  // A registration (or beat): the entry and the signed time it carries, together.
  async register(e, ts, now) {
    const record = { ts, expires: now + SKEW_S * 2000 };
    await this.commit([[ENTRY_PREFIX + e.hash, e], [REPLAY_PREFIX + e.hash, record]]);
    this.map.set(e.hash, e);
    this.replay.set(REPLAY_PREFIX + e.hash, record);
  }
  // An unlisting: the entry's removal and the signed time that removed it, together.
  async unlist(hash, ts, now) {
    const record = { ts, expires: now + SKEW_S * 2000 };
    await this.commit([[REPLAY_PREFIX + hash, record]], [ENTRY_PREFIX + hash]);
    this.map.delete(hash);
    this.replay.set(REPLAY_PREFIX + hash, record);
  }
  // An entry that has run out, forgotten (nothing signed is recorded or lost by it).
  async expire(hash) {
    await this.commit([], [ENTRY_PREFIX + hash]);
    this.map.delete(hash);
  }
  lastSigned(hash) { return this.replay.get(REPLAY_PREFIX + hash)?.ts ?? 0; }
  async pruneSigned(now) {
    for (const [key, record] of this.replay) {
      if (record.expires < now) {
        await this.storage.delete(key);
        this.replay.delete(key);
      }
    }
  }
}

// The service itself, apart from the runtime: `register` (also the beat), `unlist`, `resolve`.
// `now` is a function so that a test sets the clock; `verify` checks signatures (WebCrypto).
export class Directory {
  constructor(store, { now = () => Date.now(), verify = verifies } = {}) {
    this.entries = store;
    this.now = now;
    this.verify = verify;
    this.beats = new Limiter(BEATS_PER_MINUTE, 60 * 1000);
    this.resolves = new Limiter(RESOLVES_PER_MINUTE, 60 * 1000);
    this.swept = 0;
    this.mutations = Promise.resolve();
  }

  // Serialize state checks with their storage writes. Signature verification stays outside
  // this queue; each mutation re-reads and validates the current state after verification.
  orderedMutation(fn) {
    const previous = this.mutations;
    let release;
    this.mutations = new Promise((resolve) => { release = resolve; });
    return previous.then(async () => {
      try {
        return await fn();
      } finally {
        release();
      }
    });
  }

  forget(now) {
    for (const [hash, e] of [...this.entries]) {
      if (e.beat < now - TTL_MS) {
        // Hide expired entries immediately for lookups, then persist the deletion in order.
        // A registration that commits first is rechecked and never removed by this cleanup.
        const gone = this.entries.get(hash);
        this.entries.map.delete(hash);
        this.orderedMutation(async () => {
          const current = this.entries.get(hash);
          if (!current || current.beat < now - TTL_MS) {
            try {
              await this.entries.expire(hash);
            } catch (e) {
              // (storage failed: the entry is still stored, and expired - it is only
              // hidden from lookups until the next pass, or the object's next load)
              if (gone && !this.entries.get(hash)) this.entries.map.set(hash, gone);
              throw e;
            }
          }
        }).catch(() => {});
      }
    }
    if (now - this.swept > 60000) {
      this.beats.sweep(now);
      this.resolves.sweep(now);
      this.orderedMutation(() => this.entries.pruneSigned(now)).catch(() => {});
      this.swept = now;
    }
  }

  // body: {hash, key, address, ts, sig}; `source` is the sender, as `sourceKey` makes it.
  async register(body, source) {
    const now = this.now();
    this.forget(now);
    if (!body || typeof body !== "object") return { status: 400, body: { error: "not a registration" } };
    const { hash, key, ts, sig } = body;
    const address = tunnelAddress(body.address);
    if (!isHash(hash) || !isKey(key) || !address) return { status: 400, body: { error: "not a registration" } };
    if (!fresh(ts, now)) return { status: 400, body: { error: "the clock is wrong: the time must be within 5 minutes of the service's" } };
    if (!this.beats.allow("b" + source, now)) return { status: 429, body: { error: "too many requests: try again later" } };
    if (!(await this.verify(key, "register.v1", registerMessage(hash, address, ts), sig))) return { status: 403, body: { error: "the signature does not hold" } };

    return this.orderedMutation(async () => {
      const old = this.entries.get(hash);
      // (a code is bound to the first key that registered it, for as long as the entry lives:
      // nobody else can move it)
      if (old && old.key !== key) return { status: 409, body: { error: "this code is taken" } };
      if (old && now - old.beat < MIN_BEAT_MS) return { status: 429, body: { error: "too fast: one beat a minute" } };
      if (ts <= this.entries.lastSigned(hash)) return { status: 409, body: { error: "the signed update is not newer" } };
      if (!old) {
        if ([...this.entries.values()].filter((e) => e.source === source).length >= MAX_PER_SOURCE) return { status: 429, body: { error: `at most ${MAX_PER_SOURCE} companies per address` } };
        if (this.entries.size >= MAX_ENTRIES) return { status: 503, body: { error: "the service is full" } };
      }
      await this.entries.register({ hash, key, address, source, ts, registered: old ? old.registered : now, beat: now }, ts, now);
      return { status: 200, body: { ttl: TTL_MS / 1000, interval: 60 } };
    });
  }

  async unlist(body) {
    const now = this.now();
    if (!body || typeof body !== "object") return { status: 400, body: { error: "not a request" } };
    const { hash, key, ts, sig } = body;
    if (!isHash(hash) || !isKey(key) || !fresh(ts, now)) return { status: 400, body: { error: "not a request" } };

    // Fast rejection is only an optimization. These checks must be repeated after signature
    // verification while holding the same ordered mutation queue as register().
    const before = this.entries.get(hash);
    if (!before || before.key !== key || ts <= this.entries.lastSigned(hash)) return { status: 204 };
    if (!(await this.verify(key, "unlist.v1", unlistMessage(hash, ts), sig))) return { status: 204 };

    await this.orderedMutation(async () => {
      const current = this.entries.get(hash);
      if (!current || current.key !== key || ts <= this.entries.lastSigned(hash)) return;
      await this.entries.unlist(hash, ts, now);
    });
    // (the same answer whatever there was: nobody learns which codes exist)
    return { status: 204 };
  }

  // Where a company is reached, by the hash of its code.
  resolve(hash, source) {
    const now = this.now();
    this.forget(now);
    if (!this.resolves.allow("r" + source, now)) return { status: 429, body: { error: "too many requests: try again later" } };
    if (!isHash(hash)) return { status: 404, body: { error: "no company is open with this code" } };
    const e = this.entries.get(hash);
    if (!e) return { status: 404, body: { error: "no company is open with this code" } };
    return { status: 200, body: { address: e.address } };
  }
}

// The JSON object of a request, read at most MAX_BODY bytes of it as they arrive (so a body
// without a Content-Length, or a chunked one, is cut as well); null when it is too big or
// is not a JSON object.
export async function bodyOf(request) {
  const declared = request.headers.get("content-length");
  if (declared && Number(declared) > MAX_BODY) return null;
  if (!request.body) return null;
  const reader = request.body.getReader();
  const chunks = [];
  let size = 0;
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      size += value.byteLength;
      if (size > MAX_BODY) {
        await reader.cancel();
        return null;
      }
      chunks.push(value);
    }
  } finally {
    reader.releaseLock();
  }
  const bytes = new Uint8Array(size);
  let offset = 0;
  for (const chunk of chunks) { bytes.set(chunk, offset); offset += chunk.byteLength; }
  try {
    const text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
    const b = JSON.parse(text);
    return b && typeof b === "object" && !Array.isArray(b) ? b : null;
  } catch {
    return null;
  }
}
