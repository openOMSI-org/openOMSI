// The companies' address service of openOMSI (see README.md beside this file). A company's
// owner, with the company open, registers the hash of its invitation code and where it can be
// reached; a player with the code asks where. One Durable Object keeps the entries in its
// storage; an entry lives three minutes past its last beat.
//
//   POST /v1/register  {hash, key, address, ts, sig}  -> {ttl, interval}   (also the beat)
//   POST /v1/unlist    {hash, key, ts, sig}           -> 204
//   GET  /v1/resolve/<hash>                           -> {address}

import { DurableObject } from "cloudflare:workers";
import { Directory, EntryStore, MAX_BODY, sourceKey } from "./logic.js";

const CORS = {
  "Access-Control-Allow-Origin": "*",
  "Access-Control-Allow-Methods": "GET, POST, OPTIONS",
  "Access-Control-Allow-Headers": "Content-Type",
};

function json(body, status = 200, extra = {}) {
  return new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json", "Cache-Control": "no-store", ...CORS, ...extra } });
}

export class Companies extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.store = new EntryStore(ctx.storage);
    // (no request is served before the entries are back from storage)
    ctx.blockConcurrencyWhile(() => this.store.load());
    this.dir = new Directory(this.store);
  }
  register(body, ip) { return this.dir.register(body, sourceKey(ip)); }
  unlist(body) { return this.dir.unlist(body); }
  resolve(hash, ip) { return this.dir.resolve(hash, sourceKey(ip)); }
}

export default {
  async fetch(request, env) {
    try {
      return await handle(request, env);
    } catch (e) {
      console.error("openOMSI companies:", e);
      return json({ error: "unavailable" }, 503, { "Retry-After": "120" });
    }
  },
};

async function bodyOf(request) {
  const declared = request.headers.get("content-length");
  if (declared && Number(declared) > MAX_BODY) return null;
  if (!request.body) return null;
  const reader = request.body.getReader();
  const chunks = [];
  let size = 0;
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      size += value.byteLength;
      if (size > MAX_BODY) {
        await reader.cancel();
        return null;
      }
      chunks.push(value);
    }
  } finally {
    reader.releaseLock();
  }
  const bytes = new Uint8Array(size);
  let offset = 0;
  for (const chunk of chunks) { bytes.set(chunk, offset); offset += chunk.byteLength; }
  try {
    const text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
    const b = JSON.parse(text);
    return b && typeof b === "object" ? b : null;
  } catch {
    return null;
  }
}

async function handle(request, env) {
  const url = new URL(request.url);
  const dir = env.COMPANIES.get(env.COMPANIES.idFromName("openomsi"));
  if (request.method === "OPTIONS") return new Response(null, { status: 204, headers: CORS });
  const ip = request.headers.get("CF-Connecting-IP") || "";
  if (request.method === "POST" && (url.pathname === "/v1/register" || url.pathname === "/v1/unlist")) {
    const b = await bodyOf(request);
    if (!b) return json({ error: "not a JSON object (or too big)" }, 400);
    const r = url.pathname === "/v1/register" ? await dir.register(b, ip) : await dir.unlist(b);
    return r.status === 204 ? new Response(null, { status: 204, headers: CORS }) : json(r.body, r.status);
  }
  const m = url.pathname.match(/^\/v1\/resolve\/([0-9a-f]{64})$/);
  if (request.method === "GET" && m) {
    const r = await dir.resolve(m[1], ip);
    return json(r.body, r.status);
  }
  return new Response("openOMSI companies: GET /v1/resolve/<hash>\n", { status: url.pathname === "/" ? 200 : 404, headers: { "Content-Type": "text/plain", ...CORS } });
}
