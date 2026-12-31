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
const open = () => new Miniflare({
  modules: true, rootPath: root, modulesRoot: root, scriptPath: "companies/worker.js",
  modulesRules: [{ type: "ESModule", include: ["**/*.js"] }, { type: "CompiledWasm", include: ["**/*.wasm"] }],
  compatibilityDate: "2026-08-01",
  durableObjects: { COMPANY: { className: "Company", useSQLite: true }, DOOR: { className: "Door", useSQLite: true } },
  ratelimits: { LIMIT: { namespace_id: "5744", simple: { limit: 1000, period: 60 } } },
  durableObjectsPersist: kept,
  port: serve ? 8787 : 0,
});
let service = open();
if (serve) {
  await service.ready;
  console.log("http://127.0.0.1:8787");
  await new Promise(() => {});
}
const text = (b) => Buffer.from(b).toString("base64url");

async function player() {
  const { publicKey, privateKey } = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  const key = text(await crypto.subtle.exportKey("raw", publicKey));
  let n = 0;
  const send = async (path, body, time = Date.now()) => {
    const b = JSON.stringify(body);
    const sign = await crypto.subtle.sign("Ed25519", privateKey, new TextEncoder().encode(await signedText(path, time, b)));
    const r = await service.dispatchFetch("http://x" + path, { method: "POST", body: b, headers: { "X-Key": key, "X-Time": String(time), "X-Sign": text(sign) } });
    return { status: r.status, ...(await r.json()) };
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

for (let n = 1; n < 5; n++) assert.equal((await ann.send("/v1/companies", { ...new_, nonce: `another-company-${n}` })).status, n < 4 ? 200 : 429, "five a day");
await service.dispose();
service = open();
assert.equal((await bob.send("/v1/companies", { ...new_, nonce: "after-the-restart" })).status, 429, "still counted after a restart");
assert.equal((await bob.send(at, {})).company.firm.loan, 1100, "all there after a restart");
await ann.order(at, { do: "exclude", member: bob.key });
assert.equal((await bob.order(at, { do: "leave" })).gone, true, "excluded");
assert.equal((await cid.send(at, {})).waiting, true);
await ann.order(at, { do: "refuse_all" });
assert.equal((await cid.send(at, {})).gone, true, "refused");
assert.equal((await bob.order(at, { do: "join", name: "Bob", invitation: "come-and-drive" })).waiting, true, "excluded: they can only ask");
assert.deepEqual(await ann.order(at, { do: "leave" }), { status: 200, closed: true });
const nothing = await ann.send(at, {});
assert.deepEqual([nothing.status, nothing.gone], [404, true], "nothing is left of it");
assert.equal((await ann.send("/v1/companies/" + "0".repeat(32), {})).status, 404);
await service.dispose();
rmSync(kept, { recursive: true, force: true });
console.log("all of it works");
