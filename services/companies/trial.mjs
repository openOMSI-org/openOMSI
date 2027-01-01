// The whole service in Cloudflare's own engine on this computer: `./build.sh`, `npm i --no-save miniflare@4.20260730.0`,
// `node trial.mjs`. Nothing goes online.
import assert from "node:assert/strict";
import { mkdtempSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { Miniflare } from "miniflare";
import { signedText } from "./logic.js";

const serve = process.argv[2] === "serve"; // stay, for a launcher with OMSI_COMPANIES_URL=http://127.0.0.1:8787
const kept = mkdtempSync(join(tmpdir(), "companies-"));
const root = fileURLToPath(new URL("..", import.meta.url));
// (in place of services/friends, which asks Steam: the token "steam-7" is the account "7")
const friends = `import { DurableObject } from "cloudflare:workers";
const out = new Set();
export class Book extends DurableObject {
  who(token) { return token.startsWith("steam-") && !out.has(token) ? token.split("-")[1] : null; }
  signOutOthers(token) { out.add(token + "-old"); }
}
export default { fetch() { return new Response("friends"); } };`;
const company = {
  name: "openomsi-companies",
  modules: true, rootPath: root, modulesRoot: root, scriptPath: "companies/worker.js",
  modulesRules: [{ type: "ESModule", include: ["**/*.js"] }, { type: "CompiledWasm", include: ["**/*.wasm"] }],
  compatibilityDate: "2026-08-01",
  durableObjects: { COMPANY: { className: "Company", useSQLite: true }, DOOR: { className: "Door", useSQLite: true }, PLAYERS: { className: "Everybody", useSQLite: true }, FRIENDS: { className: "Book", scriptName: "openomsi-friends" } },
  bindings: { MODERATE_TOKEN: "only-here", SAVE_KEY: "only-here-too" },
  ratelimits: { LIMIT: { namespace_id: "5744", simple: { limit: 1000, period: 60 } } },
};
const open = () => new Miniflare({
  durableObjectsPersist: kept,
  port: serve ? 8787 : 0,
  workers: [company, { name: "openomsi-friends", modules: true, script: friends, compatibilityDate: "2026-08-01", durableObjects: { BOOK: "Book" } }],
});
let service = open();
if (serve) {
  await service.ready;
  console.log("http://127.0.0.1:8787");
  await new Promise(() => {});
}
const text = (b) => Buffer.from(b).toString("base64url");

let from = "192.0.2.1";
async function player() {
  const { publicKey, privateKey } = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  const key = text(await crypto.subtle.exportKey("raw", publicKey));
  let n = 0;
  const send = async (path, body, time = Date.now()) => {
    const b = JSON.stringify(body);
    const sign = await crypto.subtle.sign("Ed25519", privateKey, new TextEncoder().encode(await signedText(path, time, b)));
    const r = await service.dispatchFetch("http://x" + path, { method: "POST", body: b, headers: { "X-Key": key, "X-Time": String(time), "X-Sign": text(sign), "CF-Connecting-IP": from } });
    const { me, steam, ...told } = await r.json();
    return path.startsWith("/v1/player") ? { status: r.status, me, steam, ...told } : { status: r.status, ...told };
  };
  return { key, send, order: (at, act, id = `o${n++}`) => send(at, { order: { id, act } }) };
}

const [ann, bob, cid] = await Promise.all([player(), player(), player()]);
const new_ = { nonce: "0123456789abcdef", name: "Town buses", depot: "Main depot", player: "Ann" };
const founded = await ann.send("/v1/companies", new_);
assert.equal(founded.status, 200, founded.error);
const at = "/v1/companies/" + founded.id;
assert.equal((await ann.send("/v1/companies", new_)).id, founded.id, "asked twice, founded once");
assert.equal(founded.company.seed, 0, "the seed is told to nobody");

const stranger = await bob.send(at, {});
assert.deepEqual([stranger.status, stranger.gone], [403, true], "a stranger sees nothing");
await ann.order(at, { do: "invite", code: "come-and-drive" });
const inside = await bob.order(at, { do: "join", name: "Bob", invitation: "come-and-drive" });
assert.equal(inside.company.members.length, 2);
assert.equal(inside.company.invitation, "", "a trainee does not see the invitation");
const mayNot = await bob.order(at, { do: "borrow", amount: 100 });
assert.match(mayNot.error, /role/);
assert.equal(mayNot.gone, undefined, "still a member");
await ann.order(at, { do: "open", open: true });
assert.deepEqual(await cid.order(at, { do: "join", name: "Cid", invitation: "" }), { status: 200, waiting: true });
assert.deepEqual(await cid.send(at, {}), { status: 200, waiting: true });
assert.deepEqual(await cid.order(at, { do: "leave" }), { status: 200, waiting: false }, "taken back");
assert.equal((await cid.order(at, { do: "join", name: "Cid", invitation: "" })).waiting, true);
assert.match((await ann.order(at, { do: "fly" })).error, /cannot be read/);

assert.match((await cid.order(at, { do: "join", name: "ANN", invitation: "" })).error, /name/, "nobody passes for Ann");

const pixel = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
assert.match((await ann.order(at, { do: "logo", logo: "PHN2Zz4=" })).error, /PNG/, "no other kind of file");
const shown = (await ann.order(at, { do: "logo", logo: pixel })).company;
assert.deepEqual([shown.logo, shown.logo_no], ["", 1], "told apart from the company, which is asked for often");
assert.equal((await bob.send(at, { logo: true })).logo, pixel);
assert.deepEqual([(await cid.send(at, { logo: true })).status, (await cid.send(at, { logo: true })).gone], [403, true], "who waits sees no picture");
assert.match((await bob.order(at, { do: "share", percent: 80 })).error, /role/);
assert.equal((await ann.order(at, { do: "share", percent: 40 })).company.share, 40);

const room = (who, what) => who.send(at, { room: { map: "maps/Town/global.cfg", ...what } });
assert.deepEqual(await room(ann, { do: "enter" }), { status: 200, host: true });
assert.equal((await room(bob, { do: "enter" })).opening, (await ann.send(at, {})).rooms[0].host);
await room(ann, { do: "tell", code: "ABCD-EFGH", session: "s1", players: 1 });
assert.deepEqual(await room(bob, { do: "enter" }), { status: 200, code: "ABCD-EFGH" });
assert.deepEqual([(await room(cid, { do: "enter" })).status, (await room(cid, { do: "fly" })).gone], [403, true], "a stranger is told no room");
assert.equal((await bob.send("/v1/player", {})).companies.length, 1, "a room's answer takes nobody off the list");

const phone = await player();
const { code } = await ann.send("/v1/player/code", { name: "PC" });
assert.equal((await phone.send("/v1/player/device", { code: "AAAAA-AAAAA", name: "Phone" })).status, 409);
const linked = await phone.send("/v1/player/device", { code, name: "Phone" });
const me = (await ann.send("/v1/player", {})).me;
assert.notEqual(me, ann.key);
assert.deepEqual([linked.me, linked.devices.length, linked.companies[0].id], [me, 2, founded.id], "the phone is Ann too");
assert.equal((await phone.send(at, {})).company.name, "Town buses");
assert.equal((await ann.send("/v1/player/steam", { token: "nonsense", name: "PC" })).status, 401);
assert.equal((await ann.send("/v1/player/steam", { token: "steam-7", name: "PC" })).steam, true);
assert.equal((await phone.send("/v1/player/remove", { device: ann.key })).status, 409, "not without Steam");
const tablet = await player();
assert.equal((await tablet.send("/v1/player/steam", { token: "steam-7", name: "Tablet" })).me, me, "Steam gives Ann back");
assert.equal((await tablet.send("/v1/player/remove", { device: phone.key, token: "steam-7" })).devices.length, 2);
assert.equal((await phone.send(at, {})).status, 403, "a removed device is out");
const thief = await player();
await phone.send("/v1/player/device", { code: (await thief.send("/v1/player/code", { name: "x" })).code, name: "x" });
await phone.send("/v1/player/forget", {});
assert.equal((await phone.send(at, {})).status, 403, "and stays out");
assert.equal((await ann.send("/v1/player/remove", { device: 7 })).status, 409);

const twice = await Promise.all([1, 2, 3].map(() => ann.order(at, { do: "borrow", amount: 1000 }, "same")));
assert.ok(twice.every((r) => r.status === 200));
assert.equal((await ann.send(at, {})).company.firm.loan, 1000, "sent three times, borrowed once");

const ms = [];
for (let n = 0; n < 100; n++) {
  const t = performance.now();
  assert.equal((await ann.order(at, { do: "borrow", amount: 1 })).status, 200);
  ms.push(performance.now() - t);
}
ms.sort((a, b) => a - b);
console.log(`100 orders: middle ${ms[50].toFixed(1)} ms, worst ${ms[99].toFixed(1)} ms; rules ${statSync(new URL("rules.wasm", import.meta.url)).size} bytes`);

assert.match((await bob.send(at, { save: true })).error, /role/, "a director saves, a trainee does not");
const { file } = await ann.send(at, { save: true });
const again = (who, body) => who.send("/v1/companies", { nonce: "from-the-file-00", player: "Cid", file, ...body });
assert.match((await again(cid, { file: { ...file, saved: file.saved.replace('"money":', '"money":9') } })).error, /changed/);
const back = await again(cid);
assert.deepEqual([back.status, back.company.money, back.company.members.length], [200, (await ann.send(at, {})).company.money, 1]);
assert.equal((await again(cid)).id, back.id, "asked twice, there once");

const judge = async (order, token = "only-here") => {
  const r = await service.dispatchFetch("http://x/v1/moderate", { method: "POST", headers: { Authorization: `Bearer ${token}` }, body: JSON.stringify({ company: founded.id, ...order }) });
  return { status: r.status, ...(await r.json()) };
};
assert.match((await judge({ do: "rename", company: back.id })).name, /^Company /);
assert.equal((await again(ann, { nonce: "renamed-at-origin" })).status, 410, "an older file does not bring the name back");
const saved = async () => (await ann.send(at, { save: true })).file;
from = "192.0.2.2";
const fresh = await saved();
assert.match((await judge({ do: "rename", member: (await ann.send("/v1/player", {})).me })).name, /./);
assert.equal((await again(bob, { nonce: "a-newer-file-000", file: fresh })).status, 200, "a member's new name is not about the file");
assert.equal((await judge({ do: "look", company: back.id })).origin, founded.id);
assert.deepEqual(await judge({ do: "close", company: back.id }), { status: 200, closed: true });
assert.equal((await cid.send("/v1/companies", { ...new_, nonce: "from-the-file-00" })).status, 410, "nor does its founder found it anew");
assert.equal((await again(bob, { nonce: "from-before-close", file: fresh })).status, 410, "the files up to then are worth nothing");
const last = await saved();
from = "192.0.2.4";
assert.equal((await again(bob, { nonce: "the-origin-goes-on", file: last })).status, 200, "the origin of a closed copy saves and goes on");
from = "192.0.2.1";
assert.equal((await ann.send("/v1/companies", { ...new_, nonce: "another-company-1" })).status, 429, "five a day");
await service.dispose();
service = open();
assert.equal((await bob.send("/v1/companies", { ...new_, nonce: "after-the-restart" })).status, 429, "still counted after a restart");
assert.equal((await bob.send(at, {})).company.firm.loan, 1100, "all there after a restart");
await ann.order(at, { do: "exclude", member: (await bob.send("/v1/player", {})).me });
assert.equal((await bob.order(at, { do: "leave" })).gone, true, "excluded");
assert.equal((await cid.send(at, {})).waiting, true);
await ann.order(at, { do: "refuse_all" });
assert.equal((await cid.send(at, {})).gone, true, "refused");
assert.equal((await bob.order(at, { do: "join", name: "Bob", invitation: "come-and-drive" })).waiting, true, "excluded: they can only ask");
assert.equal((await judge({ do: "look" }, "guessed")).status, 401);
assert.equal((await judge({ do: "look" })).name, "Town buses");
assert.equal((await judge({ do: "remove", member: "" })).status, 404, "an empty word removes nobody");
assert.match((await judge({ do: "rename" })).name, /^Company /);
assert.match((await ann.send(at, {})).company.name, /^Company /);
assert.deepEqual(await ann.order(at, { do: "leave" }), { status: 200, closed: true });
const nothing = await ann.send(at, {});
assert.deepEqual([nothing.status, nothing.gone], [404, true], "nothing is left of it");
from = "192.0.2.3";
assert.equal((await again(ann, { nonce: "after-it-has-gone", file: fresh })).status, 410, "the mark outlives the company");
assert.equal((await ann.send("/v1/companies/" + "0".repeat(32), {})).status, 404);
await service.dispose();
rmSync(kept, { recursive: true, force: true });
console.log("all of it works");
