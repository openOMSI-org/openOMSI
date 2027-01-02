// node --test services/tunnels
import test from "node:test";
import assert from "node:assert/strict";
import { bound } from "../serverlist/runtime.mjs";
import { Tunnels, GRACE_MS, MAX_OPEN, MAX_PER_NETWORK, MAX_PER_SOURCE, OPENS_PER_HOUR, SWEEP_MS, MAX_PAGE, probe, readCapped } from "./logic.js";

// (others run meanwhile, as during a real wait)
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

function setup() {
  const cf = { tunnels: new Map(), dns: new Map(), fail: null, answers: () => true, n: 0 };
  const api = async (method, path, body) => {
    await tick();
    if (cf.fail?.(method, path)) throw new Error("refused");
    const id = path.split("?")[0].split("/")[4];
    if (path.includes("cfd_tunnel")) {
      if (method === "POST") { const t = { id: "id" + ++cf.n, name: body.name, status: "inactive", created_at: new Date(0).toISOString() }; cf.tunnels.set(t.id, t); return t; }
      if (method === "GET") return [...cf.tunnels.values()];
      if (!path.endsWith("/connections")) cf.tunnels.delete(id);
      return {};
    }
    if (method === "POST") { const r = { id: "dns" + ++cf.n, ...body }; cf.dns.set(r.id, r); return r; }
    if (method === "GET") return [...cf.dns.values()].filter((r) => path.endsWith("=" + r.name));
    cf.dns.delete(id);
    return {};
  };
  const storage = new Storage();
  return { cf, storage, t: new Tunnels(storage, api, async (url) => cf.answers(url), { account: "acc", zone: "zone", domain: "example.net" }) };
}

test("a tunnel is opened with its address, and closed only with its key", async () => {
  const { cf, t } = setup();
  const { status, body } = await t.open("1.2.3.4", 0);
  assert.equal(status, 200);
  assert.equal(body.url, `https://${body.name}.example.net`);
  const token = JSON.parse(atob(body.token));
  assert.equal(token.a, "acc");
  assert.equal(atob(token.s).length, 32);
  assert.equal([...cf.dns.values()][0].content, `${token.t}.cfargotunnel.com`);
  await t.close({ name: body.name, key: "wrong" });
  await t.close(null);
  assert.equal(cf.tunnels.size, 1);
  await t.close(body);
  assert.deepEqual([cf.tunnels.size, cf.dns.size], [0, 0]);
});

test("one address opens only so many, at once and an hour", async () => {
  const { t } = setup();
  for (let i = 0; i < MAX_PER_SOURCE; i++) assert.equal((await t.open("a", 0)).status, 200);
  assert.equal((await t.open("a", 0)).status, 429);
  for (let i = 0; i < OPENS_PER_HOUR; i++) { const r = await t.open("b", 0); assert.equal(r.status, 200); await t.close(r.body); }
  assert.equal((await t.open("b", 0)).status, 429);
  assert.equal((await t.open("b", 3600001)).status, 200);
});

test("no more than the zone holds", async () => {
  const { t } = setup();
  for (let i = 0; i < MAX_OPEN; i++) assert.equal((await t.open("s" + i, 0)).status, 200);
  assert.equal((await t.open("one more", 0)).status, 503);
});

test("a failed opening leaves nothing behind", async () => {
  const { cf, storage, t } = setup();
  cf.fail = (m, p) => m === "POST" && p.includes("dns_records");
  await assert.rejects(t.open("a", 0));
  assert.equal(cf.tunnels.size, 0);
  assert.equal((await storage.list({ prefix: "t:" })).size, 0);
});

test("the sweep deletes what nobody runs, keeps the rest and other people's tunnels", async () => {
  const { cf, storage, t } = setup();
  const live = (await t.open("a", 0)).body, dead = (await t.open("b", 0)).body;
  [...cf.tunnels.values()].find((c) => c.name === live.name).status = "healthy";
  cf.tunnels.set("orphan", { id: "orphan", name: "p-0123456789abcdef", status: "down", created_at: new Date(0).toISOString() });
  cf.tunnels.set("other", { id: "other", name: "p-my-website", status: "down", created_at: new Date(0).toISOString() });
  await t.sweep(GRACE_MS - 1);
  assert.equal(cf.tunnels.size, 4);
  cf.fail = (m, p) => m === "DELETE" && p.includes("cfd_tunnel");
  await t.sweep(GRACE_MS + 1);
  assert.ok(await storage.get("t:" + dead.name));
  cf.fail = null;
  await t.sweep(GRACE_MS + 1);
  assert.equal(storage.alarm, GRACE_MS + 1 + SWEEP_MS);
  assert.deepEqual([...cf.tunnels.values()].map((c) => c.name).sort(), [live.name, "p-my-website"].sort());
  assert.equal(cf.dns.size, 1);
  await t.close(live);
  await t.sweep(GRACE_MS + 1);
  assert.equal(storage.alarm, GRACE_MS + 1 + SWEEP_MS);
  storage.alarm = null;
  await t.sweep(3600001);
  assert.equal(storage.alarm, null);
  assert.equal(storage.m.size, 0);
});

test("a tunnel whose game is gone is deleted after two silent probes", async () => {
  const { cf, t } = setup();
  const game = (await t.open("a", 0)).body, crashed = (await t.open("b", 0)).body;
  for (const c of cf.tunnels.values()) c.status = "healthy";
  cf.answers = (url) => url === game.url;
  await t.sweep(GRACE_MS + 1);
  assert.equal(cf.tunnels.size, 2);
  cf.answers = () => true;
  await t.sweep(GRACE_MS + 2);
  cf.answers = (url) => url === game.url;
  await t.sweep(GRACE_MS + 3);
  assert.equal(cf.tunnels.size, 2);
  await t.sweep(GRACE_MS + 4);
  assert.deepEqual([...cf.tunnels.values()].map((c) => c.name), [game.name]);
  assert.notEqual(crashed.name, game.name);
});

const opened = (rs) => rs.filter((r) => r.status === 200).length;

test("openings at the same moment do not get past the limits", async () => {
  const one = setup();
  assert.equal(opened(await Promise.all(Array.from({ length: 10 }, () => one.t.open("a", 0)))), MAX_PER_SOURCE);
  assert.equal(one.cf.tunnels.size, MAX_PER_SOURCE);

  const many = setup();
  assert.equal(opened(await Promise.all(Array.from({ length: MAX_OPEN + 20 }, (_, i) => many.t.open("s" + i, 0)))), MAX_OPEN);
  assert.equal(many.cf.dns.size, MAX_OPEN);

  const hour = setup();
  for (let i = 0; i < OPENS_PER_HOUR - 2; i++) await hour.t.close((await hour.t.open("a", 0)).body);
  assert.equal(opened(await Promise.all([1, 2, 3, 4].map(() => hour.t.open("a", 0)))), 2);
});

test("openings and closings during a sweep keep their places and the alarm", async () => {
  const { cf, storage, t } = setup();
  const dead = (await t.open("a", 0)).body, closing = (await t.open("a", 0)).body;
  const now = GRACE_MS + 1;
  for (const c of cf.tunnels.values()) if (c.name === closing.name) c.status = "healthy";
  const [, , ...rs] = await Promise.all([t.sweep(now), t.close(closing), ...Array.from({ length: 6 }, () => t.open("a", now))]);
  const names = rs.filter((r) => r.status === 200).map((r) => r.body.name).sort();
  assert.ok(names.length >= MAX_PER_SOURCE - 2 && names.length <= MAX_PER_SOURCE);
  assert.ok(!names.includes(dead.name));
  assert.deepEqual([...(await storage.list({ prefix: "t:" })).values()].map((e) => e.name).sort(), names);
  assert.deepEqual([...cf.tunnels.values()].map((c) => c.name).sort(), names);
  assert.equal(storage.alarm, now + SWEEP_MS);
  for (const r of rs) if (r.status === 200) await t.close(r.body);
  storage.alarm = null;
  const [, late] = await Promise.all([t.sweep(now + 3600001), t.open("b", now + 3600001)]);
  assert.equal(late.status, 200);
  assert.ok(storage.alarm && (await storage.get("salt")));
});

test("a server with a large fleet answers the probe", async () => {
  const at = (status, body) => probe("https://x", async () => new Response(body, { status }));
  const fleet = Array.from({ length: 256 }, (_, i) => ({ bus: `Vehicles/Bus ${i}/bus.bus`, paints: Array.from({ length: 128 }, (_, p) => `Repaint ${p} of the depot`) }));
  const page = JSON.stringify({ name: "A server", max_players: 64, fleet });
  assert.ok(page.length > 800_000 && page.length < MAX_PAGE);
  assert.equal(await at(200, page), true);
  assert.equal(await at(200, "x".repeat(MAX_PAGE + 1)), true);
  assert.equal(await at(200, "<html>"), false);
  assert.equal(await at(200, '{"name":"x"}'), false);
  assert.equal(await at(502, page), false);
  assert.equal(await probe("https://x", async () => { throw new Error("gone"); }), false);
});

test("a body over the limit is not read to its end", async () => {
  let pulls = 0;
  const endless = new ReadableStream({ pull(c) { pulls++; c.enqueue(new Uint8Array(400)); } });
  assert.equal(await readCapped({ body: endless }, 1024), null);
  assert.ok(pulls < 6);
  assert.equal(await readCapped(new Request("http://x", { method: "POST", body: "é".repeat(512) }), 1024), "é".repeat(512));
  assert.equal(await readCapped(new Request("http://x", { method: "POST", body: "é".repeat(513) }), 1024), null);
  assert.equal(await readCapped({ body: null }, 1024), "");
});

test("one IPv6 /48 opens at most its number of tunnels, and another network still gets one", async () => {
  const { t } = setup();
  for (let i = 0; i < MAX_PER_NETWORK; i++) assert.equal((await t.open(`2001:db8:1:${i.toString(16)}::/64`, 0)).status, 200);
  assert.equal((await t.open("2001:db8:1:ff::/64", 0)).status, 429);
  assert.equal((await t.open("2001:db8:2:0::/64", 0)).status, 200);
  assert.equal((await t.open("8.8.8.8", 0)).status, 200);
});

test("a tunnel is opened for the game, not for a web page", async () => {
  const { default: worker } = await import("./worker.js");
  let opened = 0;
  const env = { POOL: bound({ open: async () => (opened++, { status: 200, body: {} }) }) };
  const open = async (headers) => (await worker.fetch(new Request("https://x/v1/open", { method: "POST", body: "{}", headers }), env)).status;
  assert.equal(await open({ Origin: "https://page.example" }), 403);
  assert.equal(opened, 0);
  assert.equal(await open({ "Content-Type": "application/json" }), 200);
});
