// A charter trip on a free drive: a group waits at a pick-up place and is taken to a
// destination. Both are picked on the map, at one of its stops or at any point of a road.

import { html, useState } from '../../vendor/preact-htm.js';
import { useStore } from '../store.js';
import { t } from '../i18n.js';
import { choose } from '../data.js';
import { Button, Dialog, Toggle, Notice, Segmented } from '../ui.js';
import { RouteMap } from '../routemap.js';

const MAX_SIZE = 200;

function placeText(p) {
  if (!p) return t('Not chosen');
  return p.stop ? p.name : `${p.name || t('Point on the map')} (${Math.round(p.at[0])}, ${Math.round(p.at[1])})`;
}

/** The charter card under the free drive. */
export function CharterCard() {
  const s = useStore();
  const c = s.choice;
  const [picking, setPicking] = useState(false);
  if (!c.free || c.lan_mode === 'join') return null;
  const size = Math.max(1, Math.min(MAX_SIZE, Math.round(Number(c.charter_size) || 20)));
  return html`<div class="stack charter" style="gap:8px">
    <${Toggle} checked=${!!c.charter} onChange=${(charter) => choose({ charter })} label="Charter trip"
      help="A group waits at a pick-up place; take them to their destination. The navigator shows the way." />
    ${c.charter && html`<div class="stack" style="gap:6px">
      <div class="row"><span class="line-badge">A</span><span class="grow ellipsis" title=${placeText(c.charter_from)}>${placeText(c.charter_from)}</span></div>
      <div class="row"><span class="line-badge">B</span><span class="grow ellipsis" title=${placeText(c.charter_to)}>${placeText(c.charter_to)}</span></div>
      <div class="row">
        <label class="small muted" for="charter-size">${t('Passengers')}</label>
        <input id="charter-size" class="input" type="number" min="1" max=${MAX_SIZE} style="width:90px" value=${size}
          onInput=${(e) => choose({ charter_size: Math.max(1, Math.min(MAX_SIZE, Math.round(Number(e.currentTarget.value) || 1))) })} />
        <span class="small muted">${t('as many as the bus has room for at most')}</span>
      </div>
      <${Button} small icon="map" label="Choose on the map" onClick=${() => setPicking(true)} />
      ${(!c.charter_from || !c.charter_to) && html`<${Notice} kind="warn">${t('Choose the pick-up place and the destination on the map.')}</${Notice}>`}
      ${c.on_foot && html`<${Notice}>${t('You start on foot: place a bus first, then drive to the pick-up place.')}</${Notice}>`}
    </div>`}
    ${picking && html`<${CharterPicker} onClose=${() => setPicking(false)} />`}
  </div>`;
}

/** The map to pick the two places on: a click on a stop takes the stop, anywhere else the point. */
function CharterPicker({ onClose }) {
  const s = useStore();
  const c = s.choice;
  const [which, setWhich] = useState(c.charter_from && !c.charter_to ? 'to' : 'from');
  const put = (place) => {
    if (which === 'from') {
      choose({ charter_from: place });
      if (!c.charter_to) setWhich('to');
    } else choose({ charter_to: place });
  };
  const marks = [
    c.charter_from && { at: c.charter_from.at, letter: 'A', name: c.charter_from.name },
    c.charter_to && { at: c.charter_to.at, letter: 'B', name: c.charter_to.name, color: '#2e9e5b' },
  ].filter(Boolean);
  const chain = [c.charter_from?.stop, c.charter_to?.stop].filter((x) => x != null);
  const editor = {
    fit: false,
    chain: [],
    reach: null,
    marks,
    onStop: (id, _e, b) => b && put({ at: b.at, name: b.name, stop: id }),
    onPoint: (at) => put({ at, name: which === 'from' ? t('Pick-up point') : t('Destination'), stop: null }),
  };
  return html`<${Dialog} wide title="Charter trip" onClose=${onClose}
      footer=${html`<${Button} kind="primary" label="Done" onClick=${onClose} />`}>
    <div class="row wrap" style="margin-bottom:10px;gap:12px">
      <${Segmented} value=${which} options=${[['from', 'A: Pick-up'], ['to', 'B: Destination']]} onChange=${setWhich} />
      <span class="small muted grow">${t('Click a stop to use it, or any point of a road. Drag to move the map, scroll to zoom.')}</span>
    </div>
    <div class="row wrap small" style="margin-bottom:10px;gap:16px">
      <span><b>A</b> ${placeText(c.charter_from)}</span>
      <span><b>B</b> ${placeText(c.charter_to)}</span>
      ${chain.length === 2 && chain[0] === chain[1] && html`<span class="muted">${t('The two places are the same stop.')}</span>`}
    </div>
    <${RouteMap} map=${c.map} date=${c.date} trip="" height=${460} editor=${editor} />
  </${Dialog}>`;
}
