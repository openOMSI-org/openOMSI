// node --test services/companies
import test from "node:test";
import assert from "node:assert/strict";
import { subtle } from "node:crypto";
import { bodyOf, MAX_BODY, tunnelAddress, framed, hex, unhex, verifies, fresh, sourceKey, Limiter, Directory, EntryStore, registerMessage, unlistMessage, TTL_MS, MIN_BEAT_MS, MAX_PER_SOURCE, MAX_ENTRIES } from "./logic.js";

// A vector made by omsi-company (Rust, ed25519-dalek): the key of seed 01 x 32 signed the
// purpose "register.v1" and the message "hello". The same framing and the same signature check
// on both sides is what the joiners' and the owners' computers rely on.
const RUST_KEY = "8a88e3dd7409f195fd52db2d3cba5d72ca6709bf1d94121bf3748801b40f6f5c";
const RUST_SIG = "1c7683cb2b68f604d1b7a7b1b1a7800c09b4a8cffe50e256ec7c06e479665e741962bc01e1c6d21001298acf36d791a5c544ad990ff4a377bbbe39d00f12f503";

class Memory {
  constructor() { this.data = new Map(); }
  async list({ prefix }) { return new Map([...this.data].filter(([k]) => k.startsWith(prefix))); }
  async put(k, v) { this.data.set(k, structuredClone(v)); }
  async delete(k) { this.data.delete(k); }
  // Like a Durable Object's: the writes of one transaction land together or not at all.
  // `failAfter` = n makes the transaction throw after n of its writes, to try a failure
  // in the middle of a state change.
  async transaction(fn) {
    const staged = new Map(this.data);
    let writes = 0;
    const step = () => {
      if (this.failAfter !== undefined && writes++ >= this.failAfter) {
        this.failAfter = undefined;
        throw new Error("storage failed");
      }
    };
    const txn = {
      put: async (k, v) => { step(); staged.set(k, structuredClone(v)); },
      delete: async (k) => { step(); staged.delete(k); },
    };
    await fn(txn);
    this.data = staged;
  }
}

async function newKey() {
  const pair = await subtle.generateKey({ name: "Ed25519" }, true, ["sign", "verify"]);
  const pub = hex(new Uint8Array(await subtle.exportKey("raw", pair.publicKey)));
  const sign = async (purpose, message) => hex(new Uint8Array(await subtle.sign({ name: "Ed25519" }, pair.privateKey, framed(purpose, message))));
  return { pub, sign };
}

const HASH = "a".repeat(64);
const ADDR = "https://abc-def.trycloudflare.com";

function service(start = 1_700_000_000_000) {
  const clock = { t: start };
  const dir = new Directory(new EntryStore(new Memory()), { now: () => clock.t });
  return { dir, clock };
}

async function register(dir, clock, k, { hash = HASH, address = ADDR, source = "1.2.3.4", ts } = {}) {
  ts = ts ?? Math.floor(clock.t / 1000);
  const sig = await k.sign("register.v1", registerMessage(hash, address, ts));
  return dir.register({ hash, key: k.pub, address, ts, sig }, source);
}

test("a signature made by the Rust side verifies here, and only for what it signed", async () => {
  assert.equal(await verifies(RUST_KEY, "register.v1", "hello", RUST_SIG), true);
  assert.equal(await verifies(RUST_KEY, "unlist.v1", "hello", RUST_SIG), false);
  assert.equal(await verifies(RUST_KEY, "register.v1", "hellp", RUST_SIG), false);
  assert.equal(await verifies("0".repeat(64), "register.v1", "hello", RUST_SIG), false);
  assert.equal(await verifies(RUST_KEY, "register.v1", "hello", "00" + RUST_SIG.slice(2)), false);
  assert.equal(await verifies(RUST_KEY, "register.v1", "hello", "abcd"), false);
  assert.equal(await verifies("zz", "register.v1", "hello", RUST_SIG), false);
  assert.equal(await verifies(RUST_KEY, "register.v1", "hello", 5), false);
});

test("hex goes both ways and the framing is the purpose, a zero, the message", () => {
  assert.equal(hex(unhex("00ff10")), "00ff10");
  assert.deepEqual([...framed("p", "m")], [...new TextEncoder().encode("openOMSI company p\0m")]);
});

test("a tunnel address is a plain https host name", () => {
  assert.equal(tunnelAddress("https://abc-def.trycloudflare.com"), "https://abc-def.trycloudflare.com");
  assert.equal(tunnelAddress("https://ABC.trycloudflare.com/"), "https://abc.trycloudflare.com");
  for (const bad of ["http://abc.example.org", "https://127.0.0.1", "https://localhost", "https://a.local", "https://x.example.org:8443", "https://user@x.example.org", "https://x.example.org/path", "https://x.example.org/?a=1", "javascript:alert(1)", "", "https://nodots", 5, null]) {
    assert.equal(tunnelAddress(bad), null, String(bad));
  }
});

test("a time is fresh within five minutes", () => {
  const now = 1_700_000_000_000;
  assert.equal(fresh(1_700_000_000, now), true);
  assert.equal(fresh(1_700_000_000 + 299, now), true);
  assert.equal(fresh(1_700_000_000 - 301, now), false);
  assert.equal(fresh(1_700_000_000 + 301, now), false);
  assert.equal(fresh("1700000000", now), false);
  assert.equal(fresh(1.5, now), false);
});

test("a source is the address, an IPv6 one the /64", () => {
  assert.equal(sourceKey("1.2.3.4"), "1.2.3.4");
  assert.equal(sourceKey("2001:db8:1:2:3:4:5:6"), "2001:db8:1:2::/64");
  assert.equal(sourceKey("2001:db8::1"), "2001:db8:0:0::/64");
});

test("the limiter counts a window", () => {
  const l = new Limiter(2, 1000);
  assert.equal(l.allow("a", 0), true);
  assert.equal(l.allow("a", 10), true);
  assert.equal(l.allow("a", 20), false);
  assert.equal(l.allow("b", 20), true);
  assert.equal(l.allow("a", 1500), true);
  l.sweep(5000);
  assert.equal(l.hits.size, 0);
});

test("an owner registers and a player resolves the hash to the address, and only that", async () => {
  const { dir, clock } = service();
  const k = await newKey();
  const r = await register(dir, clock, k);
  assert.deepEqual(r, { status: 200, body: { ttl: 180, interval: 60 } });
  const got = dir.resolve(HASH, "9.9.9.9");
  assert.deepEqual(got, { status: 200, body: { address: ADDR } });
  assert.deepEqual(Object.keys(got.body), ["address"]);
  assert.equal(dir.resolve("b".repeat(64), "9.9.9.9").status, 404);
  assert.equal(dir.resolve("nothex", "9.9.9.9").status, 404);
});

test("a registration needs the signature of the key it names, made now, for this address", async () => {
  const { dir, clock } = service();
  const k = await newKey(), other = await newKey();
  const ts = Math.floor(clock.t / 1000);
  const good = await k.sign("register.v1", registerMessage(HASH, ADDR, ts));
  // signed by another key
  assert.equal((await dir.register({ hash: HASH, key: other.pub, address: ADDR, ts, sig: good }, "s")).status, 403);
  // another address than the one signed
  assert.equal((await dir.register({ hash: HASH, key: k.pub, address: "https://evil.example.org", ts, sig: good }, "s")).status, 403);
  // another purpose
  const wrongPurpose = await k.sign("unlist.v1", registerMessage(HASH, ADDR, ts));
  assert.equal((await dir.register({ hash: HASH, key: k.pub, address: ADDR, ts, sig: wrongPurpose }, "s")).status, 403);
  // an old time
  const old = ts - 3600;
  const oldSig = await k.sign("register.v1", registerMessage(HASH, ADDR, old));
  assert.equal((await dir.register({ hash: HASH, key: k.pub, address: ADDR, ts: old, sig: oldSig }, "s")).status, 400);
  // not a registration
  for (const b of [null, {}, { hash: "x" }, { hash: HASH, key: k.pub, address: "http://a.example.org", ts, sig: good }, { hash: HASH, key: "zz", address: ADDR, ts, sig: good }]) {
    assert.equal((await dir.register(b, "s")).status, 400);
  }
  assert.equal(dir.resolve(HASH, "x").status, 404);
});

test("a code stays with the first key that registered it", async () => {
  const { dir, clock } = service();
  const k = await newKey(), squatter = await newKey();
  await register(dir, clock, k);
  clock.t += MIN_BEAT_MS + 1;
  assert.equal((await register(dir, clock, squatter, { address: "https://evil.example.org" })).status, 409);
  assert.equal(dir.resolve(HASH, "x").body.address, ADDR);
  // the owner moves it with their own signature (a new tunnel)
  const r = await register(dir, clock, k, { address: "https://new-one.trycloudflare.com" });
  assert.equal(r.status, 200);
  assert.equal(dir.resolve(HASH, "x").body.address, "https://new-one.trycloudflare.com");
});

test("a beat is once in ten seconds and an entry lives three minutes past it", async () => {
  const { dir, clock } = service();
  const k = await newKey();
  assert.equal((await register(dir, clock, k)).status, 200);
  assert.equal((await register(dir, clock, k)).status, 429);
  clock.t += MIN_BEAT_MS + 1;
  assert.equal((await register(dir, clock, k)).status, 200);
  clock.t += TTL_MS - 1000;
  assert.equal(dir.resolve(HASH, "x").status, 200);
  clock.t += 2000;
  assert.equal(dir.resolve(HASH, "x").status, 404);
  // after it is forgotten the code can be registered again, by anybody who signs
  const other = await newKey();
  assert.equal((await register(dir, clock, other)).status, 200);
});

test("only the owner unlists, and the answer never says whether there was an entry", async () => {
  const { dir, clock } = service();
  const k = await newKey(), other = await newKey();
  await register(dir, clock, k);
  const ts = Math.floor(clock.t / 1000) + 1;
  const bad = await other.sign("unlist.v1", unlistMessage(HASH, ts));
  assert.deepEqual(await dir.unlist({ hash: HASH, key: other.pub, ts, sig: bad }), { status: 204 });
  assert.equal(dir.resolve(HASH, "x").status, 200);
  const wrongPurpose = await k.sign("register.v1", unlistMessage(HASH, ts));
  assert.deepEqual(await dir.unlist({ hash: HASH, key: k.pub, ts, sig: wrongPurpose }), { status: 204 });
  assert.equal(dir.resolve(HASH, "x").status, 200);
  const good = await k.sign("unlist.v1", unlistMessage(HASH, ts));
  assert.deepEqual(await dir.unlist({ hash: HASH, key: k.pub, ts, sig: good }), { status: 204 });
  assert.equal(dir.resolve(HASH, "x").status, 404);
  assert.deepEqual(await dir.unlist({ hash: "c".repeat(64), key: k.pub, ts, sig: good }), { status: 204 });
  assert.equal((await dir.unlist(null)).status, 400);
  assert.equal((await dir.unlist({ hash: "x" })).status, 400);
});

test("an older unlist cannot remove a newer registration while its signature is being checked", async () => {
  const storage = new Memory();
  const clock = { t: 1_700_000_000_000 };
  const key = await newKey();
  let enteredUnlist;
  let releaseUnlist;
  const unlistStarted = new Promise((resolve) => { enteredUnlist = resolve; });
  const paused = new Promise((resolve) => { releaseUnlist = resolve; });
  const dir = new Directory(new EntryStore(storage), {
    now: () => clock.t,
    verify: async (...args) => {
      if (args[1] === "unlist.v1") {
        enteredUnlist();
        await paused;
      }
      return verifies(...args);
    },
  });

  const firstTs = Math.floor(clock.t / 1000);
  assert.equal((await register(dir, clock, key)).status, 200);
  const olderUnlistTs = firstTs + 1;
  const sig = await key.sign("unlist.v1", unlistMessage(HASH, olderUnlistTs));
  const pendingUnlist = dir.unlist({ hash: HASH, key: key.pub, ts: olderUnlistTs, sig });
  await unlistStarted;

  // The owner sends a newer address while the older unlist is still verifying.
  clock.t += MIN_BEAT_MS;
  const newerTs = Math.floor(clock.t / 1000);
  const newerAddress = "https://new-address.trycloudflare.com";
  assert.ok(newerTs > olderUnlistTs);
  assert.equal((await register(dir, clock, key, { address: newerAddress, ts: newerTs })).status, 200);

  releaseUnlist();
  assert.equal((await pendingUnlist).status, 204);
  assert.deepEqual(dir.resolve(HASH, "lookup"), { status: 200, body: { address: newerAddress } });
});

test("signed updates stay ordered after unlisting and object reload", async () => {
  const storage = new Memory();
  const clock = { t: 1_700_000_000_000 };
  const key = await newKey();
  const first = new Directory(new EntryStore(storage), { now: () => clock.t });
  const firstTs = Math.floor(clock.t / 1000);
  assert.equal((await register(first, clock, key)).status, 200);
  const unlistTs = firstTs + 1;
  const sig = await key.sign("unlist.v1", unlistMessage(HASH, unlistTs));
  assert.equal((await first.unlist({ hash: HASH, key: key.pub, ts: unlistTs, sig })).status, 204);
  const restored = new EntryStore(storage);
  await restored.load();
  const second = new Directory(restored, { now: () => clock.t });
  assert.equal((await register(second, clock, key, { ts: firstTs })).status, 409);
  assert.equal((await register(second, clock, key, { ts: unlistTs })).status, 409);
  assert.equal((await register(second, clock, key, { ts: unlistTs + 1 })).status, 200);
});

test("limits: an address holds a few companies, lookups are rationed, the service has a size", async () => {
  const { dir, clock } = service();
  const k = await newKey();
  for (let i = 0; i < MAX_PER_SOURCE; i++) {
    assert.equal((await register(dir, clock, k, { hash: String(i).repeat(64) })).status, 200);
  }
  assert.equal((await register(dir, clock, k, { hash: "f".repeat(64) })).status, 429);
  // another address is not held to this one's count
  assert.equal((await register(dir, clock, k, { hash: "f".repeat(64), source: "5.6.7.8" })).status, 200);
  for (let i = 0; i < 30; i++) dir.resolve(HASH, "9.9.9.9");
  assert.equal(dir.resolve(HASH, "9.9.9.9").status, 429);
  assert.equal(dir.resolve(HASH, "8.8.8.8").status, 404);
  const full = new Directory(new EntryStore(new Memory()), { now: () => clock.t });
  for (let i = 0; i < MAX_ENTRIES; i++) full.entries.map.set(i.toString(16).padStart(64, "0"), { hash: i.toString(16).padStart(64, "0"), key: k.pub, address: ADDR, source: "s" + i, beat: clock.t });
  assert.equal((await register(full, clock, k, { hash: "e".repeat(64), source: "new" })).status, 503);
});

test("the entries survive the object being evicted from memory", async () => {
  const storage = new Memory();
  const clock = { t: 1_700_000_000_000 };
  const first = new Directory(new EntryStore(storage), { now: () => clock.t });
  const k = await newKey();
  await register(first, clock, k);
  const store = new EntryStore(storage);
  await store.load();
  const second = new Directory(store, { now: () => clock.t });
  assert.deepEqual(second.resolve(HASH, "x"), { status: 200, body: { address: ADDR } });
});

test("a body is read up to its limit as it arrives, with or without a length", async () => {
  const enc = new TextEncoder();
  const stream = (chunks) => new ReadableStream({ start(c) { for (const x of chunks) c.enqueue(enc.encode(x)); c.close(); } });
  const req = (body, headers = {}) => ({ headers: new Headers(headers), body });
  assert.deepEqual(await bodyOf(req(stream(['{"a":', "1}"]))), { a: 1 });
  // chunked and no Content-Length: the limit is still enforced while reading
  const big = ["x".repeat(MAX_BODY / 2), "x".repeat(MAX_BODY / 2), "x"];
  let pulled = 0;
  const endless = new ReadableStream({ pull(c) { pulled++; c.enqueue(enc.encode("x".repeat(1024))); } });
  assert.equal(await bodyOf(req(endless)), null);
  assert.ok(pulled <= MAX_BODY / 1024 + 2, "it stopped reading soon after the limit");
  assert.equal(await bodyOf(req(stream(big))), null);
  // a Content-Length that lies low does not let more through
  assert.equal(await bodyOf(req(stream(big), { "content-length": "10" })), null);
  // a Content-Length over the limit is refused before reading
  assert.equal(await bodyOf(req(stream(["{}"]), { "content-length": String(MAX_BODY + 1) })), null);
  assert.equal(await bodyOf(req(null)), null);
  assert.equal(await bodyOf(req(stream(["[1]"]))), null, "an array is not an object");
  assert.equal(await bodyOf(req(stream(["not json"]))), null);
});

test("a registration whose storage fails halfway leaves nothing behind, and a retry works", async () => {
  const storage = new Memory();
  const clock = { t: 1_700_000_000_000 };
  const key = await newKey();
  const store = new EntryStore(storage);
  const dir = new Directory(store, { now: () => clock.t });
  const ts = Math.floor(clock.t / 1000);

  // the entry was written, the replay record fails: neither may be kept
  storage.failAfter = 1;
  await assert.rejects(register(dir, clock, key, { ts }), /storage failed/);
  assert.equal(storage.data.size, 0, "no entry without its replay record");
  assert.deepEqual(dir.resolve(HASH, "x"), { status: 404, body: { error: "no company is open with this code" } });
  assert.equal(store.lastSigned(HASH), 0);

  // the same signed update is not burnt by the failure
  assert.equal((await register(dir, clock, key, { ts })).status, 200);
  assert.equal(storage.data.size, 2);
  assert.equal(store.lastSigned(HASH), ts);
});

test("an unlist whose storage fails leaves the entry and the replay record as they were", async () => {
  const storage = new Memory();
  const clock = { t: 1_700_000_000_000 };
  const key = await newKey();
  const store = new EntryStore(storage);
  const dir = new Directory(store, { now: () => clock.t });
  const firstTs = Math.floor(clock.t / 1000);
  assert.equal((await register(dir, clock, key, { ts: firstTs })).status, 200);

  const ts = firstTs + 1;
  const sig = await key.sign("unlist.v1", unlistMessage(HASH, ts));
  // the tombstone was written, the delete fails: the tombstone must not stay behind
  storage.failAfter = 1;
  await assert.rejects(dir.unlist({ hash: HASH, key: key.pub, ts, sig }), /storage failed/);
  assert.deepEqual(dir.resolve(HASH, "x"), { status: 200, body: { address: ADDR } });
  assert.equal(store.lastSigned(HASH), firstTs);
  const reloaded = new EntryStore(storage);
  await reloaded.load();
  assert.equal(reloaded.lastSigned(HASH), firstTs);
  assert.ok(reloaded.get(HASH));

  // and the same unlist goes through when sent again
  assert.equal((await dir.unlist({ hash: HASH, key: key.pub, ts, sig })).status, 204);
  assert.equal(dir.resolve(HASH, "x").status, 404);
  assert.equal(store.lastSigned(HASH), ts);
});

test("an entry that runs out whose deletion fails is not served and is removed on the next pass", async () => {
  const storage = new Memory();
  const clock = { t: 1_700_000_000_000 };
  const key = await newKey();
  const store = new EntryStore(storage);
  const dir = new Directory(store, { now: () => clock.t });
  assert.equal((await register(dir, clock, key)).status, 200);
  clock.t += TTL_MS + 1000;
  storage.failAfter = 0;
  assert.equal(dir.resolve(HASH, "x").status, 404, "expired entries are never served");
  await dir.mutations;
  clock.t += 1000;
  assert.equal(dir.resolve(HASH, "y").status, 404);
  await dir.mutations;
  const reloaded = new EntryStore(storage);
  await reloaded.load();
  assert.equal(reloaded.get(HASH), undefined);
});
