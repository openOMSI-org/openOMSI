// The companies of openOMSI (see README.md beside this file).
//
//   POST /v1/companies        {nonce, name, depot, player}  -> {id, company}
//   POST /v1/companies/<id>   {}                            -> {company}
//   POST /v1/companies/<id>   {order: {id, act}}            -> {company}, {closed: true} once the last member has left
//   Refused: {error}, with gone: true when the company does not exist or who asks is not in it
//
// Every request is signed: X-Key, X-Time, X-Sign (`whoAsks` in logic.js).

import { DurableObject } from "cloudflare:workers";
import { sourceKey } from "../serverlist/logic.js";
import { readCapped } from "../tunnels/logic.js";
import { Counts, KEEP_MS, MAX_BODY, Refused, companyId, dayOf, newSeed, rulesOf, whoAsks } from "./logic.js";
import module from "./rules.wasm";

const DAY_MS = 24 * 3600 * 1000;
const A_DAY = { found: 5, join: 20 }; // by one address
const ask = rulesOf(() => new WebAssembly.Instance(module, {}).exports);

// (an exception loses its class on its way out of the object)
function told(f) {
  try {
    return { status: 200, body: f() };
  } catch (e) {
    if (e instanceof Refused) return { status: e.status, body: { error: e.message, gone: e.gone } };
    throw e;
  }
}

// A refusal to somebody who is not a member says so in a way a program can read.
function asked(company, by, act, question) {
  try {
    return ask(question);
  } catch (e) {
    if (!(e instanceof Refused) || act === "join" || company.members.some((m) => m.id === by)) throw e;
    throw new Refused(403, e.message, true);
  }
}

export class Company extends DurableObject {
  #read() {
    // (looking for a company that does not exist writes nothing)
    const { sql } = this.ctx.storage;
    if (!sql.exec("SELECT 1 FROM sqlite_master WHERE name = 'company'").toArray().length) return null;
    const row = sql.exec("SELECT body FROM company").toArray()[0];
    return row ? JSON.parse(row.body) : null;
  }

  #keep(company) {
    const { sql } = this.ctx.storage;
    sql.exec("CREATE TABLE IF NOT EXISTS company (one INTEGER PRIMARY KEY CHECK (one = 1), body TEXT NOT NULL)");
    sql.exec("INSERT OR REPLACE INTO company VALUES (1, ?)", JSON.stringify(company));
  }

  async #opened() {
    const at = await this.ctx.storage.getAlarm();
    const until = Date.now() + KEEP_MS;
    if (at === null || at < until - DAY_MS) await this.ctx.storage.setAlarm(until);
  }

  async found(id, by, { name, depot, player }) {
    const r = told(() => {
      let company = this.#read();
      if (!company) {
        ({ company } = ask({ ask: "found", id, name, depot, player, by, today: dayOf(Date.now()), seed: newSeed() }));
        this.#keep(company);
      }
      return { id, company: ask({ ask: "view", company, by }).view };
    });
    if (r.status === 200) await this.#opened();
    return r;
  }

  async act(by, order) {
    let closed = false;
    const r = told(() => {
      let company = this.#read();
      if (!company) throw new Refused(404, "This company does not exist any more", true);
      if (order) {
        const answer = asked(company, by, order.act?.do, { ask: "order", company, by, today: dayOf(Date.now()), order });
        closed = answer === "closed";
        if (closed) return { closed };
        if (answer.company) this.#keep(company = answer.company);
      }
      // (who asked to join or has just left sees nothing of it)
      if (!company.members.some((m) => m.id === by)) {
        const waiting = company.waiting.some((m) => m.id === by);
        if (order || waiting) return { waiting };
      }
      return { company: asked(company, by, null, { ask: "view", company, by }).view };
    });
    if (closed) await this.#delete();
    else if (r.status === 200) await this.#opened();
    return r;
  }

  async #delete() {
    await this.ctx.storage.deleteAlarm();
    await this.ctx.storage.deleteAll();
  }

  alarm() { return this.#delete(); }
}

export class Door extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.counts = new Counts(ctx.storage.sql);
  }

  async may(what, source) {
    if ((await this.ctx.storage.getAlarm()) === null) await this.ctx.storage.setAlarm(Date.now() + DAY_MS);
    return this.counts.allow(what, source, A_DAY[what], Date.now());
  }

  async alarm() {
    if (this.counts.sweep(Date.now())) await this.ctx.storage.setAlarm(Date.now() + DAY_MS);
  }
}

const answer = ({ status, body }) => Response.json(body, { status, headers: { "Cache-Control": "no-store" } });
const refused = (status, error) => answer({ status, body: { error } });

export default {
  async fetch(request, env) {
    const { pathname } = new URL(request.url);
    const at = /^\/v1\/companies(?:\/([0-9a-f]{32}))?$/.exec(pathname);
    if (request.method !== "POST" || !at) return new Response("openOMSI companies\n", { status: pathname === "/" ? 200 : 404 });
    const source = sourceKey(request.headers.get("CF-Connecting-IP") ?? "");
    if (!(await env.LIMIT.limit({ key: source })).success) return refused(429, "Too many requests. Try again in a minute.");
    try {
      const text = await readCapped(request, MAX_BODY);
      if (text === null) return refused(413, "This order is too long.");
      const by = await whoAsks(request.headers, pathname, text, Date.now());
      let body = null;
      try { body = JSON.parse(text); } catch {}
      if (!body || typeof body !== "object") return refused(400, "This order cannot be read");
      const door = env.DOOR.get(env.DOOR.idFromName("door"));
      if (at[1] && body.order?.act?.do === "join" && !(await door.may("join", source))) return refused(429, "Too many requests to join today.");
      if (at[1]) return answer(await env.COMPANY.get(env.COMPANY.idFromName(at[1])).act(by, body.order));
      const id = await companyId(by, body.nonce);
      if (!(await door.may("found", source))) return refused(429, "Too many companies founded today.");
      return answer(await env.COMPANY.get(env.COMPANY.idFromName(id)).found(id, by, body));
    } catch (e) {
      if (e instanceof Refused) return refused(e.status, e.message);
      throw e;
    }
  },
};
