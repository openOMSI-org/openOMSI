// Backup tunnels for openOMSI's multiplayer (see README.md beside this file).
//
//   POST /v1/open   -> {name, key, url, token}
//   POST /v1/close  {name, key} -> 204
//
// and the short codes of hosted sessions:
//
//   POST /v1/code/hold  {session, protocol, open?, code?, key?} -> {code, key}
//   POST /v1/code/find  {code} -> {session, protocol}
//   POST /v1/code/drop  {code, key} -> 204

import { DurableObject } from "cloudflare:workers";
import { sourceKey } from "../serverlist/logic.js";
import { Codes } from "./codes.js";
import { Tunnels, SWEEP_MS, readCapped } from "./logic.js";

const json = (body, status = 200) => Response.json(body, { status, headers: { "Cache-Control": "no-store" } });

function cloudflare(token) {
  return async (method, path, body) => {
    const r = await fetch("https://api.cloudflare.com/client/v4" + path, {
      method,
      headers: { Authorization: "Bearer " + token, "Content-Type": "application/json" },
      body: body && JSON.stringify(body),
      signal: AbortSignal.timeout(10000),
    });
    if (r.status === 404) return null;
    const j = await r.json();
    if (!j.success) throw new Error(`${method} ${path.split("?")[0]}: ${r.status} ${JSON.stringify(j.errors)}`);
    return j.result;
  };
}

// (the status page of a game's gateway, `ServerInfo` in crates/omsi-net/src/ws.rs)
async function probe(url) {
  try {
    const r = await fetch(url + "/status", { redirect: "manual", signal: AbortSignal.timeout(8000) });
    const j = r.status === 200 ? JSON.parse(await readCapped(r, 65536)) : null;
    return typeof j?.name === "string" && "max_players" in j;
  } catch {
    return false;
  }
}

export class Pool extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.tunnels = new Tunnels(ctx.storage, cloudflare(env.CF_API_TOKEN), probe, { account: env.ACCOUNT_ID, zone: env.ZONE_ID, domain: env.ZONE_NAME });
  }

  open(ip) { return this.tunnels.open(ip, Date.now()); }

  close(body) { return this.tunnels.close(body); }

  async alarm() {
    try { await this.tunnels.sweep(Date.now()); } catch (e) {
      console.error("openOMSI tunnels:", e);
      await this.ctx.storage.setAlarm(Date.now() + SWEEP_MS);
    }
  }
}

export class CodeBook extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.codes = new Codes(ctx.storage);
  }

  hold(ip, body) { return this.codes.hold(ip, body, Date.now()); }

  find(ip, body) { return this.codes.find(ip, body, Date.now()); }

  drop(ip, body) { return this.codes.drop(body); }

  alarm() { return this.codes.sweep(Date.now()); }
}

const PATHS = ["/v1/open", "/v1/close", "/v1/code/hold", "/v1/code/find", "/v1/code/drop"];

export default {
  async fetch(request, env) {
    const path = new URL(request.url).pathname;
    if (request.method !== "POST" || !PATHS.includes(path)) return new Response("openOMSI tunnels\n", { status: path === "/" ? 200 : 404 });
    try {
      const pool = env.POOL.get(env.POOL.idFromName("openomsi"));
      const source = sourceKey(request.headers.get("CF-Connecting-IP") || "");
      if (path === "/v1/open") {
        const r = await pool.open(source);
        return json(r.body, r.status);
      }
      const text = await readCapped(request, 1024);
      if (text === null) return json({ error: "too big" }, 400);
      let body;
      try { body = JSON.parse(text); } catch { return json({ error: "not JSON" }, 400); }
      if (path.startsWith("/v1/code/")) {
        const r = await env.CODES.get(env.CODES.idFromName("openomsi"))[path.slice(9)](source, body);
        return r.body ? json(r.body, r.status) : new Response(null, { status: r.status });
      }
      await pool.close(body);
      return new Response(null, { status: 204 });
    } catch (e) {
      console.error("openOMSI tunnels:", e);
      return json({ error: "unavailable" }, 503);
    }
  },
};
