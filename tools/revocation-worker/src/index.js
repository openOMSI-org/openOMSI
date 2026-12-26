// The list of withdrawn openOMSI licences. Every request signs a fresh one, so there is no
// cron job, no upload and nothing to renew. See ../README.md.
//
// The game verifies the bytes by writing them out again itself: the order of the keys below
// and the compact JSON are part of the format (crates/omsi-pack/src/revocation.rs).

const ID = /^[A-Za-z0-9._-]{1,128}$/;
const LIMIT = 48 * 1024;

// One ID a line; blank lines and # comments are ignored. A line that is not an ID is an
// error: skipping it would let a mistyped withdrawal pass as done.
function withdrawn(text) {
  const ids = [];
  for (const [n, line] of text.split("\n").entries()) {
    const id = line.trim();
    if (id === "" || id.startsWith("#")) continue;
    if (!ID.test(id)) throw new Error(`line ${n + 1} of "revoked" is not a licence ID`);
    ids.push(id);
  }
  return ids;
}

async function signedList(env) {
  if (!env.LIST_KEY) throw new Error("the secret LIST_KEY is missing");
  const days = Number(env.VALID_DAYS ?? 3);
  if (!Number.isInteger(days) || days < 1 || days > 365) {
    throw new Error("VALID_DAYS must be a whole number from 1 to 365");
  }
  // (a missing key is a set-up mistake, never an empty list)
  const text = await env.REVOKED.get("revoked");
  if (text === null) throw new Error('the KV key "revoked" is missing');
  const now = Math.floor(Date.now() / 1000);
  const list = {
    format_version: 1,
    issued_unix: now,
    expires_unix: now + days * 86400,
    revoked: withdrawn(text),
  };
  const key = await crypto.subtle.importKey(
    "jwk",
    JSON.parse(env.LIST_KEY),
    { name: "Ed25519" },
    false,
    ["sign"],
  );
  const signature = await crypto.subtle.sign(
    "Ed25519",
    key,
    new TextEncoder().encode(JSON.stringify(list)),
  );
  const body = JSON.stringify({ list, signature: [...new Uint8Array(signature)] });
  if (body.length > LIMIT) throw new Error("the list is larger than the game accepts");
  return body;
}

export default {
  async fetch(request, env) {
    const headers = { "Cache-Control": "no-store" };
    if (request.method !== "GET" && request.method !== "HEAD") {
      return new Response(null, { status: 405, headers: { ...headers, Allow: "GET, HEAD" } });
    }
    try {
      const body = await signedList(env);
      headers["Content-Type"] = "application/json";
      return new Response(request.method === "HEAD" ? null : body, { headers });
    } catch (error) {
      // (only what is wrong with the set-up: nothing about who asked)
      console.error(error.message);
      return new Response("the list cannot be signed\n", { status: 500, headers });
    }
  },
};
