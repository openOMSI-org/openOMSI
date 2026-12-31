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

const after = (date, days) => new Date(Date.parse(date) + days * 86400000).toISOString().slice(0, 10);

/** Monday 0 to Sunday 6, as the bits of a line's `days`. */
const weekday = (date) => (new Date(Date.parse(date)).getUTCDay() + 6) % 7;

/** The first departure of a line's rule in one day's timetable: the trips with passengers of
 * the tours that set out that day, leaving between the rule's first and last departure.
 * `null`: none. */
export function departureOf(rule, lines, date) {
  const same = (a, b) => String(a).trim().toLowerCase() === String(b).trim().toLowerCase();
  const line = lines.find((l) => l.user_allowed && same(l.name, rule.line));
  const from = rule.start * 60;
  // (a last departure before the first runs past midnight)
  const to = (rule.end + (rule.end < rule.start ? 1440 : 0)) * 60;
  let best = null;
  for (const tour of line?.tours || []) {
    // (`runs` also marks yesterday's night tour, for its trips past midnight; only a tour
    // that sets out on the day has it as its next run)
    if (!tour.runs || tour.next_run !== date || (rule.tour && !same(rule.tour, tour.number) && !same(rule.tour, tour.id))) continue;
    for (const trip of tour.trips) {
      if (!trip.line.trim() || trip.stops.length < 2 || trip.arrival <= trip.departure) continue;
      if (trip.departure < from || trip.departure > to + 59 || (best && trip.departure >= best.leaves)) continue;
      best = { map: rule.map, line: line.name, tour: tour.id ?? tour.number, number: tour.number, first: trip.index, leaves: trip.departure };
    }
  }
  return best;
}

/** The next day from `date` the line runs on and has a departure, looking two weeks ahead;
 * `linesOn(date)` reads that day's timetable. `null`: none. */
export async function nextDeparture(rule, date, linesOn) {
  for (let i = 0; i < 14; i++) {
    const day = after(date, i);
    if (!hasDay(rule.days, weekday(day))) continue;
    const found = departureOf(rule, await linesOn(day), day);
    if (found) return { ...found, date: day };
  }
  return null;
}
