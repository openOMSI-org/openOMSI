// The lines of a timetable by what the buses show. A map's own list is its .ttl files, and a
// map may keep something else in them: the kind of day, the company, the size of the bus. Each
// trip still names the line its displays show, so the lines can be listed from the trips (#4335).

import { S, set, remember, remembered } from '../store.js';
import { tourId, curLine, curTour } from '../data.js';

/** A trip without passengers (to or from the depot): it says so, or it has no line and calls at
 *  two stops at most. */
export const depotRun = (x) => (!x.line?.trim() && !(x.calls > 2)) || /betriebsfahrt|leerfahrt|dienstfahrt|not in service|out of service|hors service|zjazd do zajezdni/i.test(x.terminus || '');

/** The trip a start at `now` (seconds) takes: the one under way or the next. */
export function tripAt(tour, now) {
  // a night tour's times run on past 24:00: at 03:25, before the tour's first trip of the
  // day, its trip of 27:30 is the one at 03:30 (the tour begun the evening before, #2166)
  const n = tour.trips.length;
  if (n && now < 86400 && tour.trips[0].departure > now && tour.trips[n - 1].departure >= now + 86400 - 120) now += 86400;
  const i = tour.trips.findIndex((x) => x.departure >= now - 120);
  return i >= 0 ? i : tour.trips.length ? tour.trips.length - 1 : -1;
}

const shownBy = (trip) => (trip.line || '').trim();

/** Whether `trip` counts for `line`: every trip for a line of the map, only those that show it
 *  for a line of `shownLines`. */
export const tripOfLine = (line) => (line?.shows ? (trip) => shownBy(trip) === line.shows : () => true);

/** One entry per line the trips show, shaped like a line of the map (`name`, `termini`,
 *  `tours`). `of` gives the map's line each tour belongs to: a duty is chosen by that name. */
export function shownLines(lines) {
  const found = new Map();
  for (const l of lines) for (const tour of l.tours) for (const trip of tour.trips) {
    const name = shownBy(trip);
    if (!name || depotRun(trip)) continue;
    let e = found.get(name);
    if (!e) found.set(name, (e = { name, shows: name, termini: [], tours: [], of: new Map(), longest: -1 }));
    if (!e.of.has(tour)) {
      e.of.set(tour, l.name);
      e.tours.push(tour);
    }
    // (the ends of its longest trip, as for a line of the map)
    if ((trip.km || 0) > e.longest) {
      e.longest = trip.km || 0;
      e.termini = [trip.from, trip.terminus];
    }
  }
  return [...found.values()].sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true }));
}

/** Whether the two lists differ: on a map whose lines are the lines its buses show there is
 *  nothing to choose between. */
export function listsDiffer(lines, shown) {
  const names = new Set(lines.map((l) => l.name.trim()));
  return shown.length > 0 && (shown.length !== lines.length || shown.some((l) => !names.has(l.name)));
}

/** The trip a tour is listed with: its next one that counts for the line (`own`), or the next
 *  that `q` finds. */
export function tourTrip(tour, now, q, own = () => true) {
  const ended = tour.runs && tour.trips.every((x) => !own(x) || x.departure < now - 120);
  let first = tour.trips.length ? tripAt(tour, now) : -1;
  const next = tour.trips.findIndex((x, i) => i >= first && own(x));
  first = next >= 0 ? next : tour.trips.map(own).lastIndexOf(true);
  const has = (s) => (s || '').toLowerCase().includes(q);
  if (!q || has(tour.number)) return { ended, at: first };
  const from = ended ? 0 : Math.max(first, 0);
  const at = tour.trips.findIndex((x, i) => i >= from && own(x) && (has(x.name) || has(x.line) || has(x.from) || has(x.terminus) || x.stops?.some((st) => !st.passed && has(st.name))));
  const hit = tour.trips[at];
  const via = hit && !has(hit.line) && !has(hit.from) && !has(hit.terminus) ? hit.stops?.find((st) => !st.passed && has(st.name))?.name : null;
  return { ended, at, via };
}

export function findTours(line, now, q, showEnded, keep) {
  const own = tripOfLine(line);
  const all = (line?.tours || []).map((tour) => ({ tour, ...tourTrip(tour, now, q, own) })).filter((x) => x.at >= 0 || (!x.tour.trips.length && (!q || x.tour.number.toLowerCase().includes(q))));
  const endedCount = all.filter((x) => x.ended).length;
  const dep = (x) => x.tour.trips[x.at]?.departure ?? Infinity;
  const shown = all
    .filter((x) => showEnded || !x.ended || (!q && tourId(x.tour) === keep))
    .sort((a, b) => b.tour.runs - a.tour.runs || a.ended - b.ended || (q || line?.shows ? dep(a) - dep(b) : 0) || a.tour.number.localeCompare(b.tour.number, undefined, { numeric: true }));
  return { shown, endedCount };
}

/** Whether `tour`, listed under `line`, is the chosen one (its id is its own only in its line). */
export const isChosen = (tour, line) => tourId(tour) === S.choice.tour && mapLine(tour, line) === S.choice.line;

/** The map's line that `tour` belongs to, listed under `line`. */
export const mapLine = (tour, line) => line?.of?.get(tour) ?? line?.name ?? S.choice.line;

const lists = new WeakMap();
const NONE = [];
/** The lines to choose from in a timetable's `list`, as the map lists them or as the buses show
 * them. `tabs`: the two differ, so there is a choice between them. */
export function linesOf(list) {
  const key = list || NONE;
  if (!lists.has(key)) {
    const map = key.filter((l) => l.user_allowed && l.tours.length);
    const shown = shownLines(map);
    lists.set(key, { map, shown, tabs: listsDiffer(map, shown) });
  }
  const { map, shown, tabs } = lists.get(key);
  const tab = tabs ? S.lineTab || remembered('line_tab', 'map') : 'map';
  return { tabs, tab, lines: tab === 'shown' ? shown : map };
}

/** `linesOf` the chosen map, and the chosen line. */
export function lineChoice() {
  const { tabs, tab, lines: shown } = linesOf(S.lines.list);
  if (tab !== 'shown') return { tabs, tab, lines: shown, line: curLine() };
  // the line picked, while the duty has it; else the one the duty's next trip shows
  const tour = curTour();
  const its = shown.filter((l) => l.of.has(tour));
  const trip = tour?.trips[tripAt(tour, S.choice.time * 60)];
  const line = its.find((l) => l.name === S.shownLine) || its.find((l) => tripOfLine(l)(trip || {})) || its[0];
  return { tabs, tab, lines: shown, line };
}

export function setLineTab(tab) {
  remember('line_tab', tab);
  set({ lineTab: tab, networkHover: -1 });
}
