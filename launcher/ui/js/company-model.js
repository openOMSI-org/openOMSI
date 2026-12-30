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
