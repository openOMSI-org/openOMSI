// The map picker: every installed map as a picture with its name.

import { html, useState } from '../../vendor/preact-htm.js';
import { set, useStore } from '../store.js';
import { t } from '../i18n.js';
import { Dialog, Search, Picture, Segmented, Empty } from '../ui.js';
import { Icon } from '../icons.js';
import { choose, MODES, modeLabel, shownModes } from '../data.js';
import { favKey, toggleFavourite } from './bus-picker.js';
import { mapPicture } from './drive.js';
import { useMapRemove } from './map-remove.js';
import { NetworkPreview } from './network-view.js';

export function MapPicker({ onClose }) {
  const s = useStore();
  const [q, setQ] = useState('');
  const [which, setWhich] = useState('all');
  const [mode, setMode] = useState('');
  const [look, setLook] = useState(null);
  const [removeButton, confirm] = useMapRemove();
  const ql = q.trim().toLowerCase();
  const maps = (s.maps || [])
    .filter((m) => which === 'fav' ? s.favourites.includes(favKey(m.file)) : which === 'all' || (which === 'mods') === !!m.installed)
    .filter((m) => !mode || !m.transport?.length || m.transport.includes(mode))
    .filter((m) => !ql || `${m.friendly} ${m.name} ${m.file}`.toLowerCase().includes(ql))
    .sort((a, b) => s.favourites.includes(favKey(b.file)) - s.favourites.includes(favKey(a.file)) || (a.friendly || a.name).localeCompare(b.friendly || b.name));
  const mods = (s.maps || []).filter((m) => m.installed).length;
  const modes = MODES.filter((x) => (s.maps || []).some((m) => m.transport?.includes(x)));
  if (look) return html`<${Dialog} wide title="Choose a map" onClose=${onClose}><${NetworkPreview} map=${look} onBack=${() => setLook(null)} onChosen=${onClose} /></${Dialog}>`;
  return html`<${Dialog} wide title="Choose a map" onClose=${onClose}>
    <div class="row" style="margin-bottom:16px">
      <div class="grow" style="max-width:360px"><${Search} value=${q} onInput=${setQ} placeholder="Search maps" autofocus /></div>
      <${Segmented} value=${which} options=${[['all', 'All'], ['fav', 'Starred'], ...(mods > 0 ? [['stock', 'OMSI 2'], ['mods', 'Mods']] : [])]} onChange=${setWhich} />
      ${modes.length > 0 && html`<${Segmented} value=${mode} options=${[['', 'Any mode'], ...modes.map((x) => [x, modeLabel(x)])]} onChange=${setMode} />`}
      <span class="muted small right">${t('{n} maps', { n: maps.length })}</span>
    </div>
    ${maps.length === 0 && html`<${Empty} icon="map" title=${which === 'fav' ? 'No starred map' : 'No map found'} text=${which === 'fav' ? t('Star a map to find it here.') : null} />`}
    <div class="tiles">
      ${maps.map((m) => html`<div key=${m.file} class="tile-wrap">
        <button class=${'tile' + (m.file === s.choice.map ? ' on' : '')} onClick=${() => (m.file !== s.choice.map && set({ network: true, networkHover: -1 }), choose({ map: m.file, entry: -1, start_trip: null }), onClose())}>
          <${Picture} src=${mapPicture(m.file)} />
          <div class="cap"><b>${m.friendly || m.name}</b><span>${shownModes(m).length ? `${shownModes(m).map(modeLabel).join(', ')} - ` : ''}${m.installed ? t('Mod') : 'OMSI 2'} - ${t('{n} entry points', { n: m.entry_points.length })}</span></div>
        </button>
        <button class=${'star tile-star' + (s.favourites.includes(favKey(m.file)) ? ' on' : '')} title=${t(s.favourites.includes(favKey(m.file)) ? 'Remove from the favourites' : 'Add to the favourites')} onClick=${() => toggleFavourite(m.file)}>
          <${Icon} name="star" fill=${s.favourites.includes(favKey(m.file))} />
        </button>
        <button class="star tile-lines" title=${t('Show every line on the map')} onClick=${() => setLook(m)}><${Icon} name="route" /></button>
        ${removeButton(m)}
      </div>`)}
    </div>
    ${confirm}
  </${Dialog}>`;
}
