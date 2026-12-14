// The companies page's logic that needs no page: days, times, the logo's size, the fleet's
// numbers. Kept apart so that it can be tested without a window.

/** The days of a line's week, Monday is bit 0 (as `omsi_company::LineRule::days`). */
export const WEEK = [1, 2, 4, 8, 16, 32, 64];
export const ALL_DAYS = 127;
export const WEEKDAYS = 31;

export const hasDay = (days, i) => (days & WEEK[i]) !== 0;

/** `days` with day `i` turned on or off. */
export const toggleDay = (days, i) => (days ^ WEEK[i]) & ALL_DAYS;

/** Minutes after midnight as the `HH:MM` of a time input. */
export function toTime(minutes) {
  const m = Math.max(0, Math.min(1439, Math.round(Number(minutes) || 0)));
  return `${String(Math.floor(m / 60)).padStart(2, '0')}:${String(m % 60).padStart(2, '0')}`;
}

/** The minutes of an `HH:MM` text; `null` when it is none. */
export function fromTime(text) {
  const m = /^(\d{1,2}):(\d{2})$/.exec(String(text || '').trim());
  if (!m) return null;
  const h = Number(m[1]);
  const min = Number(m[2]);
  return h < 24 && min < 60 ? h * 60 + min : null;
}

/** The days as the short names of the week, for a line's summary: "Mon-Fri", "Sat, Sun", a
 * list otherwise. `names` are seven names from Monday. */
export function daysSummary(days, names) {
  const on = names.filter((_, i) => hasDay(days, i));
  if (days === ALL_DAYS) return names.join(', ');
  if (days === WEEKDAYS) return `${names[0]}-${names[4]}`;
  return on.join(', ');
}

/** The bytes a base64 text stands for. */
export function pngBytes(b64) {
  const pad = /=*$/.exec(b64)[0].length;
  return Math.floor((b64.length * 3) / 4) - pad;
}

/** The sides, in pixels, a picture is tried at until its PNG is small enough: the most the
 * game's files hold is `max` bytes. */
export const LOGO_SIDES = [128, 96, 64, 48];
export const LOGO_MAX_BYTES = 32 * 1024;

/** The first of `render(side)` (a base64 PNG, made at that side) that fits; `null` when none. */
export function fitLogo(render, max = LOGO_MAX_BYTES) {
  for (const side of LOGO_SIDES) {
    const b64 = render(side);
    if (b64 && pngBytes(b64) <= max) return b64;
  }
  return null;
}

/** The part of a picture to draw in a square: its centre, as large as it can be. */
export function coverCrop(width, height) {
  const side = Math.min(width, height);
  return { sx: Math.floor((width - side) / 2), sy: Math.floor((height - side) / 2), side };
}

/** `data:image/png;base64,…` of a logo. */
export const logoUrl = (b64) => (b64 ? `data:image/png;base64,${b64}` : '');

/** The fleet numbers a bus offers, as select options; `[]` when it lists none (the player
 * types one). `taken` are the numbers the company's other buses hold: left out. */
export function numberOptions(vehicle, taken = []) {
  const used = new Set(taken.map((n) => String(n).toLowerCase()));
  return (vehicle?.numbers || []).map(([n]) => n).filter((n) => !used.has(String(n).toLowerCase())).map((n) => [n, n]);
}

/** A fleet entry's own number counts again for its own select. */
export const otherNumbers = (fleet, id) => fleet.filter((f) => f.id !== id && f.number).map((f) => f.number);

/** A new line, for the days Monday to Friday, 06:00 to 22:00. */
export const newLine = (map = '') => ({ id: '', map, line: '', tour: '', days: WEEKDAYS, start: 360, end: 1320 });

/** A company this player owns (not one joined with somebody's invitation). */
export const isOwn = (c) => !c.membership;

/** How an open company is doing: the text, and the reason when it is not reachable. `h` is the
 * company's entry of `company_hosting`, none when it is closed. */
export function hostingLabel(h) {
  if (!h) return { text: 'Closed: nobody can join', kind: '' };
  if (h.phase === 'online') return { text: 'Open: people can join with the code', kind: 'ok' };
  if (h.phase === 'starting') return { text: 'Opening...', kind: '' };
  return { text: 'Not reachable', kind: 'warn', reason: h.error || '' };
}

/** What a join request says now: a text of the page's and its holes. */
export function joinLine(job) {
  const company = job?.company || '';
  switch (job?.phase) {
    case 'finding': return { text: 'Looking for the company...' };
    case 'asking': return company ? { text: 'Asking {company}...', vars: { company } } : { text: 'Connecting to the company...' };
    case 'waiting': return { text: 'Waiting for {company} to accept you...', vars: { company } };
    case 'joined': return { text: 'You are in {company}.', vars: { company } };
    case 'denied': return { text: 'The owner turned you down.' };
    case 'failed': return { text: job.message || 'The company could not be reached', raw: true };
    default: return { text: '' };
  }
}

/** Whether a join request has come to its end. */
export const joinDone = (job) => ['joined', 'denied', 'failed'].includes(job?.phase);

/** A name for the player to ask in with: their profile's, cut to the company's limit. */
export const memberName = (profile) => String(profile || '').trim().slice(0, 32);

/** The company's members as a list for the page: the owner first. */
export function people(c) {
  return [{ key: c.owner || 'owner', name: '', owner: true }, ...(c.members || []).map((m) => ({ key: m.key, id: m.id, name: m.name, owner: false, assignment: m.assignment || { line: '', bus: '' } }))];
}

/** A member's shift in words ("Mon-Fri 06:00-14:00"); empty when they have none. */
export function shiftText(a, names) {
  if (!a || !a.days) return '';
  return `${daysSummary(a.days, names)} ${toTime(a.start)}-${toTime(a.end)}`;
}

/** A time kept, "4 h 20 min" (a minute at the least once there is any). */
export function stayed(seconds) {
  const s = Math.max(0, Math.floor(Number(seconds) || 0));
  if (s === 0) return '0 min';
  const m = Math.max(1, Math.round(s / 60));
  return m >= 60 ? `${Math.floor(m / 60)} h ${String(m % 60).padStart(2, '0')} min` : `${m} min`;
}

/** What the host saw of a member, by their key: {key: {sessions, seconds, last}}. */
export const visitsByKey = (list) => Object.fromEntries((list || []).map((v) => [v.key, v]));

/** What a member of a joined company was given: their own line, bus and shift. */
export function myPart(c) {
  const key = c.membership?.member;
  const m = (c.members || []).find((x) => x.key === key);
  const a = m?.assignment || {};
  return {
    line: (c.lines || []).find((l) => l.id === a.line) || null,
    bus: (c.fleet || []).find((f) => f.id === a.bus) || null,
    shift: a.days ? a : null,
  };
}
