// node --test services/tunnels
import test from "node:test";
import assert from "node:assert/strict";
import { Codes, draw, valid, LIVE_MS, MAX_PER_SOURCE, MISSES, MISS_WINDOW_MS, NETWORK_MISSES, NEW_PER_HOUR } from "./codes.js";

const tick = () => new Promise(setImmediate);

class Storage {
  m = new Map();
  alarm = null;
  async getAlarm() { await tick(); return this.alarm; }
  async setAlarm(at) { await tick(); this.alarm = at; }
  async get(k) { await tick(); return structuredClone(this.m.get(k)); }
  async put(k, v) { await tick(); this.m.set(k, structuredClone(v)); }
  async delete(k) { await tick(); this.m.delete(k); }
  async list({ prefix }) { await tick(); return new Map([...this.m].filter(([k]) => k.startsWith(prefix))); }
}

const NOW = 1e12;
const session = { session: "0123456789AB", protocol: 20 };
const setup = (drawn) => { const storage = new Storage(); return { storage, c: new Codes(storage, drawn) }; };

test("a code has four or six clear characters, a letter and a digit among them", () => {
  for (const n of [4, 6]) for (let i = 0; i < 2000; i++) assert.match(draw(n), new RegExp(`^(?=.*[2-9])(?=.*[A-Z])[CDFHJKMNPQRTVWXY2-9]{${n}}$`));
  for (const bad of ["2345", "CDFH", "K7M", "K7M44", "K7M4P22", "k7m4", "K7O4", 7, null]) assert.equal(valid(bad), false, String(bad));
});

test("a code leads to its session's number and to nothing else", async () => {
  const { storage, c } = setup();
  const { status, body } = await c.hold("203.0.113.9", { ...session, address: "203.0.113.9" }, NOW);
  assert.equal(status, 200);
  assert.equal(body.code.length, 4);
  assert.equal((await c.hold("203.0.113.9", { ...session, open: true }, NOW)).body.code.length, 6);
  assert.deepEqual(await c.find("b", { code: body.code }, NOW), { status: 200, body: session });
  assert.equal(JSON.stringify([...storage.m]).includes("203.0.113.9"), false);
  assert.equal(JSON.stringify([...storage.m]).includes(body.key), false);
});

test("only the host keeps or ends its code", async () => {
  const { c } = setup();
  const { body: own } = await c.hold("a", session, NOW);
  const other = await c.hold("b", { session: "BBBBBBBBBBBB", protocol: 20, code: own.code, key: "0".repeat(48) }, NOW);
  assert.notEqual(other.body.code, own.code);
  await c.drop({ code: own.code, key: "0".repeat(48) });
  assert.equal((await c.find("v", own, NOW)).status, 200);
  const again = await c.hold("a", { ...session, ...own }, NOW + LIVE_MS - 1);
  assert.deepEqual(again.body, own);
  assert.equal((await c.find("v", own, NOW + LIVE_MS + 1)).status, 200);
  await c.drop(own);
  assert.equal((await c.find("v", own, NOW + LIVE_MS + 1)).status, 404);
});

test("a host that went silent is not found, and its code is free again at the next sweep", async () => {
  const drawn = ["K7M4", "K7M4", "C2D3"];
  const { storage, c } = setup(() => drawn.shift());
  await c.hold("a", session, NOW);
  assert.equal((await c.find("v", { code: "K7M4" }, NOW + LIVE_MS)).status, 404);
  assert.equal((await c.hold("b", session, NOW + LIVE_MS)).body.code, "C2D3");
  await c.sweep(NOW + LIVE_MS + 1);
  assert.deepEqual([...storage.m.keys()].filter((k) => k.startsWith("c:")), ["c:C2D3"]);
  await c.sweep(NOW + 2 * LIVE_MS);
  assert.equal(storage.m.size, 0);
});

test("codes cannot be tried one after the other", async () => {
  const { c } = setup(() => "K7M4");
  await c.hold("a", session, NOW);
  for (let i = 0; i < MISSES; i++) assert.equal((await c.find("v", { code: "C2D3" }, NOW)).status, 404);
  assert.equal((await c.find("v", { code: "K7M4" }, NOW)).status, 429);
  assert.equal((await c.find("w", { code: "K7M4" }, NOW)).status, 200);
  assert.equal((await c.find("v", { code: "K7M4" }, NOW + MISS_WINDOW_MS)).status, 200);
});

test("one address holds only so many codes, at once and an hour", async () => {
  const { c } = setup();
  const own = [];
  for (let i = 0; i < MAX_PER_SOURCE; i++) own.push((await c.hold("a", session, NOW)).body);
  assert.equal((await c.hold("a", session, NOW)).status, 429);
  assert.equal((await c.hold("b", session, NOW)).status, 200);
  let opened = own.length;
  for (; opened < 40; opened++) {
    await c.drop(own.pop());
    const r = await c.hold("a", session, NOW);
    if (r.status !== 200) break;
    own.push(r.body);
  }
  assert.equal(opened, NEW_PER_HOUR);
});

test("an IPv6 /48 shares one number of wrong codes, and another network is still answered", async () => {
  const { c } = setup();
  const { code } = (await c.hold("a", session, NOW)).body;
  const wrong = code === "K7M4" ? "K7M5" : "K7M4";
  const from = (n) => `2001:db8:1:${n.toString(16)}::/64`;
  for (let i = 0; i < NETWORK_MISSES; i++) assert.equal((await c.find(from(i), { code: wrong }, NOW)).status, 404);
  assert.equal((await c.find(from(999), { code }, NOW)).status, 429);
  assert.equal((await c.find("2001:db8:2:0::/64", { code }, NOW)).status, 200);
  assert.equal((await c.find(from(999), { code }, NOW + MISS_WINDOW_MS + 1)).status, 200);
});

test("a host that was silent gets its code back while its address holds fewer than it may", async () => {
  const { c } = setup();
  const own = (await c.hold("a", session, NOW)).body;
  const later = NOW + LIVE_MS + 1;
  assert.deepEqual((await c.hold("a", { ...session, ...own }, later)).body, own);
  const lapsed = later + LIVE_MS + 1;
  for (let i = 0; i < MAX_PER_SOURCE; i++) assert.equal((await c.hold("a", session, lapsed)).status, 200);
  assert.equal((await c.hold("a", { ...session, ...own }, lapsed)).status, 429);
  assert.equal((await c.find("b", { code: own.code }, lapsed)).status, 404);
});

test("only a session's number and protocol are taken", async () => {
  const { storage, c } = setup();
  for (const bad of [null, {}, { session: "xyz", protocol: 20 }, { session: "0123456789AB" }, { session: "0123456789AB", protocol: 999 }]) assert.equal((await c.hold("a", bad, NOW)).status, 400);
  assert.equal(storage.m.size, 0);
});
