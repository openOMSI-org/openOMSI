// Career: what the page works out for itself, free of the browser (tests/career.test.mjs).

import { SENTENCES } from './career-text.js';

/** The words of a note: a map's own as they are, ours looked up and filled. */
export function words(note, cast, t, money = String) {
  if (!note) return '';
  if (note.text) return note.text;
  const vars = { ...cast, ...note.vars };
  if ('money' in vars) vars.money = money(Math.abs(Number(vars.money)));
  return Object.hasOwn(SENTENCES, note.kind) ? t(SENTENCES[note.kind], vars) : note.kind;
}

/** Who says it: the name of one of the cast, of a regular, or a map's own. */
export function speaker(note, cast) {
  if (note.who === 'regular') return note.vars.name || '';
  // (`who` can be a map file's own word, such as "constructor")
  return (Object.hasOwn(cast, note.who) && cast[note.who]) || (note.text ? note.who : '');
}

export const initials = (name) => (name || '?').split(/\s+/).map((x) => [...x][0] || '').slice(0, 2).join('').toUpperCase();

export function money(n, lang, { currency = 'EUR', rate = 1 } = {}) {
  return new Intl.NumberFormat(lang, { style: 'currency', currency, maximumFractionDigits: 0 }).format(n * rate);
}

/** The mark in words, as the game says it. */
export const gradeOf = (mark, good, great) => (mark >= great ? 'First class' : mark >= good ? 'Right on track' : mark >= good - 20 ? 'Bumpy ride' : 'Off course');

/** The duty that starts a shift, `done` trips into it: a few minutes at the stop before it
 * leaves. A trip at 24:10 is driven on the next day's date. */
export function dutyOf(shift, day, done = 0) {
  const departure = Math.floor((shift.leaves?.[done] ?? shift.start) / 60);
  const minutes = Math.max(0, departure - 5);
  const time = minutes % 1440;
  const date = new Date(Date.parse(day) + Math.floor(minutes / 1440) * 86400000).toISOString().slice(0, 10);
  const first = shift.first + done;
  const clock = (m) => [Math.floor(m / 60), m % 60].map((n) => String(n).padStart(2, '0')).join(':');
  return {
    choice: { map: shift.map, line: shift.line, tour: shift.tour, start_trip: [shift.line, shift.tour, first], free: false, time, date, prep_day: null, entry: -1, lan_mode: 'off', lan_ws_fallback: null },
    extra: { line: shift.line, tour: shift.number, trip: String(first), whole_tour: true, lan: 'off', date, time: clock(time), departs: clock(departure % 1440), own_clock: true },
  };
}

/** The bars of the weeks' results, the oldest first, as heights around zero. */
export function weekBars(weeks, n = 12) {
  const net = (w) => Object.values(w.income).reduce((a, b) => a + b, 0) - Object.values(w.costs).reduce((a, b) => a + b, 0);
  const all = weeks.slice(0, n).map((w) => ({ from: w.from, net: net(w) })).reverse();
  const top = Math.max(1, ...all.map((w) => Math.abs(w.net)));
  return all.map((w) => ({ ...w, part: w.net / top }));
}

/** The company's buses a shift can be driven with. */
export const fitBuses = (firm, today) => firm.buses.filter((b) => !b.broken && b.condition >= 25 && inspectionLeft(b, today) >= 0);

export const inspectionLeft = (bus, today) => 84 - Math.round((Date.parse(today) - Date.parse(bus.inspected)) / 86400000);

export const repairPrice = (bus, point) => Math.max(1, Math.ceil(100 - bus.condition)) * point;

/** The lines that know the driver, the best known first: number, reputation, key. */
export const knownLines = (c) => Object.entries(c.reputation).filter(([k]) => k.includes('|'))
  .map(([k, r]) => [c.lines.find((l) => `${l.map.replace(/\\/g, '/')}|${l.line}`.toLowerCase() === k)?.line || k.split('|')[1], r, k])
  .sort((a, b) => b[1] - a[1]).slice(0, 8);

export const closeRegulars = (c) => Object.values(c.regulars).flat().filter((r) => r.friend > 0).sort((a, b) => b.friend - a.friend).slice(0, 5);
