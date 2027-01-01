// Which devices are one player. A device is its key; a player is a number drawn at random when a key
// first needs one, and never a key itself: a key without a row here is nobody, whatever it was before.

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
    sql.exec("CREATE TABLE IF NOT EXISTS devices (key TEXT PRIMARY KEY, player TEXT NOT NULL, name TEXT NOT NULL, seen INTEGER NOT NULL)");
    sql.exec("CREATE INDEX IF NOT EXISTS devices_of ON devices (player)");
    sql.exec("CREATE TABLE IF NOT EXISTS steam (account TEXT PRIMARY KEY, player TEXT NOT NULL UNIQUE)");
    sql.exec("CREATE TABLE IF NOT EXISTS codes (hash TEXT PRIMARY KEY, player TEXT NOT NULL, until INTEGER NOT NULL)");
    sql.exec("CREATE TABLE IF NOT EXISTS joined (player TEXT NOT NULL, company TEXT NOT NULL, name TEXT NOT NULL, waiting INTEGER NOT NULL, PRIMARY KEY (player, company))");
    sql.exec("CREATE INDEX IF NOT EXISTS joined_to ON joined (company)");
  }

  rows(text, ...values) { return this.sql.exec(text, ...values).toArray(); }
  one(text, ...values) { return this.rows(text, ...values)[0] ?? null; }

  // The player with this key, or null.
  who(key, now) {
    const d = this.one("SELECT player, seen FROM devices WHERE key = ?", key);
    if (!d) return null;
    if (d.seen < now - DAY) this.sql.exec("UPDATE devices SET seen = ? WHERE key = ?", now, key);
    return d.player;
  }

  // The same, for a key that founds, joins or links something.
  enter(key, now) {
    const known = this.who(key, now);
    if (known) return known;
    const player = crypto.randomUUID().replaceAll("-", "");
    this.#put(key, player, "", now);
    return player;
  }

  steamOf(player) { return this.one("SELECT account FROM steam WHERE player = ?", player)?.account ?? null; }

  view(key, now, name = "") {
    const me = this.who(key, now);
    this.sql.exec("UPDATE devices SET name = ? WHERE key = ? AND name = ''", nameOf(name), key);
    const devices = this.rows("SELECT key, name, seen FROM devices WHERE player = ? ORDER BY seen DESC, key", me);
    return {
      me,
      steam: !!me && this.steamOf(me) !== null,
      devices: devices.map((d) => ({ id: d.key, name: d.name, seen: d.seen, here: d.key === key })),
      companies: this.rows("SELECT company, name, waiting FROM joined WHERE player = ? ORDER BY name, company", me).map((c) => ({ id: c.company, name: c.name, waiting: !!c.waiting })),
    };
  }

  #put(key, player, name, now) {
    this.sql.exec("INSERT OR REPLACE INTO devices (key, player, name, seen) VALUES (?, ?, ?, ?)", key, player, nameOf(name), now);
  }

  // Before a device becomes another player's: what it was itself must not be left without anybody.
  // With Steam it always gets in: on a full list in place of the device unused the longest.
  #move(key, player, name, now, steam = false) {
    const was = this.who(key, now), added = was !== player;
    let replaced = false;
    if (was !== player) {
      if (was && this.one("SELECT 1 FROM joined WHERE player = ?", was)) throw new Refused(409, "Leave the companies of this device first.");
      if (this.one("SELECT COUNT(*) AS n FROM devices WHERE player = ?", player).n >= MAX_DEVICES) {
        if (!steam) throw new Refused(409, "You have too many devices. Remove one first.");
        this.sql.exec("DELETE FROM devices WHERE key = (SELECT key FROM devices WHERE player = ? ORDER BY seen, key LIMIT 1)", player);
        this.sql.exec("DELETE FROM codes WHERE player = ?", player);
        replaced = true;
      }
    }
    this.#put(key, player, name, now);
    if (was && was !== player && !this.one("SELECT 1 FROM devices WHERE player = ?", was)) this.#erase(was);
    return { added, replaced };
  }

  async code(key, name, now) {
    const letters = crypto.getRandomValues(new Uint8Array(10));
    const code = [...letters].map((b) => LETTERS[b % 32]).join("");
    const hash = await sha256(code);
    const me = this.enter(key, now);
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

  // `account` is the one the friends service knows the player by; it has asked Steam. Whether the
  // device was added to a player there was, and whether another one went for it.
  steam(key, account, name, now) {
    const known = this.one("SELECT player FROM steam WHERE account = ?", account)?.player;
    if (known) return this.#move(key, known, name, now, true);
    const me = this.enter(key, now);
    if (this.steamOf(me)) throw new Refused(409, "You already have another Steam account here.");
    this.#put(key, me, name, now);
    this.sql.exec("INSERT INTO steam VALUES (?, ?)", account, me);
    return { added: false, replaced: false };
  }

  drop(key) { this.sql.exec("DELETE FROM devices WHERE key = ?", key); }

  // `account`: the Steam account shown with the request, or null.
  removable(key, device, account, now) {
    const me = this.who(key, now);
    if (key === device) throw new Refused(409, "Remove this device from another one.");
    if (!me || typeof device !== "string" || !this.one("SELECT 1 FROM devices WHERE key = ? AND player = ?", device, me)) throw new Refused(409, "This device is not there any more.");
    const steam = this.steamOf(me);
    if (steam && steam !== account) throw new Refused(409, "Sign in through Steam first.");
    return me;
  }

  remove(key, device, account, now) {
    const me = this.removable(key, device, account, now);
    this.sql.exec("DELETE FROM devices WHERE key = ?", device);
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

  // A company that is no longer there, for its members and for those who waited.
  closed(company) { this.sql.exec("DELETE FROM joined WHERE company = ?", company); }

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
    this.sql.exec("DELETE FROM steam WHERE player NOT IN (SELECT player FROM devices)");
  }
}
