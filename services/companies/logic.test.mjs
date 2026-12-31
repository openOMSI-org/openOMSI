import test from "node:test";
import assert from "node:assert/strict";
import { CLOCK_MS, companyId, signedText, whoAsks } from "./logic.js";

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
