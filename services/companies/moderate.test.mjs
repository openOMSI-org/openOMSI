import test from "node:test";
import assert from "node:assert/strict";
import { mayModerate, moderate } from "./moderate.js";

const town = () => ({
  name: "Rude", invitation: "come-in", firm: { depots: [{ name: "Ruder" }, { name: "North" }], buses: [{ id: "b1", model: { name: "Rude bus" } }, { id: "b2", model: { name: "Ruder bus" } }] },
  members: [{ id: "ann", name: "Ann", role: "director" }, { id: "bob", name: "Bob", role: "driver" }, { id: "cid", name: "Cid", role: "dispatcher" }],
  waiting: [{ id: "dan", name: "Dan" }],
  records: { b1: { number: "Rude", plate: "RU-DE", wear: [1] } },
  board: [["ann", "driving"], ["ann", "done"], ["bob", "reserved"]].map(([member, state], n) => ({ id: `d${n}`, member, state })),
});

test("a name is replaced, a person is put out, and a director is left", () => {
  const named = moderate(town(), { do: "rename" }, "ab12");
  assert.deepEqual([named.name, ...named.firm.depots.map((d) => d.name)], ["Company ab12", "Depot 1", "Depot 2"]);
  const shown = moderate({ ...town(), about: "Rude", logo: "iVBO", logo_no: 2 }, { do: "rename" }, "ab12");
  assert.deepEqual([shown.about, shown.logo, shown.logo_no], ["", "", 3]);
  assert.equal(moderate(town(), { do: "rename", member: "dan" }, "ab12").waiting[0].name, "Driver ab12");
  const left = moderate(town(), { do: "remove", member: "ann" }, "ab12");
  assert.deepEqual(left.members.map((m) => [m.id, m.role]), [["bob", "driver"], ["cid", "director"]]);
  assert.equal(left.invitation, "");
  assert.deepEqual(left.board.map((d) => [d.member, d.state]), [["ann", "done"], ["bob", "reserved"]], "nobody's bus stays out");
  assert.deepEqual(moderate(town(), { do: "rename", bus: "b1" }, "ab12").records.b1, { number: "", plate: "", wear: [1] });
  const buses = (bus) => moderate(town(), { do: "rename", bus }, "ab12").firm.buses.map((b) => b.model.name);
  assert.deepEqual([buses("b1"), buses("b2")], [["Bus", "Ruder bus"], ["Rude bus", "Bus"]], "also one without a number");
  assert.deepEqual(moderate(town(), { do: "remove", duty: "d1" }, "ab12").board.map((d) => d.id), ["d0", "d2"]);
  assert.throws(() => moderate(town(), { do: "rename", bus: "" }, "ab12"));
  assert.equal(moderate(town(), { do: "close" }, "ab12"), null);
  for (const order of [{ do: "remove" }, { do: "remove", member: "" }, { do: "remove", bus: "b1" }, { do: "close", member: "" }, { do: "close", member: "ann" }, { do: "close", bus: "b1" }, { do: "remove", duty: "" }, { do: "close", duty: "d1" }, { do: "remove", duty: "d1", member: "ann" }]) assert.throws(() => moderate(town(), order, "ab12"), undefined, JSON.stringify(order));
  assert.equal(moderate({ ...town(), members: [town().members[0]] }, { do: "remove", member: "ann" }, "ab12"), null);
  assert.throws(() => moderate(town(), { do: "remove", member: "eve" }, "ab12"), /not in the company/);
  assert.throws(() => moderate(town(), { do: "fly" }, "ab12"));
});

test("only who has the secret moderates, and nobody without one", async () => {
  const may = (given, token) => mayModerate(new Headers(given ? { Authorization: given } : {}), token);
  assert.equal(await may("Bearer s3cret", "s3cret"), true);
  for (const [given, token] of [["Bearer other", "s3cret"], [null, "s3cret"], ["Bearer ", ""], ["Bearer undefined", undefined]]) assert.equal(await may(given, token), false);
});

test("the name, maker and page of a bus are taken from all of its kind, and stay away", () => {
  const model = (bus) => ({ bus, name: "Rude", maker: "Rude", link: "https://a.b" });
  const told = moderate({ ...town(), firm: { ...town().firm, buses: [{ id: "b1", model: model("Vehicles/A/a.bus") }], market: [{ model: model("vehicles/a/A.bus") }, { model: model("c.bus") }] } }, { do: "rename", bus: "b1" }, "ab12");
  assert.deepEqual([...told.firm.buses, ...told.firm.market].map((x) => x.model.name + x.model.maker + x.model.link), ["Bus", "Bus", "RudeRudehttps://a.b"]);
  assert.deepEqual(told.unnamed, ["vehicles/a/a.bus"]);
});

test("a message is taken down by its number alone", () => {
  const told = () => ({ ...town(), notes: [{ id: 3, by: "bob", text: "Rude" }, { id: 4, by: "ann", text: "Hello" }] });
  assert.deepEqual(moderate(told(), { do: "remove", note: 3 }).notes.map((n) => n.id), [4]);
  for (const wrong of [{ note: 5 }, { note: "3" }, { note: 3, member: "bob" }, { note: 3, duty: "d0" }]) assert.throws(() => moderate(told(), { do: "remove", ...wrong }));
  assert.throws(() => moderate(told(), { do: "close", note: 3 }));
  const bus = { ...town(), records: { b1: { notes: [{ id: 7 }, { id: 8 }] } } };
  assert.deepEqual(moderate(bus, { do: "remove", note: 7 }).records.b1.notes, [{ id: 8 }], "in a bus's logbook too");
  assert.throws(() => moderate(town(), { do: "remove", note: 3 }));
});
