import test from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { CLOCK_MS, Counts, Refused, companyId, newSeed, rulesOf, sealed, signedText, unsealed, whoAsks } from "./logic.js";

const NOW = 1.8e12, PATH = "/v1/companies";
const text = (b) => Buffer.from(b).toString("base64url");
const { publicKey, privateKey } = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
const KEY = text(await crypto.subtle.exportKey("raw", publicKey));
const signed = async (path, body, time = NOW, key = KEY) => {
  const sign = await crypto.subtle.sign("Ed25519", privateKey, new TextEncoder().encode(await signedText(path, time, body)));
  return new Headers({ "X-Key": key, "X-Time": String(time), "X-Sign": text(sign) });
};

test("a signed request names its sender", async () => {
  assert.equal(await whoAsks(await signed(PATH, "{}"), PATH, "{}", NOW), KEY);
});

test("a signature is good for one request only, and not for long", async () => {
  const h = await signed(PATH, "{}");
  await assert.rejects(whoAsks(h, PATH, "{ }", NOW), /not signed/);
  await assert.rejects(whoAsks(h, PATH + "/x", "{}", NOW), /not signed/);
  await assert.rejects(whoAsks(h, PATH, "{}", NOW + CLOCK_MS + 1), /clock/);
  await assert.rejects(whoAsks(h, PATH, "{}", NOW - CLOCK_MS - 1), /clock/);
  await assert.rejects(whoAsks(new Headers(), PATH, "{}", NOW), /not signed/);
});

test("a key is written in one way only", async () => {
  const letters = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
  const other = KEY.slice(0, -1) + letters[letters.indexOf(KEY.at(-1)) + 1];
  assert.deepEqual(Buffer.from(other, "base64url"), Buffer.from(KEY, "base64url"));
  await assert.rejects(whoAsks(await signed(PATH, "{}", NOW, other), PATH, "{}", NOW), /not signed/);
});

test("the same founding request names the same company, another player's another", async () => {
  const nonce = "0123456789abcdef";
  assert.equal(await companyId("ann", nonce), await companyId("ann", nonce));
  assert.notEqual(await companyId("ann", nonce), await companyId("bob", nonce));
  await assert.rejects(companyId("ann", "short"), /number/);
});

test("only a file of this service is read back, and only as it was written", async () => {
  const file = await sealed("secret", "first", { name: "Bus" }, 0);
  assert.deepEqual(await unsealed("secret", file), { from: "first", at: 0, company: { name: "Bus" } });
  for (const bad of [null, {}, "x", { ...file, saved: file.saved + " " }, { ...file, seal: "AAAA" }, { ...file, saved: 7 }]) await assert.rejects(unsealed("secret", bad), /changed/);
  await assert.rejects(unsealed("another", file), /changed/);
  await assert.rejects(unsealed(undefined, file), /moment/);
  await assert.rejects(sealed("", "first", {}, 0), /moment/);
  await assert.rejects(sealed("secret", "first", { name: "\"".repeat(600_000) }, 0), /moment/, "too long to be read back");
});

test("a seed is exact as a JSON number and longer than 32 bits", () => {
  const seeds = Array.from({ length: 200 }, newSeed);
  assert.ok(seeds.every(Number.isSafeInteger));
  assert.ok(seeds.some((s) => s > 2 ** 48));
});

test("rules that broke down are started anew, a refusal keeps them", () => {
  let started = 0, answer = "";
  const ask = rulesOf(() => {
    started++;
    const memory = new WebAssembly.Memory({ initial: 1 });
    return {
      memory, room: () => 0, done() {},
      ask() {
        if (!answer) throw new WebAssembly.RuntimeError("unreachable");
        const b = new TextEncoder().encode(answer);
        new Uint8Array(memory.buffer, 1024, b.length).set(b);
        return (1024n << 32n) | BigInt(b.length);
      },
    };
  });
  answer = '{"refused":"no"}';
  assert.throws(() => ask({}), Refused);
  answer = '"known"';
  assert.equal(ask({}), "known");
  assert.equal(started, 1);
  answer = "";
  assert.throws(() => ask({}), WebAssembly.RuntimeError);
  answer = '"known"';
  assert.equal(ask({}), "known");
  assert.equal(started, 2);
});

test("an address is counted by the day, across a restart, and not kept", async () => {
  const db = new DatabaseSync(":memory:");
  // (as an older version made it)
  db.exec("CREATE TABLE counts (who TEXT PRIMARY KEY, n INTEGER NOT NULL)");
  const exec = (text, ...values) => {
    const s = db.prepare(text);
    if (/^SELECT/.test(text)) return { toArray: () => s.all(...values) };
    s.run(...values);
  };
  const may = (what, source, now = NOW) => new Counts({ exec }).allow(what, source, 2, now);
  assert.deepEqual([await may("found", "192.0.2.1"), await may("found", "192.0.2.1"), await may("found", "192.0.2.1")], [true, true, false]);
  assert.ok(await may("join", "192.0.2.1"));
  assert.ok(await may("found", "192.0.2.2"));
  const kept = () => JSON.stringify(["days", "counts"].map((t) => db.prepare(`SELECT * FROM ${t}`).all()));
  assert.ok(!kept().includes("192.0.2"));
  assert.ok(await may("found", "192.0.2.1", NOW + 24 * 3600 * 1000));
  assert.throws(() => db.prepare("SELECT rowid FROM counts"), /no such column/, "the order they came in is not kept");
  const left = () => db.prepare("SELECT COUNT(*) AS n FROM counts").get().n;
  assert.equal(left(), 1, "yesterday is gone");
  assert.ok(new Counts({ exec }).sweep(NOW + 24 * 3600 * 1000));
  assert.equal(left(), 1, "today stays");
  assert.ok(!new Counts({ exec }).sweep(NOW + 48 * 3600 * 1000));
  assert.equal(left(), 0);
});

test("the game signs as the service expects", async () => {
  // (the same example is in crates/omsi-shared-company/src/lib.rs)
  const id = "6kpsY-KcUgq-9VB7Ey7F-ZVHdq6-vnuSQh7qaRRG0iw";
  const headers = new Headers({ "X-Key": id, "X-Time": "1800000000000", "X-Sign": "HrXVHIWQqp5jLuqhLORD-WM5OdByyQlZTSHr8yhYH79eoXyGSw19gJIls5zPnWlDZzekNm9m0KtI7xgDNQVAAA" });
  assert.equal(await whoAsks(headers, "/v1/companies/0123456789abcdef0123456789abcdef", '{"order":{"id":"1","act":{"do":"leave"}}}', NOW), id);
});
