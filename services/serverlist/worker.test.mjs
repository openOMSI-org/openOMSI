import test from "node:test";
import assert from "node:assert/strict";
import { bound, objectState } from "./runtime.mjs";
import { MAX_LISTED, MAX_LISTINGS, MAX_PER_NETWORK, MAX_PER_SOURCE, TTL_MS, networkOf, shown, sourceKey } from "./logic.js";

const { default: worker, List } = await import("./worker.js");
const MINUTE = 60 * 1000;

// `pages`: what the status page of an address shows.
async function service(t) {
  t.mock.timers.enable({ apis: ["Date"], now: 1.8e12 });
  const pages = new Map();
  t.mock.method(globalThis, "fetch", async (url) => Response.json(await pages.get(String(url).replace("/status", ""))));
  const list = new List(objectState(), {});
  await new Promise(setImmediate);
  const post = async (path, body, ip = "8.8.8.8", headers = {}) => {
    const r = await worker.fetch(new Request("https://x/v1/" + path, { method: "POST", body: JSON.stringify(body), headers: { "CF-Connecting-IP": ip, ...headers } }), { LIST: bound(list) }, {});
    return { status: r.status, ...(r.status === 204 ? {} : await r.json()) };
  };
  const register = (host, ip, headers) => post("register", { name: host, address: `https://${host}.example.org`, max_players: 16 }, ip, headers);
  const show = (host, { challenge }) => pages.set(`https://${host}.example.org`, { name: host, list_challenge: challenge });
  const start = async (host, ip) => {
    const r = await register(host, ip);
    assert.equal(r.status, 200, r.error);
    show(host, r);
    assert.equal((await beat(r)).verified, true);
    return r;
  };
  const beat = ({ id, token }) => post("heartbeat", { id, token, players: 1 });
  const names = () => list.list().servers.map((s) => s.name);
  return { list, pages, post, register, show, start, beat, names, wait: (ms) => t.mock.timers.tick(ms) };
}

test("a server that starts again takes its place in the list back with its first heartbeat", async (t) => {
  const s = await service(t);
  const before = await s.start("a");
  s.wait(MINUTE);
  const after = await s.register("a");
  assert.deepEqual(s.names(), ["a"], "listed all the while");
  s.show("a", after);
  assert.equal((await s.beat(after)).verified, true);
  assert.deepEqual(s.names(), ["a"]);
  assert.equal((await s.beat(before)).status, 404);
});

test("a registration that does not show its challenge takes no listing away", async (t) => {
  const s = await service(t);
  const own = await s.start("a");
  s.wait(MINUTE);
  const same = await s.register("a");
  assert.equal((await s.beat(same)).verified, false);
  assert.equal((await s.register("a", "9.9.9.9")).status, 409);
  assert.deepEqual(s.names(), ["a"]);
  assert.equal((await s.beat(own)).verified, true);
});

test("a registration during the first check leaves the server being checked its listing", async (t) => {
  const s = await service(t);
  const own = await s.register("a");
  let answer;
  s.pages.set("https://a.example.org", new Promise((done) => { answer = done; }));
  const beat = s.beat(own);
  await new Promise(setImmediate);
  for (const ip of ["8.8.8.8", "9.9.9.9"]) assert.equal((await s.register("a", ip)).status, 200);
  answer({ name: "a", list_challenge: own.challenge });
  assert.equal((await beat).verified, true);
  assert.equal(s.list.listings.size, 1);
});

test("three servers of one address are listed, and a fourth is not", async (t) => {
  const s = await service(t);
  for (const host of ["a", "b", "c"]) await s.start(host);
  assert.equal((await s.register("d")).status, 429);
  await s.start("b");
  assert.deepEqual(s.names(), ["a", "b", "c"]);
});

test("a listing that was never proved gives its place to a new server after three minutes", async (t) => {
  const s = await service(t);
  const idle = [];
  for (let i = 0; i < MAX_PER_SOURCE; i++) idle.push(await s.register("idle" + i));
  assert.equal((await s.register("a")).status, 429);
  for (let i = 0; i < 2; i++) { s.wait(TTL_MS - MINUTE); for (const l of idle) await s.beat(l); }
  await s.start("a");
  assert.deepEqual(s.names(), ["a"]);
});

test("a list full of listings that were never proved takes a new server", async (t) => {
  const s = await service(t);
  const now = Date.now();
  for (let i = 0; i < MAX_LISTINGS; i++) await s.list.listings.save({ id: "i" + i, address: "x" + i, source: "s" + i, registered: now, beat: now + TTL_MS, verified: false, verifiedAt: 0 });
  assert.equal((await s.register("a")).status, 503);
  s.wait(TTL_MS + 1);
  await s.start("a");
  assert.equal(s.list.listings.size, MAX_LISTINGS);
});

test("one IPv6 /48 has at most its number of listings, and IPv4 addresses do not share one", async (t) => {
  const s = await service(t);
  for (let i = 0; i < MAX_PER_NETWORK; i++) assert.equal((await s.register("n" + i, `2a00:1450:1:${i.toString(16)}::1`)).status, 200);
  assert.equal((await s.register("more", "2a00:1450:1:ffff::1")).status, 429);
  assert.equal((await s.register("other", "2a00:1450:2::1")).status, 200);
  for (let i = 0; i < MAX_PER_NETWORK + 5; i++) assert.equal((await s.register("v" + i, "8.8.4." + i)).status, 200);
  assert.equal(networkOf(sourceKey("2A00:1450:0001:ab::1")), "2a00:1450:1::/48");
});

test("a request with an Origin is refused and not counted", async (t) => {
  const s = await service(t);
  for (let i = 0; i < 20; i++) assert.equal((await s.register("a", "8.8.8.8", { Origin: "https://page.example" })).status, 403);
  await s.start("a");
});

const entry = (i, more) => ({ id: "l" + i, name: "n" + i, source: "s" + i, network: "w" + i, players: 0, verified: true, ...more });

test("the list holds at most what a launcher reads, each network's first before any second", () => {
  const full = { address: "https://" + "a".repeat(110), name: "é".repeat(48), motd: "é".repeat(120), map: "é".repeat(120), version: "é".repeat(40), players: 1000 };
  const many = Array.from({ length: 2000 }, (_, i) => entry(i, { ...full, network: "w" + (i % 20) }));
  const list = shown([...many, entry("own", { players: 12 }), entry("old", { network: undefined })]);
  assert.equal(list.length, MAX_LISTED);
  assert.ok(["lown", "lold"].every((id) => list.some((l) => l.id === id)));
  assert.ok(new TextEncoder().encode(JSON.stringify(list)).length < 1 << 20);
});

test("a list a launcher can read whole is every proved listing, most players first", () => {
  const some = Array.from({ length: MAX_LISTED }, (_, i) => entry(i, { players: i % 7, network: "one" }));
  const list = shown([entry("no", { verified: false }), ...some]);
  assert.deepEqual(list, [...some].sort((a, b) => b.players - a.players || a.name.localeCompare(b.name)));
});
