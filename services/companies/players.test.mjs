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

test("a key is nobody until it founds, joins or links, and never the player's id", () => {
  const p = players();
  assert.equal(p.who("pc", NOW), null);
  assert.deepEqual(p.view("pc", NOW), { me: null, steam: false, devices: [], companies: [] });
  const me = p.enter("pc", NOW);
  assert.match(me, /^[0-9a-f]{32}$/);
  assert.equal(p.enter("pc", NOW), me);
  assert.equal(p.who(me, NOW), null);
});

test("a device that founded a company gets its name when the player looks, and keeps it", () => {
  const p = players();
  assert.deepEqual(p.view("pc", NOW, "PC").devices, []);
  p.enter("pc", NOW);
  assert.equal(p.view("pc", NOW, "PC").devices[0].name, "PC");
  assert.equal(p.view("pc", NOW, "Mac").devices[0].name, "PC");
  assert.equal(p.view("pc", NOW).devices[0].name, "PC");
});

test("a code makes a second device the same player, once and for ten minutes", async () => {
  const p = players();
  const me = p.enter("pc", NOW);
  p.note(me, "c1", TOWN, []);
  const { code } = await p.code("pc", "PC", NOW);
  await assert.rejects(p.useCode("phone", "AAAAA-AAAAA", "Phone", NOW), /does not work/);
  await assert.rejects(p.useCode("phone", code, "Phone", NOW + CODE_MS), /does not work/);
  await p.useCode("phone", ` ${code.toLowerCase()} `, "Phone", NOW);
  await assert.rejects(p.useCode("thief", code, "x", NOW), /does not work/);
  assert.equal(p.who("phone", NOW), me);
  const seen = p.view("phone", NOW);
  assert.deepEqual(seen.companies, [{ id: "c1", name: "Town", waiting: false }]);
  assert.deepEqual(seen.devices.map((d) => [d.name, d.here]).sort(), [["PC", false], ["Phone", true]]);
});

test("Steam gives the player back on a new device, when the first one is lost", () => {
  const p = players();
  p.steam("pc", "S1", "PC", NOW);
  const me = p.who("pc", NOW);
  p.steam("phone", "S1", "Phone", NOW);
  p.remove("phone", "pc", "S1", NOW);
  assert.equal(p.who("pc", NOW), null);
  assert.equal(p.who("phone", NOW), me, "the player stays the same");
});

// A stolen first device K, removed from K2: whatever it does with a player X of the thief's own.
for (const [way, link] of [["a code", async (p) => p.useCode("K", (await p.code("X", "x", NOW)).code, "x", NOW)], ["Steam", async (p) => (p.steam("X", "S9", "x", NOW), p.steam("K", "S9", "x", NOW))]]) {
  for (const [end, erase] of [["forget", (p) => p.forget("K", NOW)], ["the sweep", (p) => p.sweep(NOW + FORGET_MS)]]) {
    test(`a removed device never becomes the player again: ${way}, then ${end}`, async () => {
      const p = players();
      const me = p.enter("K", NOW);
      p.note(me, "c1", TOWN, []);
      await p.useCode("K2", (await p.code("K", "K", NOW)).code, "K2", NOW);
      p.remove("K2", "K", null, NOW);
      assert.equal(p.who("K", NOW), null);
      await link(p);
      assert.notEqual(p.who("K", NOW), me);
      erase(p);
      assert.equal(p.who("K", NOW), null);
      assert.notEqual(p.enter("K", NOW), me);
      assert.deepEqual(p.view("K", NOW).companies, []);
      assert.equal(p.who("K2", NOW), me);
    });
  }
}

test("a key alone changes nothing about the Steam account", async () => {
  const p = players();
  p.steam("pc", "S1", "PC", NOW);
  assert.throws(() => p.steam("pc", "S2", "PC", NOW), /another Steam account/);
  await p.useCode("phone", (await p.code("pc", "PC", NOW)).code, "Phone", NOW);
  assert.throws(() => p.remove("phone", "pc", null, NOW), /Steam first/);
  assert.throws(() => p.remove("phone", "pc", "S2", NOW), /Steam first/);
});

test("nobody removes a stranger's device, the one in hand, or no device at all", async () => {
  const p = players();
  await p.code("pc", "PC", NOW);
  await p.code("other", "Other", NOW);
  for (const device of ["other", undefined, null, 7, {}, ["other"]]) assert.throws(() => p.remove("pc", device, null, NOW), /not there/);
  assert.throws(() => p.remove("nobody", "pc", null, NOW), /not there/);
  assert.throws(() => p.remove("pc", "pc", null, NOW), /another one/);
});

test("a device with companies of its own is not moved away from them", async () => {
  const p = players();
  const { code } = await p.code("pc", "PC", NOW);
  const phone = p.enter("phone", NOW);
  p.note(phone, "c2", { waiting: true }, []);
  await assert.rejects(p.useCode("phone", code, "Phone", NOW), /Leave the companies/);
  p.note(phone, "c2", { error: "no", gone: true }, []);
  await p.useCode("phone", code, "Phone", NOW);
  assert.equal(p.who("phone", NOW), p.who("pc", NOW));
});

test("the list follows what the companies say, and the Steam mark is told", () => {
  const p = players();
  p.steam("a", "S1", "PC", NOW);
  const ann = p.who("a", NOW), bob = p.enter("b", NOW);
  assert.deepEqual(p.note(bob, "c1", { waiting: true }, [ann, bob]), [ann]);
  p.note(bob, "c1", { error: "Your role does not allow this" }, []);
  assert.equal(p.view("b", NOW).companies.length, 1);
  p.note(bob, "c1", { waiting: false }, []);
  assert.equal(p.view("b", NOW).companies.length, 0);
});

const left = (p) => ["devices", "steam", "codes", "joined"].reduce((n, t) => n + p.one(`SELECT COUNT(*) AS n FROM ${t}`).n, 0);

test("a player leaves nothing behind, at once or after two years without a company", () => {
  const p = players();
  p.steam("ann", "S1", "PC", NOW);
  p.note(p.who("ann", NOW), "c1", TOWN, []);
  assert.throws(() => p.forget("ann", NOW), /Leave your companies/);
  p.sweep(NOW + FORGET_MS);
  assert.ok(p.view("ann", NOW).steam, "still in a company");
  p.closed("c1");
  p.sweep(NOW + FORGET_MS);
  assert.equal(left(p), 0, "its company was deleted for want of use");
  p.steam("ann", "S1", "PC", NOW);
  p.forget("ann", NOW);
  assert.equal(left(p), 0);
});

test("a player whose last device goes to another one leaves no Steam link", async () => {
  const p = players();
  p.steam("phone", "S1", "Phone", NOW);
  await p.useCode("phone", (await p.code("pc", "PC", NOW)).code, "Phone", NOW);
  assert.equal(p.one("SELECT COUNT(*) AS n FROM steam").n, 0);
});

test("Steam lets its player in on a full list, in place of the device unused the longest", async () => {
  const p = players();
  p.steam("pc", "S1", "PC", NOW);
  const me = p.who("pc", NOW);
  for (let i = 0; i < 9; i++) await p.useCode("k" + i, (await p.code("pc", "PC", NOW + i)).code, "x", NOW + 1 + i);
  const { code } = await p.code("pc", "PC", NOW + 20);
  await assert.rejects(p.useCode("k9", code, "x", NOW + 20), /too many devices/);
  assert.deepEqual(p.steam("new", "S1", "New", NOW + 21), { added: true, replaced: true });
  assert.equal(p.who("new", NOW + 21), me);
  assert.equal(p.who("k0", NOW + 21), null);
  assert.equal(p.view("new", NOW + 21).devices.length, 10);
  await assert.rejects(p.useCode("k9", code, "x", NOW + 21), /does not work/);
  p.remove("new", "pc", "S1", NOW + 21);
  assert.deepEqual(p.steam("new", "S1", "New", NOW + 21), { added: false, replaced: false });
});
