// What a crash report may hold, how reports are grouped and how long they are kept.

export const KEEP_DAYS = 30;
export const MAX_BODY = 12_000;
export const MAX_PER_DAY = 3000;
// (one crash everybody has, or somebody's flood of one, leaves room for the others)
export const MAX_PER_GROUP_DAY = 300;
// (the same for one sender; many players can share an address)
export const MAX_PER_SOURCE_DAY = 300;
export const MAX_FAULTS = 5000;

const label = (max = 96) => (v) => typeof v === "string" && v.length <= max && /^[\p{L}\p{M}\p{N} _.,:;()+\-\[\]&'!#]+$/u.test(v);
const oneOf = (...list) => (v) => list.includes(v);
const whole = (max) => (v) => Number.isInteger(v) && v >= 0 && v <= max;
const optional = (check) => (v) => v === null || check(v);

const FIELDS = {
  v: oneOf(1),
  version: label(32),
  build: optional(label(64)),
  os: oneOf("windows", "macos", "linux", "android", "ios"),
  arch: optional(label(16)),
  os_version: optional(label()),
  end: oneOf("crash", "error", "device_lost", "vanished"),
  exit: optional((v) => typeof v === "string" && /^(0x[0-9a-f]{8}|signal \d{1,3})$/.test(v)),
  phase: oneOf("loading", "driving"),
  minutes: whole(100_000),
  message: optional((v) => typeof v === "string" && v.length <= 80 && /^[A-Za-z#:`()=!_ ]+$/.test(v)),
  file: optional((v) => typeof v === "string" && v.length <= 160 && /^(crates\/[\w\-./]+|[\w\-.]+)\.rs$/.test(v) && !v.includes("..")),
  line: optional(whole(1_000_000)),
  stack: (v) => Array.isArray(v) && v.length <= 24 && v.every((s) => typeof s === "string" && s.length <= 200 && /^[\w:<>{}#&*[\](),.$'=;+\- ]+$/.test(s)),
  gpu: optional(label()),
  driver: optional(label()),
  backend: optional(label(16)),
  ram_gb: optional(whole(4096)),
  vram_gb: optional(whole(1024)),
  preset: optional(label(32)),
  map: optional(label()),
  bus: optional(label()),
};

/** The report when it has exactly the known fields, each as it should be; else null. */
export function checked(body) {
  if (!body || typeof body !== "object" || Array.isArray(body)) return null;
  const keys = Object.keys(FIELDS);
  if (Object.keys(body).length !== keys.length) return null;
  return keys.every((k) => Object.hasOwn(body, k) && FIELDS[k](body[k])) ? body : null;
}

/** What reports of the same fault have in common. The line is left out: it moves with every version. */
export function titleOf(r) {
  if (r.file) return `${r.end}: ${r.message ?? "error"} in ${r.file}`;
  const gpu = (r.gpu ?? "unknown").split(" ")[0];
  const module = r.stack?.map((s) => /^([\w.\-]+)\+0x/.exec(s)?.[1]).find(Boolean);
  const where = `${r.message ? `: ${r.message}` : ""}${module ? ` in ${module}` : ""}`;
  return `${r.end}${r.exit ? ` (${r.exit})` : ""}${where} while ${r.phase}, ${r.os}, ${gpu}`;
}

export const dayOf = (ms) => new Date(ms).toISOString().slice(0, 10);

export class Reports {
  constructor(sql) {
    this.sql = sql;
    sql.exec("CREATE TABLE IF NOT EXISTS reports (day TEXT NOT NULL, title TEXT NOT NULL, version TEXT NOT NULL, os TEXT NOT NULL, body TEXT NOT NULL)");
    sql.exec("CREATE INDEX IF NOT EXISTS by_title ON reports (title, day)");
    sql.exec("CREATE INDEX IF NOT EXISTS by_day ON reports (day)");
    this.day = null;
  }

  /** Whether the day, or this fault in it, has all the reports it may have. */
  full(report, now) {
    const day = dayOf(now);
    if (this.day !== day) {
      this.day = day;
      this.counts = new Map(this.sql.exec("SELECT title, COUNT(*) AS n FROM reports WHERE day = ? GROUP BY title", day).toArray().map((r) => [r.title, r.n]));
      this.total = [...this.counts.values()].reduce((a, b) => a + b, 0);
    }
    return this.total >= MAX_PER_DAY || (this.counts.get(titleOf(report)) ?? 0) >= MAX_PER_GROUP_DAY;
  }

  add(report, now) {
    if (this.full(report, now)) return false;
    const day = dayOf(now), title = titleOf(report);
    this.sql.exec("INSERT INTO reports (day, title, version, os, body) VALUES (?, ?, ?, ?, ?)", day, title, report.version, report.os, JSON.stringify(report));
    this.counts.set(title, (this.counts.get(title) ?? 0) + 1);
    this.total++;
    return true;
  }

  forget(now) {
    this.sql.exec("DELETE FROM reports WHERE day <= ?", dayOf(now - (KEEP_DAYS - 1) * 86_400_000));
  }

  /** The MAX_FAULTS most frequent faults, and how often each came: [its place in `faults`, day, version, system, reports]. */
  groups() {
    const field = (name) => `json_extract(body, '$.${name}') AS "${name}"`;
    const faults = this.sql.exec(`SELECT title, ${["end", "message", "file", "exit", "phase"].map(field).join(", ")} FROM (SELECT title, MAX(body) AS body, COUNT(*) AS n, MAX(day) AS day FROM reports GROUP BY title ORDER BY n DESC, day DESC LIMIT ${MAX_FAULTS})`).toArray();
    const places = new Map(faults.map(({ title }, i) => [title, i]));
    // shortcut: the newest 20000 counts, enough for hundreds of faults a day; page them if that is reached
    const counts = this.sql.exec("SELECT title, day, version, os, COUNT(*) AS n FROM reports GROUP BY title, day, version, os ORDER BY day DESC LIMIT 20000").toArray();
    return { faults, counts: counts.filter((c) => places.has(c.title)).map((c) => [places.get(c.title), c.day, c.version, c.os, c.n]) };
  }

  group(title) {
    return this.sql.exec("SELECT day, body FROM reports WHERE title = ? ORDER BY day DESC LIMIT 200", title).toArray().map((r) => ({ day: r.day, ...JSON.parse(r.body) }));
  }
}
