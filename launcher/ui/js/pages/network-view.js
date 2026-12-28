// The whole network of a map: over the Drive page's map, and of any map in the map picker.

import { html, useEffect, useState } from '../../vendor/preact-htm.js';
import { S, set, useStore } from '../store.js';
import { t } from '../i18n.js';
import { call } from '../api.js';
import { Button, Notice, Spinner } from '../ui.js';
import { choose, fitDateToMap, unpackLines } from '../data.js';
import { RouteMap } from '../routemap.js';
import { lineColor } from '../network.js';
import { linesOf } from './tour-lists.js';
import { chooseLine } from './drive.js';
import { LineTabs } from './drive-duty.js';

/** The Drive page map's `network` (see `RouteMap`), while it is switched on. */
export function driveNetwork() {
  if (!S.network) return null;
  return {
    lines: S.lines.list && linesOf(S.lines.list).lines,
    hover: S.networkHover,
    onHover: (networkHover) => set({ networkHover }),
    onLine: (l) => {
      if (S.choice.free) choose({ free: false });
      chooseLine(l);
    },
  };
}

/** A map of the picker with all its lines: one clicked, on the map or in the list, is the duty's. */
export function NetworkPreview({ map, onBack, onChosen }) {
  const s = useStore();
  const [read, setRead] = useState({});
  const [hover, setHover] = useState(-1);
  const date = fitDateToMap(s.choice.date, map.file);
  useEffect(() => {
    let alive = true;
    setRead({});
    call('lines', { map: map.file, date }).then((x) => alive && setRead({ list: unpackLines(x) }), (e) => alive && setRead({ list: [], error: e.message }));
    return () => (alive = false);
  }, [map.file, date]);
  const { tabs, tab, lines } = linesOf(read.list);
  const take = (line) => {
    choose({ map: map.file, entry: -1, start_trip: null, ...(line ? { free: false } : {}) });
    set({ network: !line, networkHover: -1 });
    if (line) chooseLine(line);
    onChosen();
  };
  return html`<div class="network-preview">
    <div class="np-side">
      <div class="row"><${Button} small icon="left" label="Back" onClick=${onBack} /><b class="grow ellipsis">${map.friendly || map.name}</b></div>
      <span class="muted small">${t('Click a line to drive it.')}</span>
      ${tabs && html`<${LineTabs} tab=${tab} />`}
      ${read.error && html`<${Notice} kind="danger">${read.error}</${Notice}>`}
      <div class="pick-list">
        ${!read.list && html`<div class="row muted"><${Spinner} /> ${t('Reading the timetable…')}</div>`}
        ${lines.map((l, i) => html`<button type="button" class=${'line-row' + (i === hover ? ' on' : '')} title=${[l.name, ...l.termini].join(' - ')} onMouseEnter=${() => setHover(i)} onMouseLeave=${() => setHover(-1)} onClick=${() => take(l)}>
          <${LineBadge} line=${l} place=${i} /><span class="grow ellipsis muted">${l.termini.join(' - ')}</span>
        </button>`)}
      </div>
      <${Button} kind="primary" icon="check" label="Choose this map" onClick=${() => take()} />
    </div>
    <${RouteMap} map=${map.file} date=${date} trip="" height=${0} network=${{ lines: read.list && lines, hover, onHover: setHover, onLine: take }} />
  </div>`;
}

/** A line's number in its colour on the network map. */
export function LineBadge({ line, place }) {
  const { color, text } = lineColor(place);
  return html`<span class="line-badge ellipsis" style=${`background:${color};color:${text}`}>${line.name}</span>`;
}
