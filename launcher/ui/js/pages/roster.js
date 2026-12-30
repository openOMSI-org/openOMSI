// The weekly roster (#5332): a week of shifts proposed from the chosen map's own timetable, the
// next one a click away from the Drive page, and each ticked off with the marks of its trips.
// Kept on this computer, one roster per map; a shift skipped or swapped costs nothing.

import { html, useState, useEffect } from '../../vendor/preact-htm.js';
import { S, useStore, remember, remembered, set, toast } from '../store.js';
import { t, clockTime, longDate } from '../i18n.js';
import { call } from '../api.js';
import { Button, Dialog, Field, Notice, Select, Spinner, useConfirm } from '../ui.js';
import { Icon } from '../icons.js';
import { choose, curMap, realDate, tourId, unpackLines } from '../data.js';
import { depotRun } from './tour-lists.js';
import { randomDuty, setUpDuty } from './random-duty.js';

/** The days that have a shift when `shifts` of the seven do: the days off lie apart, the last
 * one at the end of the week. */
export function workDays(shifts) {
  const off = 7 - Math.max(1, Math.min(7, shifts));
  const free = new Set(Array.from({ length: off }, (_, i) => Math.round((7 * (i + 1)) / off) - 1));
  return [0, 1, 2, 3, 4, 5, 6].map((d) => !free.has(d));
}

// The shifts go from early ones to late and night ones over the week, as drivers' rosters do:
// so there is always a night's rest in between. A map without the wanted hours gives the
// nearest it has.
const HOURS = [['early', 'day', 'evening', 'any'], ['evening', 'day', 'night', 'any'], ['night', 'evening', 'day', 'any']];

/** A shift out of a day's `lines`, the `at`th of `of` of the week, or null. */
export function shiftOf(lines, at, of, length, rnd = Math.random) {
  for (const start of HOURS[Math.min(2, Math.floor((at * 3) / of))]) {
    const found = randomDuty(lines, { start, length }, rnd);
    if (found) return shift(found);
  }
  return null;
}

function shift({ line, tour, trip }) {
  const trips = tour.trips.filter((x) => !depotRun(x) && x.departure >= trip.departure);
  const last = trips[trips.length - 1];
  return {
    line: line.name, tour: tourId(tour), number: String(tour.number), shows: trip.line || line.name, trip: trip.index,
    start: trip.departure, end: last.arrival, from: trip.from, to: last.terminus, trips: trips.length, since: 0, marks: [], state: '',
  };
}

/** "Early shift" and so on, by the hour the shift begins (seconds of the day). */
export function kindOf(start) {
  const h = ((start / 3600) % 24 + 24) % 24;
  return h >= 20 || h < 3 ? 'Night shift' : h < 12 ? 'Early shift' : 'Late shift';
}

/** The date `n` days after `iso`. */
export function daysAfter(iso, n) {
  const d = new Date(`${iso}T12:00:00Z`);
  d.setUTCDate(d.getUTCDate() + n);
  return d.toISOString().slice(0, 10);
}

/** `days` with the marks of the logbook's `trips` the player drove since a shift was set up; a
 * shift with a mark for each of its trips is done. The same list when nothing is new. */
export function withMarks(days, trips) {
  let changed = false;
  const out = days.map((d) => {
    if (!d.since || d.state) return d;
    // (the next shift set up ends the one before)
    const until = Math.min(Infinity, ...days.filter((x) => x.since > d.since).map((x) => x.since));
    const fresh = trips.filter((x) => x.line === d.line && [d.number, d.tour].includes(x.tour) && x.time >= d.since && x.time < until && !d.marks.some((m) => m.time === x.time));
    if (!fresh.length) return d;
    changed = true;
    const marks = [...d.marks, ...fresh.map((x) => ({ time: x.time, total: x.total }))];
    return { ...d, marks, state: marks.length >= d.trips ? 'done' : '' };
  });
  return changed ? out : days;
}

/** The place of the next shift to drive, or -1. */
export const nextShift = (days) => days.findIndex((d) => d.line && !d.state);

const key = (map) => (map || '').replace(/\\/g, '/').toLowerCase();

function all() {
  try {
    return JSON.parse(remembered('rosters', '{}')) || {};
  } catch {
    return {};
  }
}

const read = (map) => (S.rosters ?? all())[key(map)];

function keep(map, roster) {
  const rosters = { ...(S.rosters ?? all()), [key(map)]: roster };
  if (!roster) delete rosters[key(map)];
  set({ rosters });
  remember('rosters', JSON.stringify(rosters));
}

const change = (map, i, patch) => {
  const roster = read(map);
  if (roster) keep(map, { ...roster, days: roster.days.map((d, k) => (k === i ? { ...d, ...patch } : d)) });
};

const linesOn = async (map, date) => unpackLines(await call('lines', { map, date }));

async function propose(map, wish, step) {
  const work = workDays(wish.shifts);
  const of = work.filter(Boolean).length;
  const days = [];
  for (let i = 0, at = 0; i < 7; i++) {
    step(i);
    const date = daysAfter(S.choice.date, i);
    const found = work[i] ? shiftOf(await linesOn(map, date), at++, of, wish.length) : null;
    days.push({ date, ...found });
  }
  return { ...wish, days };
}

/** The Drive page set up for the shift at `i`. */
export async function setUp(map, i) {
  const d = read(map)?.days[i];
  if (!d?.line) return;
  // Always pass `date` so choose() clears any stale prep_day left by a night trip.
  choose(S.choice.date !== d.date ? { date: d.date, season: 'auto', own_date: null } : { date: d.date });
  try {
    const lines = await linesOn(map, d.date);
    // (another map or date chosen while the timetable was read)
    if (S.choice.map !== map || S.choice.date !== d.date) return;
    const line = lines.find((l) => l.name === d.line);
    const tour = line?.tours.find((x) => tourId(x) === d.tour);
    const trip = tour?.trips.find((x) => x.index === d.trip);
    if (!trip) {
      toast(t('This shift is no longer in the timetable: swap it for another.'), 'error');
      return;
    }
    if (!(await setUpDuty({ line, tour, trip }, false))) return;
    change(map, i, { since: Math.floor(Date.now() / 1000) });
    set({ page: 'drive' });
  } catch (e) {
    toast(t(e.message), 'error');
  }
}

/** The roster of the chosen map, its marks brought up to date with the driver's logbook. */
function useRoster() {
  const s = useStore();
  const map = s.choice?.lan_mode === 'join' ? null : s.choice?.map;
  const roster = map ? read(map) : null;
  useEffect(() => {
    if (!roster) return;
    const mine = (s.profile?.trips || []).filter((x) => key(x.map) === key(map));
    const days = withMarks(roster.days, mine);
    if (days !== roster.days) keep(map, { ...roster, days });
  }, [s.profile, roster, map]);
  return [map, roster];
}

const hour = (x) => clockTime((x / 60) % 1440, S.settings?.time_format);
const mean = (marks) => Math.round(marks.reduce((sum, m) => sum + m.total, 0) / marks.length);
// (with the computer's date in force a shift can only be driven on its day)
const today = (d) => !realDate() || d.date === S.choice.date;

const What = ({ d }) => html`<div class="grow" style="min-width:0">
  <div class="title ellipsis">${d.line ? html`${t(kindOf(d.start))} <span class="line-badge">${d.shows}</span> / ${d.number}` : t('Day off')}</div>
  <div class="sub ellipsis">${[longDate(d.date), d.line && `${hour(d.start)} - ${hour(d.end)}`, d.line && `${d.from} → ${d.to}`].filter(Boolean).join(' | ')}</div>
</div>`;

export function Week({ onClose }) {
  const s = useStore();
  const [map, roster] = useRoster();
  const [wish, setWish] = useState({ shifts: roster?.shifts || 5, length: roster?.length || 'medium' });
  const [busy, setBusy] = useState(null);
  const [ask, confirm] = useConfirm();
  const work = async (run) => {
    setBusy(0);
    try {
      await run();
    } catch (e) {
      toast(t(e.message), 'error');
    }
    setBusy(null);
  };
  const make = async () => {
    if (roster && nextShift(roster.days) >= 0 && !(await ask({ title: 'Weekly roster', text: 'Propose a new week in place of this one?', yes: 'Propose a week' }))) return;
    work(async () => {
      const next = await propose(map, wish, setBusy);
      if (next.days.some((d) => d.line)) keep(map, next);
      else toast(t('This map has no shifts for this week.'), 'error');
    });
  };
  const swap = (d, i) => work(async () => {
    const other = randomDuty(await linesOn(map, d.date), { length: roster.length });
    if (other) change(map, i, shift(other));
    else toast(t('No duty of this map fits: allow another time or length.'), 'error');
  });
  const next = roster ? nextShift(roster.days) : -1;
  return html`<${Dialog} wide title="Weekly roster" onClose=${onClose} footer=${html`<${Button} label="Close" onClick=${onClose} />`}>
    <div class="stack">
      <p class="muted">${t("A week of shifts from this map's own timetable, from the date of the Drive page on.")} ${t("This free-drive roster is separate from Career's Your roster: skipping or swapping a shift costs nothing.")}</p>
      <div class="row wrap" style="align-items:flex-end">
        <${Field} label="Shifts a week"><${Select} raw value=${wish.shifts} options=${[1, 2, 3, 4, 5, 6, 7].map((n) => [n, String(n)])} onChange=${(n) => setWish({ ...wish, shifts: Number(n) })} /></${Field}>
        <${Field} label="Length of the duty"><${Select} value=${wish.length} options=${[['any', 'Any length'], ['short', 'Up to 1.5 hours'], ['medium', '1.5 to 4 hours'], ['long', 'More than 4 hours']]} onChange=${(length) => setWish({ ...wish, length })} /></${Field}>
        <${Button} kind=${roster ? '' : 'primary'} icon="calendar" label="Propose a week" disabled=${!map || busy != null} onClick=${make} />
        ${busy != null && html`<span class="row muted"><${Spinner} /> ${busy ? `${busy + 1} / 7` : ''}</span>`}
      </div>
      ${roster && html`<div class="list" style="margin:0 -8px">${roster.days.map((d, i) => html`<div class="list-item" key=${d.date} style=${`cursor:default${d.state === 'skipped' || !d.line ? ';opacity:.6' : ''}`}>
        <${What} d=${d} />
        ${d.marks?.length > 0 && html`<span title=${t('Mark')}><b class="num">${mean(d.marks)}</b> <span class="muted">${d.marks.length} / ${d.trips}</span></span>`}
        ${d.state === 'done' && html`<span class="tag ok"><${Icon} name="check" size=${14} /> ${t('Done')}</span>`}
        ${d.state && html`<${Button} small kind="ghost" icon="history" title="Undo" onClick=${() => change(map, i, { state: '' })} />`}
        ${d.line && !d.state && html`
          <${Button} small kind=${i === next ? 'primary' : ''} label="Set up" disabled=${busy != null || !today(d) || !s.vehicles} onClick=${() => (onClose(), setUp(map, i))} />
          <${Button} small kind="ghost" icon="refresh" title="Swap" disabled=${busy != null} onClick=${() => swap(d, i)} />
          <${Button} small kind="ghost" icon="check" title="Done" onClick=${() => change(map, i, { state: 'done' })} />
          <${Button} small kind="ghost" label="Skip" onClick=${() => change(map, i, { state: 'skipped' })} />`}
      </div>`)}</div>`}
    </div>
    ${confirm}
  </${Dialog}>`;
}

/** The button of the Drive page. */
export function RosterButton() {
  const [open, setOpen] = useState(false);
  return html`<${Button} icon="calendar" label="Weekly roster" onClick=${() => setOpen(true)} />${open && html`<${Week} onClose=${() => setOpen(false)} />`}`;
}

/** The next shift of the chosen map, on the Home page: nothing without a roster. */
export function NextShift() {
  const s = useStore();
  const [map, roster] = useRoster();
  const [open, setOpen] = useState(false);
  if (!roster) return null;
  const i = nextShift(roster.days);
  const d = roster.days[i];
  return html`<${Notice}><div class="row wrap">
    <b>${t(d ? 'Next shift' : 'All shifts of this week are done.')}</b>
    ${d ? html`<${What} d=${d} />` : html`<span class="grow"></span>`}
    ${d && html`<${Button} kind="primary" label="Set up" disabled=${!today(d) || !curMap() || !s.vehicles} onClick=${() => setUp(map, i)} />`}
    <${Button} label="Weekly roster" onClick=${() => setOpen(true)} />
  </div></${Notice}>${open && html`<${Week} onClose=${() => setOpen(false)} />`}`;
}
