// "Random duty" on the Drive page (#5330): one click picks a line of the map, one of its tours
// that runs on the chosen date, a trip of it to start with and a bus the timetable gives that
// tour. It only fills the page in: the player can roll again or change any part of it.

import { html, useState } from '../../vendor/preact-htm.js';
import { S, useStore, remember, remembered, toast } from '../store.js';
import { t } from '../i18n.js';
import { call } from '../api.js';
import { Button, Dialog, Field, Select, Toggle } from '../ui.js';
import { choose, busFile, curMap, realTime, selectableVehicles, transportRefusal } from '../data.js';
import { favKey, randomBus } from './bus-picker.js';
import { depotRun } from './tour-lists.js';
import { chooseTour, hms, localNow } from './drive.js';

const DAY = 86400;

/** When the duty may begin, in hours of the day ("now": the next hour from the page's time). */
export const STARTS = {
  any: null, early: [4, 9], day: [9, 15], evening: [15, 21], night: [21, 28],
};
/** How long it may take, from the first trip driven to the end of the tour (hours). */
export const LENGTHS = { any: [0, Infinity], short: [0, 1.5], medium: [1.5, 4], long: [4, Infinity] };

/** Whether a departure (seconds; a night tour's run on past 24:00) lies in the hours chosen. */
export function startsIn(departure, start, now) {
  const at = ((departure % DAY) + DAY) % DAY;
  const span = start === 'now' ? [now, now + 3600] : STARTS[start]?.map((h) => h * 3600);
  return !span || (at >= span[0] && at < span[1]) || (at + DAY >= span[0] && at + DAY < span[1]);
}

/** A random duty out of a timetable's `lines`: { line, tour, trip }, or null when nothing
 * fits. The line is drawn first, so a small line comes up as often as one with fifty tours. */
export function randomDuty(lines, { start = 'any', length = 'any', now = 0 } = {}, rnd = Math.random) {
  const one = (list) => list[Math.min(list.length - 1, Math.floor(rnd() * list.length))];
  const [least, most] = (LENGTHS[length] || LENGTHS.any).map((h) => h * 3600);
  const trips = (tour) => {
    const end = tour.trips[tour.trips.length - 1]?.arrival;
    return tour.trips.filter((x) => !depotRun(x) && startsIn(x.departure, start, now) && end - x.departure >= least && end - x.departure <= most);
  };
  const open = (lines || [])
    .filter((l) => l.user_allowed)
    .map((line) => ({ line, tours: line.tours.filter((x) => x.runs).map((tour) => ({ tour, trips: trips(tour) })).filter((x) => x.trips.length) }))
    .filter((x) => x.tours.length);
  if (!open.length) return null;
  const { line, tours } = one(open);
  const { tour, trips: from } = one(tours);
  return { line, tour, trip: one(from) };
}

/** A bus for the duty: one of those the timetable gives the tour (`given`: file, paint and
 * number of each), else any the map takes. `starred` = only the starred ones. Null: none. */
export function busForDuty(given, list, map, starred, rnd = Math.random) {
  const own = starred ? list.filter((v) => starred.includes(favKey(v.file))) : list;
  const fits = (given || []).flatMap((g) => {
    const v = own.find((x) => busFile(x.file) === busFile(g.file));
    if (!v || transportRefusal(map, v) || v.missing_packs?.length) return [];
    return [{ bus: v.file, paint: v.paints.includes(g.paint) ? g.paint : '', number: (v.numbers || []).some(([n]) => n === g.number) ? g.number : '' }];
  });
  if (fits.length) return fits[Math.min(fits.length - 1, Math.floor(rnd() * fits.length))];
  const any = randomBus(own, map, rnd);
  return any && { ...any, number: '' };
}

function limits() {
  try {
    return { start: 'any', length: 'any', starred: false, ...JSON.parse(remembered('random_duty', '{}')) };
  } catch {
    return { start: 'any', length: 'any', starred: false };
  }
}

let rolls = 0;
export async function roll(wish) {
  // (the clock runs on by itself, or the server's: only a duty of now can be driven on time)
  const sync = !!S.settings?.time_sync;
  const fixed = realTime() || sync || S.choice.lan_mode === 'join';
  const now = sync && S.choice.lan_mode !== 'join' ? localNow().time * 60 : S.choice.time * 60;
  const found = randomDuty(S.lines.list, { ...wish, start: fixed ? 'now' : wish.start, now });
  if (!found) {
    toast(t('No duty of this map fits: allow another time or length.'), 'error');
    return;
  }
  await setUpDuty(found, wish.starred);
}

/** The Drive page filled in with a duty, and a bus for it. False: something else was chosen
 * meanwhile. */
export async function setUpDuty(found, starred) {
  const mine = ++rolls;
  const { map } = S.choice;
  const given = found.tour.ai_group ? await call('tour_buses', { map, group: found.tour.ai_group, date: S.choice.date }).catch(() => []) : [];
  // (rolled again, or another map chosen, while the buses were read)
  if (mine !== rolls || map !== S.choice.map) return false;
  const bus = busForDuty(given, selectableVehicles(), curMap(), starred ? S.favourites : null);
  choose({ free: false, ...(bus && { ...bus, hof_manual: false }) });
  chooseTour(found.tour, found.trip, found.line);
  if (!bus) toast(t('None of these buses can drive on this map: your bus stays.'));
  else toast(`${t('Line')} ${found.trip.line || found.line.name} | ${t('Tour')} ${found.tour.number} | ${hms(found.trip.departure)}`, 'ok');
  return true;
}

/** The button and, beside it, its limits. */
export function RandomDuty() {
  const s = useStore();
  const [open, setOpen] = useState(false);
  const [wish, setWish] = useState(limits);
  const change = (patch) => {
    const next = { ...wish, ...patch };
    setWish(next);
    remember('random_duty', JSON.stringify(next));
  };
  const ready = !s.lines.loading && s.lines.list?.length > 0 && !!s.vehicles;
  const go = html`<${Button} icon="refresh" label="Random duty" title="Picks a line, a tour, a trip and a bus that suits them" disabled=${!ready} onClick=${() => roll(wish)} />`;
  return html`<div class="row">
    ${go}
    <${Button} icon="sliders" title="Limits of the random duty" onClick=${() => setOpen(true)} />
    ${open && html`<${Dialog} title="Random duty" onClose=${() => setOpen(false)} footer=${html`<${Button} label="Close" onClick=${() => setOpen(false)} />${go}`}>
      <div class="stack">
        <${Field} label="Start time"><${Select} value=${wish.start} options=${[['any', 'Any time'], ['now', 'Within the next hour'], ['early', 'Morning'], ['day', 'Midday'], ['evening', 'Evening'], ['night', 'Night']]} onChange=${(start) => change({ start })} /></${Field}>
        <${Field} label="Length of the duty"><${Select} value=${wish.length} options=${[['any', 'Any length'], ['short', 'Up to 1.5 hours'], ['medium', '1.5 to 4 hours'], ['long', 'More than 4 hours']]} onChange=${(length) => change({ length })} /></${Field}>
        <${Toggle} checked=${wish.starred} onChange=${(starred) => change({ starred })} label="Starred buses only" />
      </div>
    </${Dialog}>`}
  </div>`;
}
