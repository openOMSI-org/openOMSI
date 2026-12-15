// Backup tunnels for openOMSI's multiplayer (see README.md beside this file).
//
//   POST /v1/open   -> {name, key, url, token}
//   POST /v1/close  {name, key} -> 204

import { DurableObject } from "cloudflare:workers";
import { sourceKey } from "../serverlist/logic.js";
import { Tunnels, SWEEP_MS } from "./logic.js";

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
    const j = r.status === 200 ? await r.json() : null;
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

  async open(ip) {
    if (!(await this.ctx.storage.getAlarm())) await this.ctx.storage.setAlarm(Date.now() + SWEEP_MS);
    return this.tunnels.open(ip, Date.now());
  }

  close(body) { return this.tunnels.close(body); }

  async alarm() {
    let left = true;
    try { left = await this.tunnels.sweep(Date.now()); } catch (e) { console.error("openOMSI tunnels:", e); }
    if (left) await this.ctx.storage.setAlarm(Date.now() + SWEEP_MS);
  }
}

export default {
  async fetch(request, env) {
    const path = new URL(request.url).pathname;
    if (request.method !== "POST" || !["/v1/open", "/v1/close"].includes(path)) return new Response("openOMSI tunnels\n", { status: path === "/" ? 200 : 404 });
    try {
      const pool = env.POOL.get(env.POOL.idFromName("openomsi"));
      if (path === "/v1/open") {
        const r = await pool.open(sourceKey(request.headers.get("CF-Connecting-IP") || ""));
        return json(r.body, r.status);
      }
      const text = await request.text();
      if (text.length > 1024) return json({ error: "too big" }, 400);
      let body;
      try { body = JSON.parse(text); } catch { return json({ error: "not JSON" }, 400); }
      await pool.close(body);
      return new Response(null, { status: 204 });
    } catch (e) {
      console.error("openOMSI tunnels:", e);
      return json({ error: "unavailable" }, 503);
    }
  },
};
