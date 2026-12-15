// node --test services/tunnels
import test from "node:test";
import assert from "node:assert/strict";
import { Tunnels, GRACE_MS, MAX_OPEN, MAX_PER_SOURCE, OPENS_PER_HOUR } from "./logic.js";

class Storage {
  m = new Map();
  async get(k) { return structuredClone(this.m.get(k)); }
  async put(k, v) { this.m.set(k, structuredClone(v)); }
  async delete(k) { this.m.delete(k); }
  async list({ prefix }) { return new Map([...this.m].filter(([k]) => k.startsWith(prefix))); }
}

function setup() {
  const cf = { tunnels: new Map(), dns: new Map(), fail: null, answers: () => true, n: 0 };
  const api = async (method, path, body) => {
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
  assert.equal(await t.sweep(GRACE_MS + 1), true);
  assert.deepEqual([...cf.tunnels.values()].map((c) => c.name).sort(), [live.name, "p-my-website"].sort());
  assert.equal(cf.dns.size, 1);
  await t.close(live);
  assert.equal(await t.sweep(GRACE_MS + 1), true);
  assert.equal(await t.sweep(3600001), false);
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
