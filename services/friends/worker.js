// The friends lists of openOMSI (see README.md beside this file).
//
//   GET  /steam?port=&challenge=          -> Steam's sign-in page
//   GET  /steam/back                      -> the launcher on this computer, with a code
//   POST /v1/sign-in {code, verifier, name} -> {token}
//   POST /v1/owner {ticket}, /v1/sign-out, /v1/delete   Authorization: Bearer -> 204
//   GET  /v1/live  (WebSocket)              Authorization: Bearer
//        in:  {do: "status", playing, map, join}, {do: "name", name}, {do: "ask", code},
//             {do: "accept" | "remove" | "block", id}, {do: "code"}, and "ping"
//        out: {list: {me, friends, asks, asked, blocked}}, {friend, online}, {refused}

import { DurableObject } from "cloudflare:workers";
import { Limiter, sourceKey } from "../serverlist/logic.js";
import { readCapped } from "../tunnels/logic.js";
import { Friends, Refused, sha256, statusOf } from "./logic.js";
import { ownerOf, signInAddress, steamIdOf } from "./steam.js";

const SWEEP_MS = 10 * 60 * 1000;
const SILENT_MS = 5 * 60 * 1000; // the launcher pings every 2 minutes
const MAX_BODY = 20_000;
const MAX_MESSAGE = 1024;
const MAX_LIVE = 8; // launchers of one account at a time
const MAX_HELD = 64; // its connections, with those closed here whose other end has not closed yet

const answer = (r) => (r.body ? Response.json(r.body, { status: r.status, headers: { "Cache-Control": "no-store" } }) : new Response(null, { status: r.status }));

// (an exception loses its class on its way out of the object)
async function told(f) {
  try {
    const body = await f();
    return { status: body ? 200 : 204, body };
  } catch (e) {
    if (e instanceof Refused) return { status: e.status, body: { error: e.message } };
    throw e;
  }
}

export class Book extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.friends = new Friends(ctx.storage.sql);
    this.talk = new Limiter(60, 60 * 1000);
    ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair("ping", "pong"));
    ctx.blockConcurrencyWhile(async () => {
      if ((await ctx.storage.getAlarm()) === null) await ctx.storage.setAlarm(Date.now() + SWEEP_MS);
    });
  }

  signedIn(steamId, nonce, challenge) { return told(async () => ({ code: await this.friends.signedIn(steamId, nonce, challenge, Date.now()) })); }

  signIn(source, body) { return told(() => this.friends.finish(source, body, Date.now())); }

  async #mine(token, f) {
    return told(async () => {
      const id = await this.friends.whose(token, Date.now());
      if (!id) throw new Refused(401, "Sign in again.");
      await f(id);
    });
  }

  owner(token, steamId) {
    return this.#mine(token, async (id) => {
      if (!steamId) throw new Refused(400, "Steam did not confirm that this account owns OMSI 2.");
      const fresh = await this.friends.owned(id, steamId);
      this.show(fresh ? [id, ...this.friends.friends(id)] : [id]);
    });
  }

  // (for services/companies: whose sign-in this is, or null)
  who(token) { return this.friends.whose(token, Date.now()); }

  async signOutOthers(token) {
    const id = await this.friends.signOutOthers(token, Date.now());
    if (!id) return;
    const mine = await sha256(token);
    for (const ws of this.ctx.getWebSockets(id)) if (!this.ctx.getTags(ws).includes(mine)) this.end(ws);
  }

  signOut(token) {
    return this.#mine(token, async () => {
      const hash = await sha256(token);
      await this.friends.signOut(token);
      for (const ws of this.ctx.getWebSockets(hash)) this.end(ws);
    });
  }

  remove(token) {
    return this.#mine(token, (id) => {
      for (const ws of this.ctx.getWebSockets(id)) this.end(ws);
      const others = this.friends.near(id);
      this.friends.forget(id);
      this.show(others);
    });
  }

  async fetch(request) {
    const token = (request.headers.get("Authorization") ?? "").replace(/^Bearer /, "");
    // (before `whose`: nothing may come between its answer and the new connection)
    const hash = await sha256(token);
    const id = await this.friends.whose(token, Date.now());
    if (!id) return new Response(null, { status: 401 });
    const held = this.ctx.getWebSockets(id);
    if (held.length >= MAX_HELD) return new Response(null, { status: 429 });
    const open = held.filter((ws) => ws.readyState === WebSocket.OPEN).sort((a, b) => b.deserializeAttachment().at - a.deserializeAttachment().at);
    for (const ws of open.slice(MAX_LIVE - 1)) this.end(ws, 1008);
    const [client, server] = Object.values(new WebSocketPair());
    this.ctx.acceptWebSocket(server, [id, hash]);
    server.serializeAttachment({ id, at: Date.now(), status: statusOf(null) });
    this.show([id]);
    this.tell(id);
    return new Response(null, { status: 101, webSocket: client });
  }

  live(id, without) {
    const now = Date.now();
    const seen = (ws) => Math.max(ws.deserializeAttachment().at, this.ctx.getWebSocketAutoResponseTimestamp(ws)?.getTime() ?? 0);
    const all = this.ctx.getWebSockets(id).filter((ws) => ws !== without && ws.readyState === WebSocket.OPEN && seen(ws) > now - SILENT_MS);
    const states = all.map((ws) => ws.deserializeAttachment().status);
    return states.find((s) => s.join) ?? states.find((s) => s.playing) ?? states[0] ?? null;
  }

  send(id, what) {
    for (const ws of this.ctx.getWebSockets(id)) {
      try { ws.send(what); } catch {}
    }
  }

  show(ids) {
    for (const id of new Set(ids)) {
      if (this.ctx.getWebSockets(id).length && this.friends.account(id)) this.send(id, JSON.stringify({ list: this.friends.view(id, (f) => this.live(f)) }));
    }
  }

  tell(id, without) {
    const news = JSON.stringify({ friend: id, online: this.live(id, without) });
    for (const f of this.friends.friends(id)) this.send(f, news);
  }

  webSocketMessage(ws, text) {
    // (Cloudflare delivers what comes after `close` until the other end has closed as well)
    if (ws.readyState !== WebSocket.OPEN) return;
    const was = ws.deserializeAttachment();
    if (typeof text !== "string" || text.length > MAX_MESSAGE || !this.talk.allow(was.id, Date.now())) return this.end(ws, 1008);
    try {
      const m = JSON.parse(text);
      if (m?.do === "status") {
        const status = statusOf(m);
        if (JSON.stringify(status) === JSON.stringify(was.status)) return;
        ws.serializeAttachment({ ...was, status });
        this.tell(was.id);
      } else this.show(this.friends.act(was.id, m ?? {}, Date.now()));
    } catch (e) {
      if (!(e instanceof Refused || e instanceof SyntaxError)) throw e;
      ws.send(JSON.stringify({ refused: e instanceof Refused ? e.message : "not JSON" }));
    }
  }

  end(ws, code = 4001) {
    const { id } = ws.deserializeAttachment();
    try { ws.close(code); } catch {}
    this.tell(id, ws);
  }

  webSocketClose(ws, code) { this.end(ws, code >= 3000 ? code : 1000); }

  webSocketError(ws) { this.tell(ws.deserializeAttachment().id, ws); }

  async alarm() {
    const now = Date.now();
    this.talk.sweep(now);
    this.friends.sweep(now);
    for (const ws of this.ctx.getWebSockets()) {
      const seen = Math.max(ws.deserializeAttachment().at, this.ctx.getWebSocketAutoResponseTimestamp(ws)?.getTime() ?? 0);
      if (seen <= now - SILENT_MS) this.end(ws, 1001);
    }
    await this.ctx.storage.setAlarm(now + SWEEP_MS);
  }
}

const page = (text, status) => new Response(text + "\n", { status, headers: { "Content-Type": "text/plain; charset=utf-8", "Cache-Control": "no-store" } });

async function steam(url, env, book) {
  const port = Number(url.searchParams.get("port"));
  const challenge = url.searchParams.get("challenge") ?? "";
  if (!Number.isInteger(port) || port < 1024 || port > 65535 || !/^[\w-]{43}$/.test(challenge)) return page("Start the sign-in from the openOMSI launcher.", 400);
  const back = `${url.origin}/steam/back?port=${port}&challenge=${challenge}`;
  if (url.pathname === "/steam") return Response.redirect(signInAddress(back), 302);
  const id = await steamIdOf(url.searchParams, back, Date.now());
  if (!id) return page("Steam did not confirm the sign-in. Try again from the openOMSI launcher.", 403);
  const r = await book.signedIn(id, url.searchParams.get("openid.response_nonce"), challenge);
  if (!r.body.code) return page("This sign-in was used already. Try again from the openOMSI launcher.", r.status);
  return new Response(null, { status: 302, headers: { Location: `http://127.0.0.1:${port}/?code=${r.body.code}&challenge=${challenge}`, "Cache-Control": "no-store", "Referrer-Policy": "no-referrer" } });
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    const book = env.BOOK.get(env.BOOK.idFromName("openomsi"));
    const source = sourceKey(request.headers.get("CF-Connecting-IP") ?? "");
    try {
      if (!(await env.LIMIT.limit({ key: source })).success) return page("Too many requests. Try again in a minute.", 429);
      if (request.method === "GET" && (url.pathname === "/steam" || url.pathname === "/steam/back")) return await steam(url, env, book);
      if (request.method === "GET" && url.pathname === "/v1/live") {
        return request.headers.get("Upgrade") === "websocket" ? await book.fetch(request) : page("WebSocket only", 426);
      }
      if (request.method !== "POST" || !url.pathname.startsWith("/v1/")) return page("openOMSI friends", url.pathname === "/" ? 200 : 404);
      const text = await readCapped(request, MAX_BODY);
      let body = null;
      try { body = JSON.parse(text || "{}"); } catch {}
      if (!body || typeof body !== "object") return answer({ status: 400, body: { error: "not JSON" } });
      const token = (request.headers.get("Authorization") ?? "").replace(/^Bearer /, "");
      if (url.pathname === "/v1/sign-in") return answer(await book.signIn(source, body));
      if (url.pathname === "/v1/owner") return answer(await book.owner(token, await ownerOf(body.ticket, Date.now())));
      if (url.pathname === "/v1/sign-out") return answer(await book.signOut(token));
      if (url.pathname === "/v1/delete") return answer(await book.remove(token));
      return page("openOMSI friends", 404);
    } catch (e) {
      console.error("openOMSI friends:", e);
      return page("unavailable", 503);
    }
  },
};
