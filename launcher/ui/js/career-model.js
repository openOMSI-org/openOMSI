// Career: what the page works out for itself, free of the browser (tests/career.test.mjs).

import { SENTENCES } from './career-text.js';

/** The words of a note: a map's own as they are, ours looked up and filled. */
export function words(note, cast, t, money = String) {
  if (!note) return '';
  if (note.text) return note.text;
  const vars = { ...cast, ...note.vars };
  if ('money' in vars) vars.money = money(Math.abs(Number(vars.money)));
  return SENTENCES[note.kind] ? t(SENTENCES[note.kind], vars) : note.kind;
}

/** Who says it: the name of one of the cast, of a regular, or a map's own. */
export function speaker(note, cast) {
  if (note.who === 'regular') return note.vars.name || '';
  return cast[note.who] || (note.text ? note.who : '');
}

export const initials = (name) => (name || '?').split(/\s+/).map((x) => [...x][0] || '').slice(0, 2).join('').toUpperCase();

export function money(n, lang) {
  return new Intl.NumberFormat(lang, { style: 'currency', currency: 'EUR', maximumFractionDigits: 0 }).format(n);
}

/** The mark in words, as the game says it. */
export const gradeOf = (mark, good, great) => (mark >= great ? 'First class' : mark >= good ? 'Right on track' : mark >= good - 20 ? 'Bumpy ride' : 'Off course');

/** The duty that starts a shift: a few minutes at the first stop before it leaves. */
export function dutyOf(shift, date) {
  const time = Math.max(0, Math.floor(shift.start / 60) - 5);
  return {
    choice: { map: shift.map, line: shift.line, tour: shift.tour, start_trip: [shift.line, shift.tour, shift.first], free: false, time, date, prep_day: null, entry: -1, lan_mode: 'off', lan_ws_fallback: null },
    extra: { line: shift.line, tour: shift.number, trip: String(shift.first), whole_tour: true, lan: 'off' },
  };
}

/** The bars of the weeks' results, the oldest first, as heights around zero. */
export function weekBars(weeks, n = 12) {
  const net = (w) => Object.values(w.income).reduce((a, b) => a + b, 0) - Object.values(w.costs).reduce((a, b) => a + b, 0);
  const all = weeks.slice(0, n).map((w) => ({ from: w.from, net: net(w) })).reverse();
  const top = Math.max(1, ...all.map((w) => Math.abs(w.net)));
  return all.map((w) => ({ ...w, part: w.net / top }));
}
