import test from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { ALIVE_MS, OPENING_MS, Rooms } from "./rooms.js";

const NOW = 1.8e12, MAP = "maps/Town/global.cfg";
const ALL = new Set(["ann", "bob", "cid"]);
const rooms = () => {
  const db = new DatabaseSync(":memory:");
  const r = new Rooms({
    exec: (text, ...values) => {
      const s = db.prepare(text);
      if (/^SELECT/.test(text)) return { toArray: () => s.all(...values) };
      s.run(...values);
    },
  });
  return (by, what, more = {}, now = NOW, members = ALL) => (what === "list" ? r.list(members, now) : what === "sweep" ? (r.sweep(members, now), r.next()) : r.act(by, { do: what, map: MAP, ...more }, members, now));
};
const told = (session, more) => ({ code: "ABCD-EFGH", session, players: 1, ...more });

test("the first opens the room, the next waits for it and then joins", () => {
  const go = rooms();
  assert.deepEqual(go("ann", "enter"), { host: true });
  assert.deepEqual(go("bob", "enter", { map: "Maps\\town\\global.cfg" }), { opening: "ann" });
  assert.deepEqual(go("ann", "enter"), { host: true }, "tried again");
  assert.deepEqual(go("ann", "tell", told("s1")), { known: true });
  assert.deepEqual(go("bob", "enter"), { code: "ABCD-EFGH" });
  assert.deepEqual(go("bob", "enter", { map: "maps/Far/global.cfg" }), { host: true }, "another map");
  assert.deepEqual(go("bob", "list")[0], { map: MAP, host: "ann", players: 1, opening: false });
});

test("a room that is never opened, or whose host is silent or excluded, is free again", () => {
  const go = rooms();
  go("ann", "enter");
  assert.deepEqual(go("bob", "enter", {}, NOW + OPENING_MS), { host: true });
  go("bob", "tell", told("s1"), NOW + OPENING_MS);
  const later = NOW + OPENING_MS + ALIVE_MS;
  assert.ok(go("cid", "enter", {}, later - 1).code);
  assert.deepEqual(go("cid", "enter", {}, later - 1, new Set(["ann", "cid"])), { host: true });
  assert.deepEqual(go("ann", "list", {}, later + OPENING_MS), []);
});

test("who will not host reserves nothing, and who cannot gives the room back", () => {
  const go = rooms();
  assert.deepEqual(go("bob", "enter", { hosts: false }), {});
  assert.deepEqual(go("ann", "enter", { hosts: true }), { host: true });
  go("bob", "close", { session: "" });
  assert.deepEqual(go("bob", "enter", { hosts: false }), { opening: "ann" });
  go("ann", "close", { session: "" });
  assert.deepEqual(go("bob", "enter"), { host: true });
  go("bob", "tell", told("s1"));
  go("bob", "close", { session: "" });
  assert.deepEqual(go("ann", "enter", { hosts: false }), { code: "ABCD-EFGH" });
});

test("a room goes on with its next host at once, and no other takes its place", () => {
  const go = rooms();
  go("ann", "enter");
  go("ann", "tell", told("s1"));
  assert.deepEqual(go("cid", "tell", told("s9", { code: "MINE-MINE" })), { known: false });
  assert.deepEqual(go("bob", "tell", told("s2", { code: "NEXT-NEXT", after: "s1" })), { known: true });
  assert.deepEqual(go("ann", "enter"), { code: "NEXT-NEXT" });
  go("ann", "close", { session: "s1" });
  assert.equal(go("cid", "enter").code, "NEXT-NEXT", "closed by who no longer has it");
  go("bob", "close", { session: "s2" });
  assert.deepEqual(go("cid", "enter"), { host: true });
});

test("nothing is kept of a room that is over or whose host has left", () => {
  const go = rooms();
  assert.equal(go("", "sweep"), null);
  go("ann", "enter");
  go("ann", "tell", told("s1"));
  go("bob", "enter", { map: "maps/Far/global.cfg" });
  assert.equal(go("", "sweep"), NOW + ALIVE_MS);
  assert.equal(go("", "sweep", {}, NOW, new Set(["bob"])), NOW + OPENING_MS);
  assert.equal(go("", "sweep", {}, NOW + OPENING_MS), null);
});

test("a room's code is a session's, never an address", () => {
  const go = rooms();
  for (const code of ["203.0.113.7:27015", "example.org", "https://example.org/x", "[2001:db8::1]:27015"]) assert.throws(() => go("ann", "tell", told("s1", { code })), code);
  for (const code of ["OPENOMSI-K7M4", "OPENOMSI-K7M4P2", "OMSI-ABCD-EFGH-2345-ABCD-EFGH-2345"]) assert.deepEqual(go("ann", "tell", told("s1", { code })), { known: true });
});

test("nonsense is refused", () => {
  const go = rooms();
  for (const more of [{ map: 7 }, { map: "" }, { map: "a\nb" }, { map: "x".repeat(201) }, told("s1", { code: "<b>\"" }), told("s;1"), { session: "s1" }]) assert.throws(() => go("ann", "tell", more));
  assert.throws(() => go("ann", "fly"));
});
