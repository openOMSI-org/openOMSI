// The server list's rules, apart from Cloudflare's runtime so that `node --test` can try them
// (logic.test.mjs): what a listing may say, which address it is reached at, how often a
// source may ask. The clients check everything they show again themselves (omsi-serverlist);
// this is the service's own first line against junk and abuse.

export const TTL_MS = 3 * 60 * 1000; // a listing is forgotten this long after its last heartbeat
export const MAX_TRIES = 9; // failed checks in a row before a server is told to wait (3 minutes of them)
export const GIVEN_UP_TTL_MS = 15 * 60 * 1000; // such a server asks again after 10 minutes: its listing is still there
export const MIN_BEAT_MS = 10 * 1000; // a heartbeat faster than this is refused
export const REVERIFY_MS = 30 * 60 * 1000; // the status page is read again this often
export const MAX_LISTINGS = 2000;
export const MAX_LISTED = 200; // a launcher reads no more (`MAX_ENTRIES` in crates/omsi-serverlist/src/client.rs)
export const MAX_PER_SOURCE = 3; // listings one address may hold at once
export const MAX_PER_NETWORK = 60; // the same for an IPv6 /48, which many customers of one provider may share
export const REGISTERS_PER_HOUR = 8; // registrations one address may make
export const MAX_ICON = 16 * 1024;
export const MAX_BODY = 32 * 1024;

const CONTROL = /[\u0000-\u001f\u007f-\u009f​-‏‪-‮⁠-⁤﻿]/;

// A text of a listing: cut to size, spaces folded; null when it holds hidden characters,
// an address or an invitation (a server list is no advertising board) or a term the operator
// blocks (`BLOCKED_TERMS`, comma separated, in the Worker's variables).
export function cleanText(v, max, blocked = []) {
  if (typeof v !== "string") return "";
  if (CONTROL.test(v)) return null;
  const t = v.split(/\s+/).filter(Boolean).join(" ").slice(0, max).toWellFormed(); // (the launcher refuses JSON with half an emoji)
  const low = t.toLowerCase();
  if (/(https?:|www\.|discord\.gg|t\.me\/|\.com\b|\.gg\b)/.test(low)) return null;
  if (blocked.some((b) => b && low.includes(b))) return null;
  return t;
}

export function blockedTerms(env) {
  return String((env && env.BLOCKED_TERMS) || "").toLowerCase().split(",").map((s) => s.trim()).filter(Boolean);
}

// A host name a tunnel gives (https, port 443, a real name: no address, no local name).
export function tunnelAddress(a) {
  if (typeof a !== "string" || a.length > 120) return null;
  let u;
  try { u = new URL(a); } catch { return null; }
  if (u.protocol !== "https:" || u.port !== "" || u.username || u.password || u.search || u.hash) return null;
  if (u.pathname !== "/" ) return null;
  const h = u.hostname.toLowerCase();
  if (!/^[a-z0-9]([a-z0-9-]*[a-z0-9])?(\.[a-z0-9]([a-z0-9-]*[a-z0-9])?)+$/.test(h)) return null;
  if (/^\d+(\.\d+)*$/.test(h) || h.endsWith(".local") || h.endsWith(".internal") || h.endsWith(".localhost") || h === "localhost") return null;
  return "https://" + h;
}

// IANA's special-purpose IPv4 blocks; 224.0.0.0/3 is multicast and everything above it.
const RESERVED_V4 = [["0.0.0.0", 8], ["10.0.0.0", 8], ["100.64.0.0", 10], ["127.0.0.0", 8], ["169.254.0.0", 16], ["172.16.0.0", 12], ["192.0.0.0", 24], ["192.0.2.0", 24], ["192.88.99.0", 24], ["192.168.0.0", 16], ["198.18.0.0", 15], ["198.51.100.0", 24], ["203.0.113.0", 24], ["224.0.0.0", 3]];
const v4Number = (a) => a.split(".").reduce((n, o) => n * 256 + Number(o), 0);

// Whether an address is one of the public internet's: the only kind the service connects to.
export function publicIp(ip) {
  if (typeof ip !== "string") return false;
  if (/^\d{1,3}(\.\d{1,3}){3}$/.test(ip)) {
    // (a leading zero reads as octal to some)
    if (ip.split(".").some((o) => o !== String(Number(o)) || Number(o) > 255)) return false;
    const n = v4Number(ip);
    return !RESERVED_V4.some(([base, bits]) => n >>> (32 - bits) === v4Number(base) >>> (32 - bits));
  }
  if (!/^[0-9a-f]*:[0-9a-f:]*$/i.test(ip)) return false;
  try { new URL(`http://[${ip}]`); } catch { return false; }
  // global unicast (2000::/3) only: loopback, link-local, IPv4-mapped, NAT64 and the rest lie outside it
  const [a, b = 0] = ip.split(":").map((g) => parseInt(g || "0", 16));
  return (a & 0xe000) === 0x2000 && !(a === 0x2001 && (b < 0x200 || b === 0xdb8)) && a !== 0x2002 && a !== 0x3ffe && !(a === 0x3fff && b < 0x1000);
}

// The address a listing is joined at: its tunnel, else the sender's own address with the web
// port it names (the service never reaches an address anybody else chose).
export function listingAddress(body, senderIp) {
  const t = tunnelAddress(body.address);
  if (t) return t;
  const port = Number(body.web_port);
  if (!Number.isInteger(port) || port < 1024 || port > 65535) return null;
  if (!publicIp(senderIp)) return null;
  return senderIp.includes(":") ? `http://[${senderIp.toLowerCase()}]:${port}` : `http://${senderIp}:${port}`;
}

// The listing a registration asks for, checked; { error } when it is refused.
export function checkRegistration(b, senderIp, env) {
  if (!b || typeof b !== "object") return { error: "not a registration" };
  const blocked = blockedTerms(env);
  const name = cleanText(b.name, 48, blocked);
  if (name === null || !name) return { error: "the server's name is not allowed in the list (no addresses, invitations, hidden characters or blocked words): change `name` in server.cfg" };
  const motd = cleanText(b.motd ?? "", 120, blocked);
  if (motd === null) return { error: "the server's message is not allowed in the list: change `motd` in server.cfg" };
  const map = cleanText(b.map ?? "", 120);
  const address = listingAddress(b, senderIp);
  if (!address) return { error: "no address to list: the server needs its tunnel, or a public address and a web_port from 1024 up" };
  const max_players = Math.max(0, Math.min(1000, Number.isFinite(Number(b.max_players)) ? Math.trunc(Number(b.max_players)) : 0));
  const protocol = Math.max(0, Math.min(1000, Number.isFinite(Number(b.protocol)) ? Math.trunc(Number(b.protocol)) : 0));
  const version = cleanText(b.version ?? "", 40) ?? "";
  return { listing: { name, motd, map: map ?? "", address, max_players, protocol, version } };
}

// A PNG icon sent as base64: small, really a PNG, no bigger than 64x64.
export function checkIcon(b64) {
  if (typeof b64 !== "string" || !b64 || b64.length > Math.ceil(MAX_ICON * 4 / 3) + 8 || !/^[A-Za-z0-9+/]+={0,2}$/.test(b64)) return null;
  let bin;
  try { bin = atob(b64); } catch { return null; }
  if (bin.length > MAX_ICON || bin.length < 33 || !bin.startsWith("\x89PNG\r\n\x1a\n") || bin.slice(12, 16) !== "IHDR") return null;
  const be = (i) => (bin.charCodeAt(i) << 24 | bin.charCodeAt(i + 1) << 16 | bin.charCodeAt(i + 2) << 8 | bin.charCodeAt(i + 3)) >>> 0;
  const w = be(16), h = be(20);
  if (w < 1 || h < 1 || w > 64 || h > 64) return null;
  return b64;
}

// A text as a listing keeps it: spaces folded, cut to size (what `cleanText` does before it
// looks for anything else).
export function foldText(v, max) {
  return typeof v === "string" ? v.split(/\s+/).filter(Boolean).join(" ").slice(0, max).toWellFormed() : "";
}

// What the status page of a server must say for it to be listed: the challenge, and the name
// (as the listing has it: the page says it as `server.cfg` does, long or with double spaces).
export function statusProves(status, challenge, name) {
  return !!status && typeof status === "object" && status.list_challenge === challenge && foldText(status.name, 48) === name;
}

export const STATUS_TIMEOUT_MS = 5000;
export const MAX_STATUS = 64 * 1024;
const MAX_STATUS_HEAD = 8 * 1024;

const cutShort = () => new Error("the status page was cut short");

function unchunk(s) {
  let out = "";
  for (let at = 0; ;) {
    const eol = s.indexOf("\r\n", at);
    const size = eol < 0 ? null : /^([0-9a-f]+)[ \t]*(;|$)/i.exec(s.slice(at, eol));
    if (!size) throw cutShort();
    const n = parseInt(size[1], 16);
    if (n === 0) return out;
    const end = eol + 2 + n;
    if (s.slice(end, end + 2) !== "\r\n") throw cutShort();
    out += s.slice(eol + 2, end);
    at = end + 2;
  }
}

// The body of a whole HTTP/1.x answer (bytes), when it is a 200.
export function statusBody(bytes) {
  // (one character a byte, so that lengths count bytes)
  const raw = Array.from(bytes, (b) => String.fromCharCode(b)).join("");
  const code = /^HTTP\/1\.[01] (\d{3})[ \r]/.exec(raw);
  const end = raw.indexOf("\r\n\r\n");
  if (!code || end < 0) throw new Error("the status page gave no HTTP answer");
  if (code[1] !== "200") throw new Error("the status page answered " + code[1]);
  const head = raw.slice(0, end).toLowerCase();
  let body = raw.slice(end + 4);
  if (/\r\ntransfer-encoding:[^\r]*chunked/.test(head)) body = unchunk(body);
  else {
    const length = /\r\ncontent-length:[ \t]*(\d+)/.exec(head);
    if (length) {
      if (body.length < Number(length[1])) throw cutShort();
      body = body.slice(0, Number(length[1]));
    }
  }
  if (body.length > MAX_STATUS) throw new Error("the status page is too big");
  return new TextDecoder().decode(Uint8Array.from(body, (c) => c.charCodeAt(0)));
}

// `GET /status` of a server listed by its own IP address, over a TCP socket (`connect` of
// `cloudflare:sockets`): the Worker's `fetch()` refuses an address without a host name.
export async function readStatus(connect, address, ms = STATUS_TIMEOUT_MS) {
  const u = new URL(address);
  const port = Number(u.port);
  if (u.protocol !== "http:" || port < 1024 || !publicIp(u.hostname.replace(/^\[|\]$/g, ""))) throw new Error("not a public address and port");
  const socket = connect({ hostname: u.hostname, port });
  socket.opened?.catch(() => {});
  socket.closed?.catch(() => {});
  const exchange = async () => {
    const writer = socket.writable.getWriter();
    await writer.write(new TextEncoder().encode(`GET /status HTTP/1.1\r\nHost: ${u.host}\r\nUser-Agent: openOMSI-serverlist/1\r\nConnection: close\r\n\r\n`));
    const reader = socket.readable.getReader();
    const parts = [];
    let size = 0, head = "", whole = Infinity;
    while (size < whole) {
      const { value, done } = await reader.read();
      if (done) break;
      size += value.length;
      if (size > MAX_STATUS + MAX_STATUS_HEAD) throw new Error("the status page is too big");
      parts.push(value);
      // (something in front of the server may leave the connection open after its answer)
      if (whole === Infinity && head.length < MAX_STATUS_HEAD) {
        head += String.fromCharCode(...value.subarray(0, MAX_STATUS_HEAD));
        const end = head.indexOf("\r\n\r\n");
        const length = end < 0 ? null : /\r\ncontent-length:[ \t]*(\d+)/i.exec(head.slice(0, end));
        if (length) whole = end + 4 + Number(length[1]);
      }
    }
    return statusBody(new Uint8Array(await new Blob(parts).arrayBuffer()));
  };
  let timer;
  const late = new Promise((_, fail) => { timer = setTimeout(() => fail(new Error("timed out")), ms); });
  try {
    return await Promise.race([exchange(), late]);
  } finally {
    clearTimeout(timer);
    socket.close().catch(() => {});
  }
}

// Whom a sender counts as for the limits: the address, and for IPv6 the /64 it belongs to (one
// customer holds a whole /64, and a limit per /128 is no limit).
export function sourceKey(ip) {
  if (typeof ip !== "string" || !ip.includes(":")) return String(ip);
  const [head, tail = ""] = ip.toLowerCase().split("::");
  const a = head ? head.split(":") : [];
  const b = ip.includes("::") && tail ? tail.split(":") : [];
  const groups = ip.includes("::") ? [...a, ...Array(Math.max(0, 8 - a.length - b.length)).fill("0"), ...b] : a;
  return groups.slice(0, 4).map((g) => g.replace(/^0+(?=.)/, "")).join(":") + "::/64";
}

// The /48 around an IPv6 source of `sourceKey`; an IPv4 address is a network of its own.
export const networkOf = (source) => (source.endsWith("::/64") ? source.split(":").slice(0, 3).join(":") + "::/48" : source);

// The listings the list shows, most players first. When there are more than a launcher reads, the
// first of each network comes before the second of any.
export function shown(listings) {
  const all = [...listings].filter((l) => l.verified).sort((a, b) => b.players - a.players || a.name.localeCompare(b.name));
  if (all.length <= MAX_LISTED) return all;
  const held = new Map(), turn = new Map();
  for (const l of all) {
    const network = l.network ?? l.source; // (a listing stored before `network`)
    turn.set(l, held.get(network) ?? 0);
    held.set(network, turn.get(l) + 1);
  }
  const kept = new Set([...all].sort((a, b) => turn.get(a) - turn.get(b)).slice(0, MAX_LISTED));
  return all.filter((l) => kept.has(l));
}

// The listings, in the Durable Object's storage as well as in memory. Cloudflare may evict an
// object from memory between requests (when idle, on a deploy, when it moves the object), and
// its memory goes with it: kept in memory alone, a server's listing was forgotten between
// two heartbeats and it was listed only from its re-registration to the next beat (#4165). Every change is written; the
// memory is only the copy the object reads from.
export const LISTING_PREFIX = "listing:";

export class ListingStore {
  constructor(storage) { this.storage = storage; this.map = new Map(); }
  // (once, when the object starts or wakes)
  async load() {
    this.map.clear();
    for (const l of (await this.storage.list({ prefix: LISTING_PREFIX })).values()) this.map.set(l.id, l);
  }
  get size() { return this.map.size; }
  get(id) { return this.map.get(id); }
  values() { return this.map.values(); }
  [Symbol.iterator]() { return this.map[Symbol.iterator](); }
  save(l) { this.map.set(l.id, l); return this.storage.put(LISTING_PREFIX + l.id, l); }
  delete(id) { this.map.delete(id); return this.storage.delete(LISTING_PREFIX + id); }
}

// A server the service cannot reach: the game waits 10 minutes after a refusal, 20 s otherwise.
export const givenUp = (l) => !l.verified && (l.tries || 0) >= MAX_TRIES;
export const expired = (l, now) => l.beat < now - (givenUp(l) ? GIVEN_UP_TTL_MS : TTL_MS);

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

export function hex(bytes) {
  return [...bytes].map((b) => b.toString(16).padStart(2, "0")).join("");
}
