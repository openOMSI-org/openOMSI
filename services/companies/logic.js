// Who asks, and the company's rules (crates/omsi-company-wasm) called from here.

export const CLOCK_MS = 5 * 60 * 1000; // a request signed longer ago, or in the future, is refused
export const KEEP_MS = 365 * 24 * 3600 * 1000; // a company nobody opened for this long is deleted
export const MAX_BODY = 256 * 1024; // the lines of a big map
export const MAX_FILE = 2 * 1024 * 1024; // a company from its file; the service keeps no bigger one

export class Refused extends Error {
  // `gone`: the company is no longer there for who asks.
  constructor(status, message, gone) { super(message); this.status = status; this.gone = gone; }
}

const hex = (b) => [...new Uint8Array(b)].map((x) => x.toString(16).padStart(2, "0")).join("");
export const sha256 = async (text) => hex(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text)));

const encode = (bytes) => btoa(String.fromCharCode(...bytes)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
function decode(text, length) {
  if (typeof text !== "string" || !/^[\w-]{1,100}$/.test(text)) return null;
  let bytes;
  try { bytes = Uint8Array.from(atob(text.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0)); } catch { return null; }
  // (the last letter has spare bits: only one way to write a key, or one player would be several members)
  return bytes.length === length && encode(bytes) === text ? bytes : null;
}

export const signedText = async (path, time, body) => `openomsi-company 1\n${path}\n${time}\n${await sha256(body)}`;

// The player's public key, which is their id, once their signature of this very request holds.
export async function whoAsks(headers, path, body, now) {
  const id = headers.get("X-Key"), time = Number(headers.get("X-Time"));
  const key = decode(id, 32), sign = decode(headers.get("X-Sign"), 64);
  if (!key || !sign || !Number.isSafeInteger(time)) throw new Refused(401, "This request is not signed.");
  if (Math.abs(now - time) > CLOCK_MS) throw new Refused(401, "The clock of this computer is wrong.");
  let good = false;
  try {
    const k = await crypto.subtle.importKey("raw", key, { name: "Ed25519" }, false, ["verify"]);
    good = await crypto.subtle.verify("Ed25519", k, sign, new TextEncoder().encode(await signedText(path, time, body)));
  } catch {}
  if (!good) throw new Refused(401, "This request is not signed.");
  return id;
}

// The number of a new company: the same one when its founder's request comes twice.
export const companyId = async (by, nonce) => {
  if (typeof nonce !== "string" || !/^[\w-]{16,64}$/.test(nonce)) throw new Refused(400, "The order has no number");
  return (await sha256(`${by}|${nonce}`)).slice(0, 32);
};

const sealKey = (secret) => crypto.subtle.importKey("raw", new TextEncoder().encode(secret), { name: "HMAC", hash: "SHA-256" }, false, ["sign", "verify"]);

// A company as a file: only what this service wrote itself is ever read back.
// `from` is the company it was first saved from, so that one closed for what it is does not come back.
export async function sealed(secret, from, company, now) {
  if (!secret) throw new Refused(503, "Companies cannot be saved at the moment.");
  const saved = JSON.stringify({ from, at: now, company });
  const seal = await crypto.subtle.sign("HMAC", await sealKey(secret), new TextEncoder().encode(saved));
  const file = { format: "openomsi-shared-company", saved, seal: encode(new Uint8Array(seal)) };
  // (with room for what is sent along with it)
  if (new TextEncoder().encode(JSON.stringify(file)).length > MAX_FILE - 2000) throw new Refused(413, "Companies cannot be saved at the moment.");
  return file;
}

export async function unsealed(secret, file) {
  if (!secret) throw new Refused(503, "Companies cannot be saved at the moment.");
  const seal = decode(file?.seal, 32);
  const good = seal && typeof file.saved === "string" && (await crypto.subtle.verify("HMAC", await sealKey(secret), seal, new TextEncoder().encode(file.saved)));
  if (!good) throw new Refused(400, "This file is not a saved company, or it was changed.");
  return JSON.parse(file.saved);
}

// The same letters can be written in several ways that look alike (an accent of its own, wide letters).
export const oneSpelling = (name) => (typeof name === "string" ? name.normalize("NFKC") : name);

export const dayOf = (now) => new Date(now).toISOString().slice(0, 10);

// 53 bits, the most a JSON number keeps: with fewer, the seed could be found by trying them all.
export const newSeed = () => {
  const [high, low] = crypto.getRandomValues(new Uint32Array(2));
  return (high >>> 11) * 2 ** 32 + low;
};

// `start` gives the exports of a new instance of rules.wasm.
export function rulesOf(start) {
  let r = null;
  return (question) => {
    let answer;
    try {
      r ??= start();
      const asked = new TextEncoder().encode(JSON.stringify(question));
      const at = r.room(asked.length);
      new Uint8Array(r.memory.buffer, at, asked.length).set(asked);
      const told = BigInt.asUintN(64, r.ask(at, asked.length));
      const out = Number(told >> 32n), length = Number(told & 0xffffffffn);
      answer = JSON.parse(new TextDecoder().decode(new Uint8Array(r.memory.buffer, out, length)));
      r.done(out, length);
    } catch (e) {
      r = null; // (stopped half way, its memory is not to be trusted)
      throw e;
    }
    if (answer.refused) throw new Refused(409, answer.refused);
    return answer;
  };
}

// How often an address did something today. It is kept as a hash with a key of the day, and both
// are deleted with the day.
export class Counts {
  constructor(sql) {
    this.sql = sql;
    sql.exec("CREATE TABLE IF NOT EXISTS days (day TEXT PRIMARY KEY, key TEXT NOT NULL)");
    this.#counts();
  }

  // (without a rowid, which would keep the order the addresses came in)
  #counts() {
    this.sql.exec("CREATE TABLE IF NOT EXISTS counts (who TEXT PRIMARY KEY, n INTEGER NOT NULL) WITHOUT ROWID");
  }

  #key(day) {
    const kept = this.sql.exec("SELECT day, key FROM days").toArray()[0];
    if (kept?.day === day) return kept.key;
    this.clear();
    const key = crypto.randomUUID();
    this.sql.exec("INSERT INTO days VALUES (?, ?)", day, key);
    return key;
  }

  async allow(what, source, max, now) {
    const day = dayOf(now);
    const who = await sha256(`${this.#key(day)}|${what}|${source}`);
    const n = this.sql.exec("SELECT n FROM counts WHERE who = ?", who).toArray()[0]?.n ?? 0;
    if (n >= max) return false;
    this.sql.exec("INSERT OR REPLACE INTO counts VALUES (?, ?)", who, n + 1);
    return true;
  }

  // Whether counts of today are left.
  sweep(now) {
    if (this.sql.exec("SELECT day FROM days").toArray()[0]?.day === dayOf(now)) return true;
    this.clear();
    return false;
  }

  clear() {
    this.sql.exec("DELETE FROM days");
    // (made again: one of an older version had a rowid)
    this.sql.exec("DROP TABLE counts");
    this.#counts();
  }
}
