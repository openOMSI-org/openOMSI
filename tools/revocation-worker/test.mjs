// node --test tools/revocation-worker/test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createPrivateKey, createPublicKey } from "node:crypto";
import worker from "./src/index.js";

// A fixed key for tests only. The Rust verifier's test holds its public half.
const d = Buffer.alloc(32, 7).toString("base64url");
const pkcs8 = Buffer.concat([
  Buffer.from("302e020100300506032b657004220420", "hex"),
  Buffer.alloc(32, 7),
]);
const x = createPublicKey(createPrivateKey({ key: pkcs8, format: "der", type: "pkcs8" }))
  .export({ format: "jwk" }).x;
const LIST_KEY = JSON.stringify({ kty: "OKP", crv: "Ed25519", d, x });
const FIXTURE = new URL("../../crates/omsi-pack/tests/fixtures/worker-list.json", import.meta.url);

const env = (revoked, more = {}) => ({
  LIST_KEY,
  REVOKED: { get: async (key) => (key === "revoked" ? revoked : null) },
  ...more,
});
const ask = (e, method = "GET") =>
  worker.fetch(new Request("https://list.example/", { method }), e);

test("signs exactly the bytes the game's test verifies", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: 1_800_000_000_000 });
  const response = await ask(env("# withdrawn\nsale-1\r\n\n  sale.2_b  \n"));
  assert.equal(response.status, 200);
  assert.equal(response.headers.get("cache-control"), "no-store");
  const body = await response.text();
  if (process.env.WRITE_FIXTURE) (await import("node:fs")).writeFileSync(FIXTURE, body);
  assert.equal(body, readFileSync(FIXTURE, "utf8"));
});

test("lasts VALID_DAYS from the request, an empty list included", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: 5_000_000 });
  const { list } = await (await ask(env("# nobody\n", { VALID_DAYS: "10" }))).json();
  assert.deepEqual(list, {
    format_version: 1,
    issued_unix: 5000,
    expires_unix: 5000 + 10 * 86400,
    revoked: [],
  });
});

test("never signs when something is wrong", async (t) => {
  t.mock.method(console, "error", () => {});
  for (const bad of [
    env(null),
    env("sale 1"),
    env("sale-1", { LIST_KEY: undefined }),
    env("sale-1", { LIST_KEY: "not a key" }),
    env("sale-1", { VALID_DAYS: "0" }),
    env("sale-1", { REVOKED: undefined }),
    env(Array.from({ length: 6000 }, (_, i) => `licence-${i}`).join("\n")),
  ]) {
    const response = await ask(bad);
    assert.equal(response.status, 500);
    assert.doesNotMatch(await response.text(), /signature/);
  }
});

test("answers GET and HEAD only", async () => {
  assert.equal((await ask(env("sale-1"), "POST")).status, 405);
  const head = await ask(env("sale-1"), "HEAD");
  assert.equal(head.status, 200);
  assert.equal(await head.text(), "");
});
