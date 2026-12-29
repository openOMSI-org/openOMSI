import test from "node:test";
import assert from "node:assert/strict";
import { createHash, generateKeyPairSync, privateEncrypt, constants } from "node:crypto";
import { DatabaseSync } from "node:sqlite";
import { Friends, KEEP_MS, MAX_ASKS, SIGN_IN_MS, challengeOf, statusOf } from "./logic.js";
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
  assert.deepEqual(statusOf({ playing: true, map: "Berlin", join: "192.0.2.1:27015", bus: "x" }), { playing: true, map: "Berlin", join: null });
  assert.deepEqual(statusOf({ playing: false, map: "Berlin", join: "OPENOMSI-K7M4P2" }), { playing: false, map: "", join: null });
  assert.equal(statusOf({ playing: true, map: "a".repeat(79) + "😀" }).map.isWellFormed(), true);
  assert.deepEqual(statusOf(null), { playing: false, map: "", join: null });
});

const BACK = "https://friends.openomsi.org/steam/back?port=40000&challenge=x";
const reply = (patch = {}) => {
  const id = `https://steamcommunity.com/openid/id/${ANA}`;
  const all = {
    ns: "http://specs.openid.net/auth/2.0", mode: "id_res", op_endpoint: STEAM, claimed_id: id, identity: id, return_to: BACK,
    response_nonce: "2026-12-29T00:00:00Zx", assoc_handle: "1", signed: "signed,op_endpoint,claimed_id,identity,return_to,response_nonce,assoc_handle", sig: "x", ...patch,
  };
  return new URLSearchParams(Object.entries(all).map(([k, v]) => ["openid." + k, v]));
};
const steamSays = (valid, seen = []) => async (url, init) => { seen.push([url, init.body.get("openid.mode")]); return new Response(`ns:http://specs.openid.net/auth/2.0\nis_valid:${valid}\n`); };

test("only Steam's own answer to this very sign-in counts", async () => {
  const seen = [];
  assert.equal(await steamIdOf(reply(), BACK, steamSays(true, seen)), ANA);
  assert.deepEqual(seen, [[STEAM, "check_authentication"]]);
  assert.equal(await steamIdOf(reply(), BACK, steamSays(false)), null);
  const evil = `https://evil.example/openid/id/${ANA}`;
  for (const patch of [{ return_to: "https://evil.example/" }, { op_endpoint: "https://evil.example/" }, { claimed_id: evil, identity: evil }, { identity: `https://steamcommunity.com/openid/id/${BEN}` }, { signed: "claimed_id,identity" }, { mode: "cancel" }]) {
    assert.equal(await steamIdOf(reply(patch), BACK, () => assert.fail("asked Steam")), null, JSON.stringify(patch));
  }
  const twice = reply();
  twice.append("openid.claimed_id", `https://steamcommunity.com/openid/id/${BEN}`);
  assert.equal(await steamIdOf(twice, BACK, steamSays(true)), null);
  assert.equal(new URL(signInAddress(BACK)).searchParams.get("openid.return_to"), BACK);
});

test("a ticket counts when it is signed, in date and for OMSI 2", async () => {
  const { privateKey, publicKey } = generateKeyPairSync("rsa", { modulusLength: 1024, publicExponent: 17 });
  const modulus = BigInt("0x" + Buffer.from(publicKey.export({ format: "jwk" }).n, "base64url").toString("hex"));
  const ticket = ({ app = 252530, expires = NOW / 1000 + 60, change } = {}) => {
    const b = Buffer.alloc(52);
    b.writeUInt32LE(52, 0);
    b.writeUInt32LE(4, 4);
    b.writeBigUInt64LE(BigInt(ANA), 8);
    b.writeUInt32LE(app, 16);
    b.writeUInt32LE(expires, 36);
    const digest = Buffer.concat([Buffer.from("3021300906052b0e03021a05000414", "hex"), createHash("sha1").update(b).digest()]);
    const signature = privateEncrypt({ key: privateKey, padding: constants.RSA_PKCS1_PADDING }, digest);
    if (change) b[8] ^= 1;
    return Buffer.concat([b, signature]).toString("hex");
  };
  assert.equal(await ownerOf(ticket(), NOW, modulus), ANA);
  assert.equal(await ownerOf(ticket({ app: 480 }), NOW, modulus), null);
  assert.equal(await ownerOf(ticket({ expires: NOW / 1000 }), NOW, modulus), null);
  assert.equal(await ownerOf(ticket({ change: true }), NOW, modulus), null);
  assert.equal(await ownerOf(ticket(), NOW), null);
  for (const bad of [null, "", "zz", "00".repeat(200)]) assert.equal(await ownerOf(bad, NOW, modulus), null);
});

test("a ticket gives the badge to its own Steam account only", async () => {
  const f = new Friends(sql());
  const a = await join(f, ANA, "Ana");
  await assert.rejects(f.owned(a.id, BEN), { status: 403 });
  assert.equal(f.view(a.id, offline).me.owns, false);
  await f.owned(a.id, ANA);
  assert.equal(f.view(a.id, offline).me.owns, true);
});
