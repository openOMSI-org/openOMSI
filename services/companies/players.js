// Which devices are one player. A device is its key; a player who never linked anything is simply
// the key of their only device. Members of a company are players, not devices.

import { Refused, sha256 } from "./logic.js";

const DAY = 24 * 3600 * 1000;
export const CODE_MS = 10 * 60 * 1000;
export const FORGET_MS = 2 * 365 * DAY;
const MAX_DEVICES = 10;
const LETTERS = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789"; // 32, without those that look alike

const nameOf = (v) => String(v ?? "").replace(/\p{C}/gu, "").trim().slice(0, 40);
const codeOf = (v) => String(v ?? "").toUpperCase().replace(/[^A-Z0-9]/g, "");

export class Players {
  constructor(sql) {
    this.sql = sql;
    sql.exec("CREATE TABLE IF NOT EXISTS devices (key TEXT PRIMARY KEY, player TEXT NOT NULL, name TEXT NOT NULL, seen INTEGER NOT NULL, removed INTEGER NOT NULL DEFAULT 0)");
    sql.exec("CREATE INDEX IF NOT EXISTS devices_of ON devices (player)");
    sql.exec("CREATE TABLE IF NOT EXISTS steam (account TEXT PRIMARY KEY, player TEXT NOT NULL UNIQUE)");
    sql.exec("CREATE TABLE IF NOT EXISTS codes (hash TEXT PRIMARY KEY, player TEXT NOT NULL, until INTEGER NOT NULL)");
    sql.exec("CREATE TABLE IF NOT EXISTS joined (player TEXT NOT NULL, company TEXT NOT NULL, name TEXT NOT NULL, waiting INTEGER NOT NULL, PRIMARY KEY (player, company))");
  }

  rows(text, ...values) { return this.sql.exec(text, ...values).toArray(); }
  one(text, ...values) { return this.rows(text, ...values)[0] ?? null; }

  who(key, now) {
    const d = this.one("SELECT player, seen, removed FROM devices WHERE key = ?", key);
    if (!d) return key;
    if (d.removed) throw new Refused(401, "This device was removed. Sign in through Steam, or use a code from another device.");
    if (d.seen < now - DAY) this.sql.exec("UPDATE devices SET seen = ? WHERE key = ?", now, key);
    return d.player;
  }

  steamOf(player) { return this.one("SELECT account FROM steam WHERE player = ?", player)?.account ?? null; }

  view(key, now) {
    const me = this.who(key, now);
    const devices = this.rows("SELECT key, name, seen FROM devices WHERE player = ? AND removed = 0 ORDER BY seen DESC, key", me);
    return {
      me,
      steam: this.steamOf(me) !== null,
      devices: devices.map((d) => ({ id: d.key, name: d.name, seen: d.seen, here: d.key === key })),
      companies: this.rows("SELECT company, name, waiting FROM joined WHERE player = ? ORDER BY name, company", me).map((c) => ({ id: c.company, name: c.name, waiting: !!c.waiting })),
    };
  }

  #put(key, player, name, now) {
    this.sql.exec("INSERT OR REPLACE INTO devices (key, player, name, seen, removed) VALUES (?, ?, ?, ?, 0)", key, player, nameOf(name), now);
  }

  // Before a device becomes another player's: what it was itself must not be left without anybody.
  #move(key, player, name, now) {
    const d = this.one("SELECT player, removed FROM devices WHERE key = ?", key);
    const was = d?.removed ? null : d?.player ?? key;
    if (was !== player) {
      if (was && this.one("SELECT 1 FROM joined WHERE player = ?", was)) throw new Refused(409, "Leave the companies of this device first.");
      if (this.one("SELECT COUNT(*) AS n FROM devices WHERE player = ? AND removed = 0", player).n >= MAX_DEVICES) throw new Refused(409, "You have too many devices. Remove one first.");
    }
    this.#put(key, player, name, now);
  }

  async code(key, name, now) {
    const letters = crypto.getRandomValues(new Uint8Array(10));
    const code = [...letters].map((b) => LETTERS[b % 32]).join("");
    const hash = await sha256(code);
    const me = this.who(key, now);
    this.#put(key, me, name, now);
    this.sql.exec("DELETE FROM codes WHERE player = ? OR until <= ?", me, now);
    this.sql.exec("INSERT INTO codes VALUES (?, ?, ?)", hash, me, now + CODE_MS);
    return { code: `${code.slice(0, 5)}-${code.slice(5)}`, until: now + CODE_MS };
  }

  async useCode(key, code, name, now) {
    const hash = await sha256(codeOf(code));
    const c = this.one("SELECT player FROM codes WHERE hash = ? AND until > ?", hash, now);
    if (!c) throw new Refused(409, "This code does not work. Ask your other device for a new one.");
    this.#move(key, c.player, name, now);
    this.sql.exec("DELETE FROM codes WHERE hash = ?", hash);
  }

  // `account` is the one the friends service knows the player by; it has asked Steam.
  steam(key, account, name, now) {
    const known = this.one("SELECT player FROM steam WHERE account = ?", account)?.player;
    if (known) return this.#move(key, known, name, now);
    const me = this.who(key, now);
    if (this.steamOf(me)) throw new Refused(409, "You already have another Steam account here.");
    this.#put(key, me, name, now);
    this.sql.exec("INSERT INTO steam VALUES (?, ?)", account, me);
  }

  // `account`: the Steam account shown with the request, or null.
  remove(key, device, account, now) {
    const me = this.who(key, now);
    if (key === device) throw new Refused(409, "Remove this device from another one.");
    const steam = this.steamOf(me);
    if (steam && steam !== account) throw new Refused(409, "Sign in through Steam first.");
    if (!this.one("SELECT 1 FROM devices WHERE key = ? AND player = ?", device, me)) throw new Refused(409, "This device is not there any more.");
    this.#put(key, me, this.one("SELECT name FROM devices WHERE key = ?", key)?.name, now);
    this.sql.exec("UPDATE devices SET removed = 1 WHERE key = ?", device);
    this.sql.exec("DELETE FROM codes WHERE player = ?", me);
  }

  forget(key, now) {
    const me = this.who(key, now);
    if (this.one("SELECT 1 FROM joined WHERE player = ?", me)) throw new Refused(409, "Leave your companies first.");
    this.#erase(me);
  }

  #erase(player) {
    for (const table of ["devices", "steam", "codes"]) this.sql.exec(`DELETE FROM ${table} WHERE player = ?`, player);
  }

  // What a company said to `player`; which of `ids` signed in through Steam.
  note(player, company, told, ids) {
    if (told.company || told.waiting) {
      const now = { name: told.company?.name ?? "", waiting: told.waiting ? 1 : 0 };
      const was = this.one("SELECT name, waiting FROM joined WHERE player = ? AND company = ?", player, company);
      if (was?.name !== now.name || was?.waiting !== now.waiting) this.sql.exec("INSERT OR REPLACE INTO joined VALUES (?, ?, ?, ?)", player, company, now.name, now.waiting);
    } else if (told.gone || !told.error) {
      this.sql.exec("DELETE FROM joined WHERE player = ? AND company = ?", player, company);
    }
    return ids.filter((id) => this.steamOf(id) !== null);
  }

  sweep(now) {
    this.sql.exec("DELETE FROM codes WHERE until <= ?", now);
    const old = this.rows("SELECT player FROM devices GROUP BY player HAVING MAX(seen) <= ? AND player NOT IN (SELECT player FROM joined)", now - FORGET_MS);
    for (const { player } of old) this.#erase(player);
  }
}
