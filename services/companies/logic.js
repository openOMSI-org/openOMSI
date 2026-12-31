// Who asks, and the company's rules (crates/omsi-company-wasm) called from here.

export const CLOCK_MS = 5 * 60 * 1000; // a request signed longer ago, or in the future, is refused
export const KEEP_MS = 365 * 24 * 3600 * 1000; // a company nobody opened for this long is deleted
export const MAX_BODY = 8 * 1024;

export class Refused extends Error {
  constructor(status, message) { super(message); this.status = status; }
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

export const dayOf = (now) => new Date(now).toISOString().slice(0, 10);

export function rulesOf(module) {
  const r = new WebAssembly.Instance(module, {}).exports;
  return (question) => {
    const asked = new TextEncoder().encode(JSON.stringify(question));
    const at = r.room(asked.length);
    new Uint8Array(r.memory.buffer, at, asked.length).set(asked);
    const told = BigInt.asUintN(64, r.ask(at, asked.length));
    const out = Number(told >> 32n), length = Number(told & 0xffffffffn);
    const text = new TextDecoder().decode(new Uint8Array(r.memory.buffer, out, length));
    r.done(out, length);
    const answer = JSON.parse(text);
    if (answer.refused) throw new Refused(409, answer.refused);
    return answer;
  };
}
