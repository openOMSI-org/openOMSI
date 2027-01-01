import test from "node:test";
import assert from "node:assert/strict";
import { mayModerate, moderate } from "./moderate.js";

const town = () => ({
  name: "Rude", invitation: "come-in", firm: { depots: [{ name: "Ruder" }, { name: "North" }] },
  members: [{ id: "ann", name: "Ann", role: "director" }, { id: "bob", name: "Bob", role: "driver" }, { id: "cid", name: "Cid", role: "dispatcher" }],
  waiting: [{ id: "dan", name: "Dan" }],
});

test("a name is replaced, a person is put out, and a director is left", () => {
  const named = moderate(town(), { do: "rename" }, "ab12");
  assert.deepEqual([named.name, ...named.firm.depots.map((d) => d.name)], ["Company ab12", "Depot 1", "Depot 2"]);
  assert.equal(moderate(town(), { do: "rename", member: "dan" }, "ab12").waiting[0].name, "Driver ab12");
  const left = moderate(town(), { do: "remove", member: "ann" }, "ab12");
  assert.deepEqual(left.members.map((m) => [m.id, m.role]), [["bob", "driver"], ["cid", "director"]]);
  assert.equal(left.invitation, "");
  assert.equal(moderate(town(), { do: "remove" }, "ab12"), null);
  assert.equal(moderate({ ...town(), members: [town().members[0]] }, { do: "remove", member: "ann" }, "ab12"), null);
  assert.throws(() => moderate(town(), { do: "remove", member: "eve" }, "ab12"), /not in the company/);
  assert.throws(() => moderate(town(), { do: "fly" }, "ab12"));
});

test("only who has the secret moderates, and nobody without one", async () => {
  const may = (given, token) => mayModerate(new Headers(given ? { Authorization: given } : {}), token);
  assert.equal(await may("Bearer s3cret", "s3cret"), true);
  for (const [given, token] of [["Bearer other", "s3cret"], [null, "s3cret"], ["Bearer ", ""], ["Bearer undefined", undefined]]) assert.equal(await may(given, token), false);
});
