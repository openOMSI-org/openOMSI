import test from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { CODE_MS, FORGET_MS, Players } from "./players.js";

const NOW = 1.8e12;
const players = () => {
  const db = new DatabaseSync(":memory:");
  const exec = (text, ...values) => {
    const s = db.prepare(text);
    if (/^SELECT/.test(text)) return { toArray: () => s.all(...values) };
    s.run(...values);
  };
  return new Players({ exec });
};
const TOWN = { company: { name: "Town" } };

test("a device that linked nothing is a player of its own", () => {
  const p = players();
  assert.equal(p.who("pc", NOW), "pc");
  assert.deepEqual(p.view("pc", NOW), { me: "pc", steam: false, devices: [], companies: [] });
});

test("a code makes a second device the same player, once and for ten minutes", async () => {
  const p = players();
  p.note("pc", "c1", TOWN, []);
  const { code } = await p.code("pc", "PC", NOW);
  await assert.rejects(p.useCode("phone", "AAAAA-AAAAA", "Phone", NOW), /does not work/);
  await assert.rejects(p.useCode("phone", code, "Phone", NOW + CODE_MS), /does not work/);
  await p.useCode("phone", ` ${code.toLowerCase()} `, "Phone", NOW);
  await assert.rejects(p.useCode("thief", code, "x", NOW), /does not work/);
  assert.equal(p.who("phone", NOW), "pc");
  const seen = p.view("phone", NOW);
  assert.deepEqual(seen.companies, [{ id: "c1", name: "Town", waiting: false }]);
  assert.deepEqual(seen.devices.map((d) => [d.name, d.here]).sort(), [["PC", false], ["Phone", true]]);
});

test("Steam gives the player back on a new device, when the first one is lost", () => {
  const p = players();
  p.steam("pc", "S1", "PC", NOW);
  p.steam("phone", "S1", "Phone", NOW);
  assert.equal(p.who("phone", NOW), "pc");
  p.remove("phone", "pc", "S1", NOW);
  assert.throws(() => p.who("pc", NOW), /removed/);
  assert.equal(p.who("phone", NOW), "pc", "the player stays the same");
});

test("a key alone changes nothing about the Steam account", async () => {
  const p = players();
  p.steam("pc", "S1", "PC", NOW);
  assert.throws(() => p.steam("pc", "S2", "PC", NOW), /another Steam account/);
  await p.useCode("phone", (await p.code("pc", "PC", NOW)).code, "Phone", NOW);
  assert.throws(() => p.remove("phone", "pc", null, NOW), /Steam first/);
  assert.throws(() => p.remove("phone", "pc", "S2", NOW), /Steam first/);
});

test("nobody removes a stranger's device, or the one in hand", async () => {
  const p = players();
  await p.code("pc", "PC", NOW);
  await p.code("other", "Other", NOW);
  assert.throws(() => p.remove("pc", "other", null, NOW), /not there/);
  assert.throws(() => p.remove("pc", "pc", null, NOW), /another one/);
});

test("a device with companies of its own is not moved away from them", async () => {
  const p = players();
  const { code } = await p.code("pc", "PC", NOW);
  p.note("phone", "c2", { waiting: true }, []);
  await assert.rejects(p.useCode("phone", code, "Phone", NOW), /Leave the companies/);
  p.note("phone", "c2", { error: "no", gone: true }, []);
  await p.useCode("phone", code, "Phone", NOW);
  assert.equal(p.who("phone", NOW), "pc");
});

test("the list follows what the companies say, and the Steam mark is told", () => {
  const p = players();
  p.steam("ann", "S1", "PC", NOW);
  assert.deepEqual(p.note("bob", "c1", { waiting: true }, ["ann", "bob"]), ["ann"]);
  p.note("bob", "c1", { error: "Your role does not allow this" }, []);
  assert.equal(p.view("bob", NOW).companies.length, 1);
  p.note("bob", "c1", { waiting: false }, []);
  assert.equal(p.view("bob", NOW).companies.length, 0);
});

test("a player leaves nothing behind, at once or after two years without a company", () => {
  const p = players();
  p.steam("ann", "S1", "PC", NOW);
  p.note("ann", "c1", TOWN, []);
  assert.throws(() => p.forget("ann", NOW), /Leave your companies/);
  p.sweep(NOW + FORGET_MS);
  assert.ok(p.view("ann", NOW).steam, "still in a company");
  p.note("ann", "c1", { closed: true }, []);
  p.forget("ann", NOW);
  assert.ok(!p.view("ann", NOW).steam);
  p.steam("bob", "S2", "PC", NOW);
  p.sweep(NOW + FORGET_MS);
  assert.ok(!p.view("bob", NOW).steam);
});
