// Where a company's members drive together right now: one room a map, told by the game that hosts it.

import { Refused } from "./logic.js";

export const ALIVE_MS = 150 * 1000; // the host says every minute that it is still there
export const OPENING_MS = 4 * 60 * 1000; // who opens a room loads the map first
const MAX_ROOMS = 20;

const keyOf = (map) => map.replaceAll("\\", "/").trim().toLowerCase();
const is = (v, form) => typeof v === "string" && form.test(v);

export class Rooms {
  constructor(sql) {
    this.sql = sql;
    sql.exec("CREATE TABLE IF NOT EXISTS rooms (key TEXT PRIMARY KEY, map TEXT NOT NULL, host TEXT NOT NULL, code TEXT NOT NULL, session TEXT NOT NULL, players INTEGER NOT NULL, until INTEGER NOT NULL)");
  }

  // `members`: the room of somebody who is no longer one is nobody's.
  #open(members, now) {
    return this.sql.exec("SELECT * FROM rooms WHERE until > ?", now).toArray().filter((r) => members.has(r.host));
  }

  /** Nothing is kept of a room that is over or whose host is no longer a member. */
  sweep(members, now) {
    for (const { key, host, until } of this.sql.exec("SELECT key, host, until FROM rooms").toArray()) {
      if (until <= now || !members.has(host)) this.sql.exec("DELETE FROM rooms WHERE key = ?", key);
    }
  }

  /** When the first room is over if nobody speaks for it; null without one. */
  next() { return this.sql.exec("SELECT MIN(until) AS until FROM rooms").toArray()[0].until; }

  #put(...room) { this.sql.exec("INSERT OR REPLACE INTO rooms VALUES (?, ?, ?, ?, ?, ?, ?)", ...room); }

  list(members, now) {
    return this.#open(members, now).map(({ map, host, code, players }) => ({ map, host, players, opening: !code }));
  }

  act(by, { do: what, map, code, session, after, players, hosts }, members, now) {
    if (!is(map, /^[^\p{C}]{1,200}$/u)) throw new Refused(400, "This order cannot be read");
    const key = keyOf(map), open = this.#open(members, now), room = open.find((r) => r.key === key);
    if (what === "enter") {
      if (room?.code) return { code: room.code };
      if (room && room.host !== by) return { opening: room.host };
      // (who will not host only asks for the code)
      if (hosts === false) return {};
      if (!room && open.length >= MAX_ROOMS) throw new Refused(409, "This company has too many maps open");
      this.#put(key, map, by, "", "", 0, now + OPENING_MS);
      return { host: true };
    }
    if (what === "tell") {
      if (!is(code, /^[\w .:+/=-]{4,600}$/) || !is(session, /^\w{1,40}$/)) throw new Refused(400, "This order cannot be read");
      // (a room that changed hands goes on as the same one; any other stays beside it, unknown here)
      const ours = !room || (room.host === by && !room.code) || room.session === session || (!!room.session && room.session === after);
      if (!ours || (!room && open.length >= MAX_ROOMS)) return { known: false };
      this.#put(key, map, by, code, session, Math.min(Math.max(Math.trunc(players) || 1, 1), 1000), now + ALIVE_MS);
      return { known: true };
    }
    if (what === "close") {
      if (room?.host === by && room.session === session) this.sql.exec("DELETE FROM rooms WHERE key = ?", key);
      return { known: false };
    }
    throw new Refused(400, "This order cannot be read");
  }
}
