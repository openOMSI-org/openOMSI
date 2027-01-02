import test from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { Friends, KEEP_MS, MAX_ASKS, SIGN_IN_MS, TOKEN_MS, challengeOf, nameOf, statusOf } from "./logic.js";
import { STEAM, ownerOf, signInAddress, steamIdOf } from "./steam.js";

const NOW = 1.8e12;
const ANA = "76561197960287930", BEN = "76561197960287931", CEM = "76561197960287932";

const sql = () => {
  const db = new DatabaseSync(":memory:");
  const exec = (text, ...values) => {
    const s = db.prepare(text);
    if (/^\s*SELECT/.test(text)) return { toArray: () => s.all(...values).map((r) => ({ ...r })) };
    s.run(...values);
  };
  return { exec, dump: () => JSON.stringify(["accounts", "tokens", "links", "sign_ins", "nonces"].map((t) => db.prepare(`SELECT * FROM ${t}`).all())) };
};

let nonce = 0;
async function join(f, steamId, name, now = NOW) {
  const verifier = "v".repeat(43);
  const code = await f.signedIn(steamId, `n${nonce++}`, await challengeOf(verifier), now);
  const { token } = await f.finish(name, { code, verifier, name }, now);
  const id = await f.whose(token, now);
  return { id, token, code: f.account(id).code };
}
const offline = () => null;
const names = (list) => list.map((p) => p.name);

test("the same Steam account is the same player, and its number is not kept", async () => {
  const db = sql(), f = new Friends(db);
  const a = await join(f, ANA, "Ana"), again = await join(f, ANA, "Other"), b = await join(f, BEN, "Ben");
  assert.equal(again.id, a.id);
  assert.notEqual(again.token, a.token);
  assert.notEqual(b.id, a.id);
  assert.equal(f.account(a.id).name, "Ana");
  assert.equal(db.dump().includes(ANA), false);
  assert.equal(db.dump().includes(a.token), false);
  await f.signOut(a.token);
  assert.equal(await f.whose(a.token, NOW), null);
  assert.equal(await f.whose(again.token, NOW), a.id);
  const third = await join(f, ANA, "Ana");
  assert.equal(await f.signOutOthers(a.token, NOW), null);
  assert.equal(await f.signOutOthers(third.token, NOW), a.id);
  assert.equal(await f.whose(again.token, NOW), null);
  assert.equal(await f.whose(third.token, NOW), a.id);
  assert.notEqual(await f.whose(b.token, NOW), null);
});

test("a sign-in works once, in time, and only for the launcher that began it", async () => {
  const f = new Friends(sql());
  const verifier = "a".repeat(43), challenge = await challengeOf(verifier);
  const refused = (code, v, now = NOW) => assert.rejects(f.finish("ip", { code, verifier: v, name: "Ana" }, now), { status: 400 });
  await refused(await f.signedIn(ANA, "1", challenge, NOW), "b".repeat(43));
  await refused(await f.signedIn(ANA, "2", challenge, NOW), verifier, NOW + SIGN_IN_MS);
  const code = await f.signedIn(ANA, "3", challenge, NOW);
  await f.finish("ip", { code, verifier, name: "Ana" }, NOW);
  await refused(code, verifier);
  await assert.rejects(f.signedIn(ANA, "3", challenge, NOW), { status: 400 });
});

test("friends are friends both ways, once both want it", async () => {
  const f = new Friends(sql());
  const a = await join(f, ANA, "Ana"), b = await join(f, BEN, "Ben");
  assert.deepEqual(f.act(a.id, { do: "ask", code: b.code.toLowerCase().replace(/^(.{4})/, "$1-") }, NOW), [a.id, b.id]);
  assert.deepEqual(names(f.view(b.id, offline).asks), ["Ana"]);
  assert.deepEqual(names(f.view(a.id, offline).asked), ["Ben"]);
  assert.deepEqual(f.view(a.id, offline).friends, []);
  assert.throws(() => f.act(a.id, { do: "accept", id: b.id }, NOW), { status: 404 });
  f.act(b.id, { do: "accept", id: a.id }, NOW);
  const status = statusOf({ playing: true, map: "Grundorf", join: "OPENOMSI-K7M4P2" });
  assert.deepEqual(f.view(a.id, (id) => (id === b.id ? status : null)).friends, [{ id: b.id, name: "Ben", owns: false, online: status }]);
  assert.deepEqual(f.view(b.id, offline).asks, []);
  f.act(b.id, { do: "remove", id: a.id }, NOW);
  assert.deepEqual([f.friends(a.id), f.friends(b.id)], [[], []]);
  assert.throws(() => f.act(a.id, { do: "ask", code: a.code }, NOW), { status: 400 });
  assert.throws(() => f.act(a.id, { do: "ask", code: "CCCC2222" }, NOW), { status: 404 });
});

test("somebody blocked sees nothing, reaches nobody and is not told", async () => {
  const f = new Friends(sql());
  const a = await join(f, ANA, "Ana"), b = await join(f, BEN, "Ben"), c = await join(f, CEM, "Cem");
  f.act(a.id, { do: "ask", code: b.code }, NOW);
  f.act(b.id, { do: "ask", code: a.code }, NOW);
  assert.deepEqual(f.friends(a.id), [b.id]);
  f.act(a.id, { do: "block", id: b.id }, NOW);
  assert.deepEqual(f.friends(b.id), []);
  assert.deepEqual(f.act(b.id, { do: "ask", code: a.code }, NOW), [b.id, a.id]);
  assert.deepEqual(names(f.view(b.id, offline).asked), ["Ana"]);
  assert.deepEqual(f.view(a.id, offline).asks, []);
  assert.deepEqual(names(f.view(a.id, offline).blocked), ["Ben"]);
  f.act(b.id, { do: "remove", id: a.id }, NOW);
  assert.equal(f.link(a.id, b.id), "block");
  assert.throws(() => f.act(c.id, { do: "block", id: a.id }, NOW), { status: 404 });
  assert.throws(() => f.act(b.id, { do: "block", id: a.id }, NOW), { status: 404 });
  f.forget(b.id);
  const back = await join(f, BEN, "Ben again");
  f.act(back.id, { do: "ask", code: a.code }, NOW);
  assert.deepEqual(f.view(a.id, offline).asks, []);
  assert.deepEqual(names(f.view(a.id, offline).blocked), ["Ben again"]);
});

test("a name is changed a few times an hour, and a refused one does not lose the sign-in", async () => {
  const f = new Friends(sql());
  const a = await join(f, ANA, "Max.com");
  assert.equal(f.account(a.id).name, "Driver");
  assert.throws(() => f.act(a.id, { do: "name", name: "Max.com" }, NOW), { status: 400 });
  for (let i = 0; i < 10; i++) f.act(a.id, { do: "name", name: `Ana ${i}` }, NOW);
  f.act(a.id, { do: "name", name: "Ana 9" }, NOW);
  assert.throws(() => f.act(a.id, { do: "name", name: "Ana" }, NOW), { status: 429 });
});

test("a new friend code replaces the old one", async () => {
  const f = new Friends(sql());
  const a = await join(f, ANA, "Ana"), b = await join(f, BEN, "Ben");
  f.act(a.id, { do: "code" }, NOW);
  assert.throws(() => f.act(b.id, { do: "ask", code: a.code }, NOW), { status: 404 });
  f.act(b.id, { do: "ask", code: f.account(a.id).code }, NOW);
  assert.deepEqual(names(f.view(a.id, offline).asks), ["Ben"]);
});

test("a token ends when it is not used for long", async () => {
  const f = new Friends(sql());
  const a = await join(f, ANA, "Ana");
  const later = NOW + TOKEN_MS - 1;
  assert.equal(await f.whose(a.token, later), a.id);
  assert.equal(await f.whose(a.token, later + TOKEN_MS - 1), a.id);
  assert.equal(await f.whose(a.token, later + 3 * TOKEN_MS), null);
});

test("requests have a limit", async () => {
  const f = new Friends(sql());
  const a = await join(f, ANA, "Ana");
  for (let i = 0; i <= MAX_ASKS; i++) {
    const { code } = await join(f, String(76561198000000000n + BigInt(i)), `P${i}`);
    const ask = () => f.act(a.id, { do: "ask", code }, NOW);
    if (i < MAX_ASKS) ask();
    else assert.throws(ask, { status: 409 });
  }
});

test("a deleted or forgotten account leaves nothing", async () => {
  const db = sql(), f = new Friends(db);
  const a = await join(f, ANA, "Ana"), b = await join(f, BEN, "Ben");
  f.act(a.id, { do: "ask", code: b.code }, NOW);
  f.act(b.id, { do: "accept", id: a.id }, NOW);
  assert.deepEqual(f.near(a.id), [b.id]);
  f.forget(a.id);
  assert.equal(db.dump().includes(a.id), false);
  assert.deepEqual(f.view(b.id, offline).friends, []);
  f.sweep(NOW + KEEP_MS);
  assert.equal(db.dump(), "[[],[],[],[],[]]");
});

test("a status holds a map and a short code, nothing else", () => {
  assert.deepEqual(statusOf({ playing: true, map: "Berlin", join: "192.0.2.1:27015", bus: "x", seat: "Ana" }), { playing: true, map: "Berlin", join: null, seat: null });
  assert.equal(statusOf({ playing: true, map: "x", seat: "0f".repeat(16) }).seat, "0f".repeat(16));
  assert.deepEqual(statusOf({ playing: false, map: "Berlin", join: "OPENOMSI-K7M4P2" }), { playing: false, map: "", join: null, seat: null });
  assert.equal(statusOf({ playing: true, map: "x", join: ["OPENOMSI-K7M4P2"] }).join, null);
  for (const name of ["\u3164", "Ana\u2066", "\u061cBen", "\u2800"]) assert.throws(() => nameOf(name), { status: 400 });
  assert.equal(nameOf("Zoë ❤️ 東京"), "Zoë ❤️ 東京");
  assert.equal(statusOf({ playing: true, map: "a".repeat(79) + "😀" }).map.isWellFormed(), true);
  assert.deepEqual(statusOf(null), { playing: false, map: "", join: null, seat: null });
});

const BACK = "https://friends.openomsi.org/steam/back?port=40000&challenge=x";
const reply = (patch = {}) => {
  const id = `https://steamcommunity.com/openid/id/${ANA}`;
  const all = {
    ns: "http://specs.openid.net/auth/2.0", mode: "id_res", op_endpoint: STEAM, claimed_id: id, identity: id, return_to: BACK,
    response_nonce: "2027-01-15T08:00:00Zx", assoc_handle: "1", signed: "signed,op_endpoint,claimed_id,identity,return_to,response_nonce,assoc_handle", sig: "x", ...patch,
  };
  return new URLSearchParams(Object.entries(all).map(([k, v]) => ["openid." + k, v]));
};
const steamSays = (valid, seen = []) => async (url, init) => { seen.push([url, init.body.get("openid.mode")]); return new Response(`ns:http://specs.openid.net/auth/2.0\nis_valid:${valid}\n`); };

test("only Steam's own answer to this very sign-in counts", async () => {
  const seen = [];
  assert.equal(await steamIdOf(reply(), BACK, NOW, steamSays(true, seen)), ANA);
  assert.deepEqual(seen, [[STEAM, "check_authentication"]]);
  assert.equal(await steamIdOf(reply(), BACK, NOW, steamSays(false)), null);
  const evil = `https://evil.example/openid/id/${ANA}`;
  for (const patch of [{ return_to: "https://evil.example/" }, { op_endpoint: "https://evil.example/" }, { claimed_id: evil, identity: evil }, { identity: `https://steamcommunity.com/openid/id/${BEN}` }, { signed: "claimed_id,identity" }, { mode: "cancel" }, { response_nonce: "2027-01-15T07:29:59Zx" }, { response_nonce: "x" }]) {
    assert.equal(await steamIdOf(reply(patch), BACK, NOW, () => assert.fail("asked Steam")), null, JSON.stringify(patch));
  }
  const twice = reply();
  twice.append("openid.claimed_id", `https://steamcommunity.com/openid/id/${BEN}`);
  assert.equal(await steamIdOf(twice, BACK, NOW, steamSays(true)), null);
  assert.equal(new URL(signInAddress(BACK)).searchParams.get("openid.return_to"), BACK);
});

// Tickets of ANA's until a minute after NOW, signed once with a key that was thrown away: this is its public half.
const SIGNER = BigInt("0xbff66d8cc63e544272bca0b93c8bafa3124abf6e8e66d2c92c27ebf99db2385fc3b029d3da2808dc44d71d21f5e0c9748c830443aec6dc8b9be91103a996e08a1c75a222bfa30b652c282c86cd31ec4434a0faa45c5f80a1fdd7664f706e0e5c059a0c8e2aedc8c5a852bbf9384068c8fd6767c5950e034b8b866b39accea6c5");
const OWNED = "3400000004000000ba5600000100100172da0300000000000000000000000000000000003cd2496b00000000000000000000000044c181f26bb7df052832ef93ff16526558bcbfd8099420f18654f743efc6ebd5c9823fa300711dae3e6a3f377bd6c98d8d77ef15d2537bb065a4e5b0ff2e92dcc6549cbd6638ead2765dd4eabb706d00673b1fe6a86a09bf0e668bce079b7d7d052c76cf266cecdba66d65c49bc88552825056183bf02bf9db7e474fe8eb4dab";
const OTHER_APP = "3400000004000000ba56000001001001e0010000000000000000000000000000000000003cd2496b0000000000000000000000002cd694ec53b1830a480a6f929c5722693a72d0284d948b67337c38097d17bc7d181e3abd8760ba2adc327547539e2c6b7ddae8bc9d4fe61dbc0a4f3fdefe7dbfc5851c2d50abcd70b8f6f00a6013529d2fee40c8ba48789bc8477a65d2609fa7928495cd718b0bfe51673d28fece590d6fbf5a5d0901374404ca46334cf80f30";

test("a ticket counts when it is signed, in date and for OMSI 2", async () => {
  assert.equal(await ownerOf(OWNED, NOW, SIGNER), ANA);
  assert.equal(await ownerOf(OTHER_APP, NOW, SIGNER), null);
  assert.equal(await ownerOf(OWNED, NOW + 60_000, SIGNER), null);
  assert.equal(await ownerOf(OWNED.replace(/^(.{16})./, "$1" + (parseInt(OWNED[16], 16) ^ 1).toString(16)), NOW, SIGNER), null);
  assert.equal(await ownerOf(OWNED, NOW), null);
  for (const bad of [null, "", "zz", "00".repeat(200)]) assert.equal(await ownerOf(bad, NOW, SIGNER), null);
});

test("a ticket gives the badge to its own Steam account only", async () => {
  const f = new Friends(sql());
  const a = await join(f, ANA, "Ana");
  await assert.rejects(f.owned(a.id, BEN), { status: 403 });
  assert.equal(f.view(a.id, offline).me.owns, false);
  await f.owned(a.id, ANA);
  assert.equal(f.view(a.id, offline).me.owns, true);
});

test("Steam is asked about the fields read here and no others", async () => {
  const more = reply();
  more.append("openid.claimed.id", `https://steamcommunity.com/openid/id/${BEN}`);
  more.append("openid.identity\0", "x");
  let asked;
  const steam = async (_, init) => { asked = [...init.body.keys()]; return new Response("is_valid:true\n"); };
  assert.equal(await steamIdOf(more, BACK, NOW, steam), ANA);
  assert.deepEqual(asked.sort(), [...reply().keys()].sort());
  const less = reply();
  less.delete("openid.sig");
  assert.equal(await steamIdOf(less, BACK, NOW, () => assert.fail("asked Steam")), null);
});

test("a message that changes nothing concerns only its sender", async () => {
  const f = new Friends(sql());
  const a = await join(f, ANA, "Ana"), b = await join(f, BEN, "Ben");
  const act = (who, what, more) => f.act(who.id, { do: what, ...more }, NOW);
  assert.deepEqual(act(a, "remove", { id: b.id }), [a.id]);
  assert.deepEqual(act(a, "ask", { code: b.code }), [a.id, b.id]);
  assert.deepEqual(act(a, "ask", { code: b.code }), [a.id]);
  assert.deepEqual(act(b, "block", { id: a.id }), [b.id, a.id]);
  assert.deepEqual(act(b, "block", { id: a.id }), [b.id]);
  assert.deepEqual(act(a, "remove", { id: b.id }), [a.id]);
  assert.deepEqual(act(b, "remove", { id: a.id }), [b.id, a.id]);
  assert.equal(await f.owned(a.id, ANA), true);
  assert.equal(await f.owned(a.id, ANA), false);
});
