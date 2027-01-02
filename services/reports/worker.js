// The crash reports of openOMSI (see README.md beside this file).
//
//   POST /v1/report  the fields of logic.js, nothing else     -> 204
//   GET  /v1/groups            Authorization: Bearer  -> {faults: [{title, end, message, file, exit, phase}], counts: [[fault, day, version, system, reports]]}
//   GET  /v1/group?title=...   Authorization: Bearer  -> [{day, ...report}], the newest 200

import { DurableObject } from "cloudflare:workers";
import { Counts } from "../companies/logic.js";
import { networkOf, sourceKey } from "../serverlist/logic.js";
import { MAX_BODY, MAX_PER_SOURCE_DAY, Reports, checked } from "./logic.js";

const DAY_MS = 86_400_000;

export class Store extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.reports = new Reports(ctx.storage.sql);
    this.counts = new Counts(ctx.storage.sql);
    ctx.blockConcurrencyWhile(async () => {
      if ((await ctx.storage.getAlarm()) === null) await ctx.storage.setAlarm(Date.now() + DAY_MS);
    });
  }

  async alarm() {
    this.reports.forget(Date.now());
    this.counts.sweep(Date.now());
    await this.ctx.storage.setAlarm(Date.now() + DAY_MS);
  }

  async add(report, source) {
    // (a refused report comes again, so it is not counted for its address)
    if (this.reports.full(report, Date.now())) return false;
    return (await this.counts.allow("report", source, MAX_PER_SOURCE_DAY, Date.now())) && this.reports.add(report, Date.now());
  }

  async groups() {
    return this.reports.groups();
  }

  async group(title) {
    return this.reports.group(title);
  }
}

const answer = (status) => new Response(null, { status });

async function hash(text) {
  return new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text)));
}

async function mayRead(request, env) {
  if (!env.READ_TOKEN) return false;
  const given = request.headers.get("Authorization") ?? "";
  return crypto.subtle.timingSafeEqual(await hash(given), await hash(`Bearer ${env.READ_TOKEN}`));
}

async function bodyOf(request) {
  const reader = request.body?.getReader();
  if (!reader) return "";
  const decoder = new TextDecoder();
  let text = "";
  for (let size = 0; ; ) {
    const { done, value } = await reader.read();
    if (done) return text + decoder.decode();
    size += value.byteLength;
    if (size > MAX_BODY) {
      await reader.cancel();
      return null;
    }
    text += decoder.decode(value, { stream: true });
  }
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    const store = env.STORE.get(env.STORE.idFromName("openomsi"));
    if (request.method === "POST" && url.pathname === "/v1/report") {
      // (the address counts requests for a minute in Cloudflare's limiter and, as a hash, for the day)
      const ip = request.headers.get("CF-Connecting-IP") ?? "";
      const { success } = await env.LIMIT.limit({ key: ip });
      if (!success) return answer(429);
      const text = await bodyOf(request);
      if (text === null) return answer(413);
      let report = null;
      try {
        report = checked(JSON.parse(text));
      } catch {}
      if (!report) return answer(400);
      return answer((await store.add(report, networkOf(sourceKey(ip)))) ? 204 : 429);
    }
    if (request.method === "GET" && (url.pathname === "/v1/groups" || url.pathname === "/v1/group")) {
      if (!(await mayRead(request, env))) return answer(401);
      const found = url.pathname === "/v1/groups" ? await store.groups() : await store.group(url.searchParams.get("title") ?? "");
      return Response.json(found, { headers: { "Cache-Control": "no-store" } });
    }
    return answer(404);
  },
};
