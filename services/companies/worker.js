// The companies of openOMSI (see README.md beside this file).
//
//   POST /v1/companies        {nonce, name, depot, player}  -> {id, company}
//   POST /v1/companies        {nonce, player, file}        -> the same, from a file of {save}
//   POST /v1/companies/<id>   {save: true}                 -> {file}, for a director (`sealed` in logic.js)
//   POST /v1/companies/<id>   {logo: true}                 -> {logo}, the base64 of a PNG or ""
//   POST /v1/companies/<id>   {}                            -> {company}
//   POST /v1/companies/<id>   {order: {id, act}}            -> {company}, {closed: true} once the last member has left
//   POST /v1/companies/<id>   {room: {do, map, ...}}        -> where its members drive together (rooms.js)
//   Refused: {error}, with gone: true when the company does not exist or who asks is not in it
//
//   POST /v1/moderate         {company, do: "look" | "rename" | "remove" | "close", member, bus, duty, note}, with the secret MODERATE_TOKEN (moderate.js)
//
//   POST /v1/player           {name}                        -> {me, steam, devices, companies}
//   POST /v1/player/code      {name}                        -> {code, until}, to type on another device
//   POST /v1/player/device    {code, name}, /steam {token, name}, /remove {device, token}, /forget {}
//     (token: the sign-in of services/friends)
//
// A company's answer also has me, the player's id in it, and steam, the ids who signed in through Steam.
// Every request is signed: X-Key, X-Time, X-Sign (`whoAsks` in logic.js).

import { DurableObject } from "cloudflare:workers";
import { networkOf, sourceKey } from "../serverlist/logic.js";
import { readCapped } from "../tunnels/logic.js";
import { Counts, KEEP_MS, MAX_BODY, MAX_FILE, Refused, companyId, dayOf, newSeed, oneSpelling, rulesOf, sealed, unsealed, whoAsks } from "./logic.js";
import { mayModerate, moderate } from "./moderate.js";
import { Players } from "./players.js";
import { Rooms } from "./rooms.js";
import module from "./rules.wasm";

const DAY_MS = 24 * 3600 * 1000;
const A_DAY = { found: 5, join: 20, code: 20, link: 20 }; // by one address
const NETWORK = 20; // times that by one IPv6 /48, which many customers of one provider may share
const closedForGood = () => new Refused(410, "This company does not exist any more");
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

const membersOf = (company) => new Set(company?.members.map((m) => m.id));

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
    this.#rooms().sweep(membersOf(company), Date.now());
  }

  async #opened() {
    const until = Date.now() + KEEP_MS;
    if (((await this.ctx.storage.get("until")) ?? 0) < until - DAY_MS) await this.ctx.storage.put("until", until);
    await this.#wake();
  }

  // The one alarm: for the first room that ends, or the company nobody has looked at any more.
  async #wake() {
    const next = Math.min(this.#rooms().next() ?? Infinity, (await this.ctx.storage.get("until")) ?? Infinity);
    const at = await this.ctx.storage.getAlarm();
    if (Number.isFinite(next) && (at === null || next < at)) await this.ctx.storage.setAlarm(next);
  }

  async found(id, by, { name, depot, player }, saved) {
    if (await this.ctx.storage.get("closed")) return told(() => { throw closedForGood(); });
    const r = told(() => {
      let company = this.#read();
      if (!company) {
        const about = { id, player, by, today: dayOf(Date.now()), seed: newSeed() };
        ({ company } = ask(saved ? { ask: "restore", file: saved.company, ...about } : { ask: "found", name, depot, ...about }));
        this.#keep(company);
        this.ctx.storage.sql.exec("CREATE TABLE IF NOT EXISTS self (id TEXT NOT NULL, origin TEXT NOT NULL)");
        this.ctx.storage.sql.exec("INSERT INTO self VALUES (?, ?)", id, saved?.from ?? id);
      }
      return { id, company: ask({ ask: "view", company, by, today: dayOf(Date.now()) }).view };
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
      const view = asked(company, by, null, { ask: "view", company, by, today: dayOf(Date.now()) }).view;
      return { company: view, rooms: this.#rooms().list(membersOf(company), Date.now()) };
    });
    if (closed) await this.#delete();
    else if (r.status === 200) await this.#opened();
    return r;
  }

  async logo(by) {
    return told(() => {
      const company = this.#read();
      if (!membersOf(company).has(by)) throw new Refused(403, "You are not a member of this company", true);
      return { logo: company.logo ?? "" };
    });
  }

  #self() { return this.ctx.storage.sql.exec("SELECT id, origin FROM self").one(); }

  async save(by) {
    const r = told(() => {
      const company = this.#read();
      if (!company) throw new Refused(404, "This company does not exist any more", true);
      return asked(company, by, null, { ask: "save", company, by });
    });
    if (r.status !== 200) return r;
    try {
      return { status: 200, body: { file: await sealed(this.env.SAVE_KEY, this.#self().origin, r.body.file, Date.now()) } };
    } catch (e) {
      return told(() => { throw e; });
    }
  }

  /** Files of it from before now bring nothing back any more: a name or a whole company was taken down. */
  async outdate() { await this.ctx.storage.put("outdated", Date.now()); }

  async reads(savedAt) { return savedAt > ((await this.ctx.storage.get("outdated")) ?? 0); }

  async moderate(order) {
    let gone = false;
    const r = told(() => {
      let company = this.#read();
      if (!company) throw new Refused(404, "This company does not exist any more");
      if (order.do !== "look") {
        company = moderate(company, order, newSeed().toString(16).slice(0, 6));
        gone = !company;
        if (gone) return { closed: true };
        this.#keep(company);
      }
      const people = (list) => list.map(({ id, name, role }) => ({ id, name, role }));
      const buses = company.firm.buses.map(({ id, model }) => ({ id, model: model.name, number: company.records?.[id]?.number, plate: company.records?.[id]?.plate, maker: model.maker, link: model.link, notes: company.records?.[id]?.notes }));
      const duties = company.board.map(({ id, member, shift: { line, from, to } }) => ({ id, member, line, from, to }));
      return { name: company.name, about: company.about, logo: company.logo, origin: this.#self().origin, depots: company.firm.depots.map((d) => d.name), notes: company.notes, buses, duties, members: people(company.members), waiting: people(company.waiting) };
    });
    if (gone) await this.ctx.storage.put("closed", true);
    // (members are not in the file)
    if (gone || (r.status === 200 && order.do === "rename" && order.member === undefined)) {
      await this.outdate();
      const { id, origin } = this.#self();
      if (origin !== id) await only(this.env.COMPANY, origin).outdate();
    }
    if (gone) await this.#delete();
    return r;
  }

  #rooms() { return new Rooms(this.ctx.storage.sql); }

  async room(by, what) {
    const r = told(() => {
      const company = this.#read(), members = membersOf(company);
      if (!members.has(by)) throw new Refused(403, "You are not a member of this company", true);
      return this.#rooms().act(by, what, members, Date.now());
    });
    if (r.status === 200) await this.#wake();
    return r;
  }

  // (nobody may come in between: they would be told yes by a company that is about to go)
  #delete() {
    return this.ctx.blockConcurrencyWhile(async () => {
      const { id } = this.#self();
      await only(this.env.PLAYERS, "everybody").closed(id);
      const { storage } = this.ctx;
      await storage.deleteAlarm();
      if (!(await storage.get(["closed", "outdated"])).size) return storage.deleteAll();
      // (the marks have to stay: nowhere is it said that deleteAll and a put after it happen together)
      storage.transactionSync(() => {
        const tables = storage.sql.exec("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE '\\_cf%' ESCAPE '\\' AND name NOT LIKE 'sqlite%'").toArray();
        for (const { name } of tables) storage.sql.exec(`DROP TABLE "${name}"`);
        storage.kv.delete("until");
      });
    });
  }

  async alarm() {
    const company = this.#read();
    if (!company) return;
    if (((await this.ctx.storage.get("until")) ?? Infinity) <= Date.now()) return this.#delete();
    this.#rooms().sweep(membersOf(company), Date.now());
    await this.#wake();
  }
}

export class Door extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.counts = new Counts(ctx.storage.sql);
  }

  async may(what, source) {
    if ((await this.ctx.storage.getAlarm()) === null) await this.ctx.storage.setAlarm(Date.now() + DAY_MS);
    const now = Date.now(), network = networkOf(source);
    if (!(await this.counts.allow(what, source, A_DAY[what], now))) return false;
    return network === source || this.counts.allow(what, network, A_DAY[what] * NETWORK, now);
  }

  async alarm() {
    if (this.counts.sweep(Date.now())) await this.ctx.storage.setAlarm(Date.now() + DAY_MS);
  }
}

// The players and their devices, all in one object.
export class Everybody extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.players = new Players(ctx.storage.sql);
    ctx.blockConcurrencyWhile(async () => {
      if ((await ctx.storage.getAlarm()) === null) await ctx.storage.setAlarm(Date.now() + DAY_MS);
    });
  }

  who(key) { return this.players.who(key, Date.now()); }

  enter(key) { return this.players.enter(key, Date.now()); }

  drop(key) { this.players.drop(key); }

  closed(company) { this.players.closed(company); }

  note(...what) { return this.players.note(...what); }

  async act(key, what, body, account) {
    const now = Date.now(), p = this.players;
    let linked;
    try {
      if (what === "code") return { status: 200, body: await p.code(key, body.name, now) };
      if (what === "device") await p.useCode(key, body.code, body.name, now);
      if (what === "steam") linked = p.steam(key, account, body.name, now);
      if (what === "removable") p.removable(key, body.device, account, now);
      if (what === "remove") p.remove(key, body.device, account, now);
      if (what === "forget") p.forget(key, now);
    } catch (e) {
      return told(() => { throw e; });
    }
    return { ...told(() => p.view(key, now, body.name)), ...linked };
  }

  async alarm() {
    this.players.sweep(Date.now());
    await this.ctx.storage.setAlarm(Date.now() + DAY_MS);
  }
}

const answer = ({ status, body }) => Response.json(body, { status, headers: { "Cache-Control": "no-store" } });
const only = (space, name) => space.get(space.idFromName(name));

async function player(key, what, body, source, env) {
  const everybody = only(env.PLAYERS, "everybody");
  const counted = { device: "code", code: "link" }[what];
  if (counted && !(await only(env.DOOR, "door").may(counted, source))) throw new Refused(429, "Too many codes tried today.");
  let account = null;
  const friends = only(env.FRIENDS, "openomsi");
  if (["steam", "remove"].includes(what) && typeof body.token === "string") account = await friends.who(body.token);
  if (what === "steam" && !account) throw new Refused(401, "Sign in through Steam first.");
  // (whoever has the removed device could sign it in again with what it still holds)
  if (what === "remove" && account) {
    const may = await everybody.act(key, "removable", body, account);
    if (may.status !== 200) return may;
    await friends.signOutOthers(body.token);
  }
  const r = await everybody.act(key, what, body, account);
  // (its sign-in may have been ended while the device was being added)
  if (r.added && !(await friends.who(body.token))) {
    await everybody.drop(key);
    throw new Refused(401, "Sign in through Steam first.");
  }
  if (r.replaced) await friends.signOutOthers(body.token);
  return r;
}

async function moderated(request, source, env) {
  if (!(await env.LIMIT.limit({ key: source })).success) return answer({ status: 429, body: {} });
  if (!(await mayModerate(request.headers, env.MODERATE_TOKEN))) return answer({ status: 401, body: {} });
  const order = await request.json().catch(() => null);
  if (!/^[0-9a-f]{32}$/.test(order?.company)) return answer({ status: 400, body: {} });
  return answer(await only(env.COMPANY, order.company).moderate(order));
}

async function company(key, id, body, source, env) {
  const everybody = only(env.PLAYERS, "everybody"), door = only(env.DOOR, "door");
  const act = id && body.order?.act;
  const saved = !id && body.file ? await unsealed(env.SAVE_KEY, body.file) : null;
  const what = !id ? "found" : act?.do === "join" ? "join" : null;
  if (what && !(await door.may(what, source))) throw new Refused(429, what === "join" ? "Too many requests to join today." : "Too many companies founded today.");
  const by = what ? await everybody.enter(key) : await everybody.who(key);
  if (!by) return { status: 403, body: { error: "You are not a member of this company", gone: true } };
  if (id && body.room) return only(env.COMPANY, id).room(by, body.room);
  if (id && body.save) return only(env.COMPANY, id).save(by);
  if (id && body.logo) return only(env.COMPANY, id).logo(by);
  let r;
  if (id) {
    if (what === "join") act.name = oneSpelling(act.name);
    r = await only(env.COMPANY, id).act(by, body.order);
  } else {
    id = await companyId(by, body.nonce);
    if (saved && !(await only(env.COMPANY, saved.from).reads(saved.at))) throw closedForGood();
    r = await only(env.COMPANY, id).found(id, by, { ...body, player: oneSpelling(body.player) }, saved);
  }
  const { members = [], waiting = [] } = r.body.company ?? {};
  const steam = await everybody.note(by, id, r.body, [...members, ...waiting].map((m) => m.id));
  return { status: r.status, body: { ...r.body, me: by, steam } };
}

export default {
  async fetch(request, env) {
    const { pathname } = new URL(request.url);
    const at = /^\/v1\/(?:(companies)(?:\/([0-9a-f]{32}))?|player(?:\/(code|device|steam|remove|forget))?)$/.exec(pathname);
    const moderating = pathname === "/v1/moderate";
    if (request.method !== "POST" || !(at || moderating)) return new Response("openOMSI companies\n", { status: pathname === "/" ? 200 : 404 });
    const source = sourceKey(request.headers.get("CF-Connecting-IP") ?? "");
    if (moderating) return moderated(request, source, env);
    try {
      if (!(await env.LIMIT.limit({ key: source })).success) throw new Refused(429, "Too many requests. Try again in a minute.");
      const text = await readCapped(request, pathname === "/v1/companies" ? MAX_FILE : MAX_BODY);
      if (text === null) throw new Refused(413, "This order is too long.");
      const key = await whoAsks(request.headers, pathname, text, Date.now());
      let body = null;
      try { body = JSON.parse(text); } catch {}
      if (!body || typeof body !== "object") throw new Refused(400, "This order cannot be read");
      return answer(at[1] ? await company(key, at[2], body, source, env) : await player(key, at[3], body, source, env));
    } catch (e) {
      if (e instanceof Refused) return answer({ status: e.status, body: { error: e.message } });
      throw e;
    }
  },
};
