// Accounts and friends, apart from Cloudflare's runtime so that `node --test` can try them.
import { Limiter, cleanText, hex } from "../serverlist/logic.js";

export const MAX_FRIENDS = 200;
export const MAX_ASKS = 50;
export const SIGN_IN_MS = 2 * 60 * 1000;
export const KEEP_MS = 2 * 365 * 86_400_000;
export const TOKEN_MS = 180 * 86_400_000;
const HOUR = 60 * 60 * 1000;
const ACCOUNTS_PER_HOUR = 5;
const ASKS_PER_HOUR = 60;
const NAMES_PER_HOUR = 10;
const DAY = 24 * HOUR;
const CODE = /^[CDFHJKMNPQRTVWXY2-9]{8}$/;
const ALPHABET = "CDFHJKMNPQRTVWXY23456789";
// (what shows nothing or turns the text around: a name must not pass for another, or for none)
const UNSEEN = /[\p{Cf}\u115f\u1160\u2800\u3164\uffa0]/u;
// (a player's place in a session, hashed by the game: only somebody in that session can tell which)
const SEAT = /^[0-9a-f]{32}$/;
const JOIN = /^OPENOMSI-([A-Z0-9]{4}|[A-Z0-9]{6})$/;

const random = (n) => crypto.getRandomValues(new Uint8Array(n));
export const sha256 = async (text) => hex(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text))));
const base64url = (bytes) => btoa(String.fromCharCode(...bytes)).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
export const challengeOf = async (verifier) => base64url(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(verifier))));

export class Refused extends Error {
  constructor(status, why) { super(why); this.status = status; }
}

function drawCode() {
  let c = "";
  while (c.length < 8) for (const b of random(16)) if ((b & 31) < ALPHABET.length && c.length < 8) c += ALPHABET[b & 31];
  return c;
}

const clean = (v, max) => (UNSEEN.test(v) ? null : cleanText(v, max));

export function nameOf(v) {
  const name = clean(v, 32);
  if (!name) throw new Refused(400, "This name is not allowed.");
  return name;
}

/** What a player's launcher says of its game, cut to what friends may see. */
export function statusOf(s) {
  const playing = s?.playing === true;
  return {
    playing,
    map: (playing && clean(s.map, 80)) || "",
    join: playing && typeof s.join === "string" && JOIN.test(s.join) ? s.join : null,
    seat: playing && typeof s.seat === "string" && SEAT.test(s.seat) ? s.seat : null,
  };
}

export class Friends {
  constructor(sql) {
    this.sql = sql;
    this.fresh = new Limiter(ACCOUNTS_PER_HOUR, HOUR);
    this.asking = new Limiter(ASKS_PER_HOUR, HOUR);
    this.naming = new Limiter(NAMES_PER_HOUR, HOUR);
    sql.exec("CREATE TABLE IF NOT EXISTS accounts (id TEXT PRIMARY KEY, code TEXT NOT NULL UNIQUE, name TEXT NOT NULL, steam TEXT NOT NULL UNIQUE, owns INTEGER NOT NULL DEFAULT 0, seen INTEGER NOT NULL)");
    sql.exec("CREATE INDEX IF NOT EXISTS accounts_seen ON accounts (seen)");
    sql.exec("CREATE TABLE IF NOT EXISTS tokens (hash TEXT PRIMARY KEY, account TEXT NOT NULL, seen INTEGER NOT NULL)");
    sql.exec("CREATE INDEX IF NOT EXISTS tokens_of ON tokens (account)");
    sql.exec("CREATE INDEX IF NOT EXISTS tokens_seen ON tokens (seen)");
    // kind: friend (a row each way), ask (from one to the other), block
    sql.exec("CREATE TABLE IF NOT EXISTS links (a TEXT NOT NULL, b TEXT NOT NULL, kind TEXT NOT NULL, PRIMARY KEY (a, b))");
    sql.exec("CREATE INDEX IF NOT EXISTS links_to ON links (b)");
    sql.exec("CREATE TABLE IF NOT EXISTS sign_ins (code TEXT PRIMARY KEY, steam TEXT NOT NULL, challenge TEXT NOT NULL, until INTEGER NOT NULL)");
    sql.exec("CREATE TABLE IF NOT EXISTS nonces (nonce TEXT PRIMARY KEY, until INTEGER NOT NULL)");
    sql.exec("CREATE TABLE IF NOT EXISTS secrets (name TEXT PRIMARY KEY, value TEXT NOT NULL)");
  }

  rows(text, ...values) { return this.sql.exec(text, ...values).toArray(); }

  one(text, ...values) { return this.rows(text, ...values)[0] ?? null; }

  // A SteamID is public, and few enough to hash them all: the hash needs a key of its own.
  async steamKey(steamId) {
    let salt = this.one("SELECT value FROM secrets WHERE name = 'steam'")?.value;
    if (!salt) {
      this.sql.exec("INSERT OR IGNORE INTO secrets (name, value) VALUES ('steam', ?)", hex(random(32)));
      salt = this.one("SELECT value FROM secrets WHERE name = 'steam'").value;
    }
    return sha256(`${salt}:${steamId}`);
  }

  /** Steam said who this is: a code for the launcher that holds the challenge's verifier. */
  async signedIn(steamId, nonce, challenge, now) {
    const steam = await this.steamKey(steamId);
    const code = hex(random(32));
    const hash = await sha256(code);
    if (this.one("SELECT 1 FROM nonces WHERE nonce = ?", nonce)) throw new Refused(400, "Sign in again.");
    this.sql.exec("INSERT INTO nonces (nonce, until) VALUES (?, ?)", nonce, now + HOUR);
    this.sql.exec("INSERT INTO sign_ins (code, steam, challenge, until) VALUES (?, ?, ?, ?)", hash, steam, challenge, now + SIGN_IN_MS);
    return code;
  }

  /** The launcher's end of a sign-in: a token of the account this Steam account has here, made now if need be. */
  async finish(source, { code, verifier, name }, now) {
    const [hash, challenge] = [await sha256(String(code)), await challengeOf(String(verifier))];
    const pending = this.one("SELECT * FROM sign_ins WHERE code = ?", hash);
    this.sql.exec("DELETE FROM sign_ins WHERE code = ?", hash);
    if (!pending || pending.until <= now || pending.challenge !== challenge) throw new Refused(400, "Sign in again.");
    const known = this.one("SELECT id FROM accounts WHERE steam = ?", pending.steam)?.id;
    return this.token(known ?? this.create(source, name, pending.steam, now), now);
  }

  create(source, name, steam, now) {
    const shown = clean(name, 32) || "Driver"; // (it can be changed later, a sign-in on Steam would be lost)
    if (!this.fresh.allow(source, now)) throw new Refused(429, "Too many requests. Try again later.");
    // (the same after a deleted account: who blocked it stays rid of it)
    const id = steam.slice(0, 32);
    this.sql.exec("INSERT INTO accounts (id, code, name, steam, seen) VALUES (?, ?, ?, ?, ?)", id, this.freeCode(), shown, steam, now);
    return id;
  }

  freeCode() {
    let code;
    do code = drawCode(); while (this.one("SELECT 1 FROM accounts WHERE code = ?", code));
    return code;
  }

  /** `steamId` owns OMSI 2, says a ticket of Steam's: counts for that Steam account only. Whether that is new. */
  async owned(id, steamId) {
    const steam = await this.steamKey(steamId), me = this.account(id);
    if (me.steam !== steam) throw new Refused(403, "This copy of OMSI 2 belongs to another Steam account.");
    this.sql.exec("UPDATE accounts SET owns = 1 WHERE id = ?", id);
    return !me.owns;
  }

  async token(id, now) {
    const token = hex(random(32));
    const hash = await sha256(token);
    this.sql.exec("INSERT INTO tokens (hash, account, seen) VALUES (?, ?, ?)", hash, id, now);
    this.sql.exec("UPDATE accounts SET seen = ? WHERE id = ?", now, id);
    return { token };
  }

  async whose(token, now) {
    const hash = await sha256(String(token));
    const known = this.one("SELECT account, seen FROM tokens WHERE hash = ?", hash);
    if (!known || known.seen <= now - TOKEN_MS) return null;
    if (known.seen < now - DAY) {
      this.sql.exec("UPDATE tokens SET seen = ? WHERE hash = ?", now, hash);
      this.sql.exec("UPDATE accounts SET seen = ? WHERE id = ?", now, known.account);
    }
    return known.account;
  }

  async signOutOthers(token, now) {
    const id = await this.whose(token, now);
    if (id) this.sql.exec("DELETE FROM tokens WHERE account = ? AND hash <> ?", id, await sha256(String(token)));
    return id;
  }

  async signOut(token) { this.sql.exec("DELETE FROM tokens WHERE hash = ?", await sha256(String(token))); }

  account(id) { return this.one("SELECT * FROM accounts WHERE id = ?", id); }

  link(a, b) { return this.one("SELECT kind FROM links WHERE a = ? AND b = ?", a, b)?.kind ?? null; }

  put(a, b, kind) { this.sql.exec("INSERT INTO links (a, b, kind) VALUES (?, ?, ?) ON CONFLICT (a, b) DO UPDATE SET kind = excluded.kind WHERE kind != excluded.kind", a, b, kind); }

  count(id, kind) { return this.one("SELECT COUNT(*) AS n FROM links WHERE a = ? AND kind = ?", id, kind).n; }

  befriend(a, b) {
    if (this.count(a, "friend") >= MAX_FRIENDS) throw new Refused(409, "Your friends list is full.");
    if (this.count(b, "friend") >= MAX_FRIENDS) throw new Refused(409, "This player's friends list is full.");
    this.put(a, b, "friend");
    this.put(b, a, "friend");
  }

  /** What `me` asks for; answers the accounts whose list changed. */
  act(me, m, now) {
    if (m.do === "name") {
      const name = nameOf(m.name);
      if (name === this.account(me).name) return [me];
      if (!this.naming.allow(me, now)) throw new Refused(429, "Too many requests. Try again later.");
      this.sql.exec("UPDATE accounts SET name = ? WHERE id = ?", name, me);
      return [me, ...this.friends(me)];
    }
    if (m.do === "code") {
      if (!this.naming.allow(me, now)) throw new Refused(429, "Too many requests. Try again later.");
      this.sql.exec("UPDATE accounts SET code = ? WHERE id = ?", this.freeCode(), me);
      return [me];
    }
    if (m.do === "ask") {
      if (!this.asking.allow(me, now)) throw new Refused(429, "Too many requests. Try again later.");
      const code = String(m.code).toUpperCase().replace(/[\s-]/g, "");
      const them = CODE.test(code) ? this.one("SELECT id FROM accounts WHERE code = ?", code)?.id : null;
      if (!them) throw new Refused(404, "Nobody has this code.");
      if (them === me) throw new Refused(400, "This is your own code.");
      const [mine, theirs] = [this.link(me, them), this.link(them, me)];
      if (mine === "friend") return [];
      if (mine === "ask" && theirs !== "ask") return [me];
      if (theirs === "ask") {
        this.befriend(me, them);
        return [me, them];
      }
      if (this.count(me, "ask") >= MAX_ASKS) throw new Refused(409, "Too many of your requests are waiting for an answer.");
      // (somebody who blocked me does not see it, and I am not told)
      this.put(me, them, "ask");
      return [me, them];
    }
    const them = String(m.id);
    if (!this.account(them)) return [me];
    const mine = this.link(me, them), nothingOfTheirs = [null, "block"].includes(this.link(them, me));
    if (m.do === "accept") {
      if (this.link(them, me) !== "ask") throw new Refused(404, "This request is gone.");
      this.befriend(me, them);
    } else if (m.do === "remove") {
      if (!mine && nothingOfTheirs) return [me];
      this.sql.exec("DELETE FROM links WHERE a = ? AND b = ?", me, them);
      this.sql.exec("DELETE FROM links WHERE a = ? AND b = ? AND kind != 'block'", them, me);
    } else if (m.do === "block") {
      // (the same answer to somebody they blocked as to somebody they removed)
      if (!mine && nothingOfTheirs) throw new Refused(404, "This player is not in your list.");
      if (mine === "block" && nothingOfTheirs) return [me];
      this.put(me, them, "block");
      this.sql.exec("DELETE FROM links WHERE a = ? AND b = ? AND kind != 'block'", them, me);
    } else throw new Refused(400, "unknown request");
    return [me, them];
  }

  friends(id) { return this.rows("SELECT b FROM links WHERE a = ? AND kind = 'friend'", id).map((r) => r.b); }

  /** Everybody whose list names `id`, or whom its list names. */
  near(id) { return this.rows("SELECT b AS x FROM links WHERE a = ? UNION SELECT a AS x FROM links WHERE b = ?", id, id).map((r) => r.x); }

  /** Everything `id`'s launcher shows. `live(id)`: the status of an account that is online, else null. */
  view(id, live) {
    const me = this.account(id);
    const people = (text) => this.rows(text, id).map((r) => ({ id: r.id, name: r.name, owns: !!r.owns }));
    return {
      me: { name: me.name, code: me.code, owns: !!me.owns },
      friends: people("SELECT x.* FROM links l JOIN accounts x ON x.id = l.b WHERE l.a = ? AND l.kind = 'friend'").map((f) => ({ ...f, online: live(f.id) })),
      // (an ask of somebody I blocked stays unseen)
      asks: people("SELECT x.* FROM links l JOIN accounts x ON x.id = l.a WHERE l.b = ? AND l.kind = 'ask' AND NOT EXISTS (SELECT 1 FROM links k WHERE k.a = l.b AND k.b = l.a AND k.kind = 'block')"),
      asked: people("SELECT x.* FROM links l JOIN accounts x ON x.id = l.b WHERE l.a = ? AND l.kind = 'ask'"),
      blocked: people("SELECT x.* FROM links l JOIN accounts x ON x.id = l.b WHERE l.a = ? AND l.kind = 'block'"),
    };
  }

  /** The account and all that names it, but for the blocks of others: it could come back. */
  forget(id) {
    this.sql.exec("DELETE FROM links WHERE a = ? OR (b = ? AND kind != 'block')", id, id);
    this.sql.exec("DELETE FROM tokens WHERE account = ?", id);
    this.sql.exec("DELETE FROM accounts WHERE id = ?", id);
  }

  sweep(now) {
    this.fresh.sweep(now);
    this.asking.sweep(now);
    this.naming.sweep(now);
    this.sql.exec("DELETE FROM sign_ins WHERE until <= ?", now);
    this.sql.exec("DELETE FROM nonces WHERE until <= ?", now);
    this.sql.exec("DELETE FROM tokens WHERE seen <= ?", now - TOKEN_MS);
    for (const { id } of this.rows("SELECT id FROM accounts WHERE seen <= ?", now - KEEP_MS)) this.forget(id);
  }
}
