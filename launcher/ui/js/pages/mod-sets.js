// Sets of mods (#5347): the mods that are on now saved under a name, and a click to have those
// on and the others off again. "All mods" is always there. A set can go with a map: the Drive
// page offers it while that map is chosen.

import { html, useState, useEffect } from '../../vendor/preact-htm.js';
import { S, useStore, set, toast } from '../store.js';
import { t } from '../i18n.js';
import { call } from '../api.js';
import { Button, Card, Dialog, Field, Input, Notice, Select, Spinner, useConfirm } from '../ui.js';
import { cached, choose, rereadUntil, loadContent } from '../data.js';

const low = (x) => (x || '').replace(/\\/g, '/').toLowerCase();

export const member = (m) => ({ id: m.id, name: m.name, path: m.paths?.[0] || '' });

/** The installed mod a set means: by its id, else by what it holds, else by its name. */
const find = (installed, x) => installed.find((m) => m.id === x.id)
  || (x.path && installed.find((m) => m.paths.some((p) => low(p) === low(x.path))))
  || installed.find((m) => low(m.name) === low(x.name));

/** What choosing `chosen` changes (null: all mods): the mods to switch on and off, and the
 * names of those that are no longer installed. */
export function planOf(chosen, installed) {
  const wanted = new Set();
  const missing = [];
  for (const x of chosen?.mods || []) {
    const m = find(installed, x);
    if (m) wanted.add(m.id);
    else missing.push(x.name || x.id);
  }
  const should = (m) => !chosen || wanted.has(m.id);
  return { on: installed.filter((m) => !m.enabled && should(m)), off: installed.filter((m) => m.enabled && !should(m)), missing };
}

const changes = (plan) => plan.on.length + plan.off.length;

/** The list with `next` in place of the set called `was` (or added to it). */
export function withSet(sets, was, next) {
  const at = sets.findIndex((x) => low(x.name) === low(was));
  return at < 0 ? [...sets, next] : sets.map((x, i) => (i === at ? next : x));
}

const readSets = () => cached('modSets', 'mod_sets_get');

async function keep(sets) {
  try {
    set({ cache: { ...S.cache, modSets: await call('mod_sets_save', { sets }) } });
    return true;
  } catch (e) {
    toast(t(e.message), 'error');
    return false;
  }
}

/** Switch the mods of `plan`, the ones to go first: one may have put its files in the place of
 * another's. What cannot be switched is said and the rest goes on. */
async function apply(plan, selectMap) {
  const all = [...plan.off.map((m) => [m, false]), ...plan.on.map((m) => [m, true])];
  set({ pendingMods: { ...S.pendingMods, ...Object.fromEntries(all.map(([m, on]) => [m.id, { on }])) } });
  for (const [m, on] of all) {
    try {
      await call('mod_set_enabled', { id: m.id, on });
    } catch (e) {
      toast(`${m.name}: ${t(e.message)}`, 'error');
    }
  }
  await loadContent();
  if (selectMap) {
    const found = (S.maps || []).find((m) => low(m.file) === low(selectMap));
    if (found && low(S.choice?.map) !== low(found.file)) choose({ map: found.file, entry: -1, start_trip: null });
  }
  await rereadUntil('mods', 'mods_status');
  const rest = { ...S.pendingMods };
  for (const [m] of all) delete rest[m.id];
  set({ pendingMods: rest });
}

const names = (list) => list.map((m) => m.name).join(', ');

/** Ask with what will change, then switch. */
function useSwitch() {
  const [ask, confirm] = useConfirm();
  const go = async (chosen, selectMap) => {
    const installed = S.cache.mods?.installed || [];
    const plan = planOf(chosen, installed);
    const gone = plan.missing.length > 0 && t('No longer installed: {mods}', { mods: plan.missing.join(', ') });
    if (!changes(plan)) {
      if (gone) toast(gone);
      return;
    }
    const text = [
      plan.on.length > 0 && t('Switched on: {mods}', { mods: names(plan.on) }),
      plan.off.length > 0 && t('Switched off: {mods}', { mods: names(plan.off) }),
      gone,
    ].filter(Boolean);
    if (await ask({ title: chosen ? chosen.name : 'All mods', text, yes: 'Switch' })) await apply(plan, selectMap);
  };
  return [go, confirm];
}

const mapLabel = (map) => {
  const parts = String(map || '').split(/[\\/]/).filter(Boolean);
  return parts.length > 1 && /global\.cfg$/i.test(parts[parts.length - 1]) ? parts[parts.length - 2] : parts[parts.length - 1] || map;
};

function SaveDialog({ sets, was, installed, onClose }) {
  const s = useStore();
  const [name, setName] = useState(was?.name || '');
  const [map, setMap] = useState(was?.map || '');
  const own = name.trim();
  const taken = !!own && low(own) !== low(was?.name) && sets.some((x) => low(x.name) === low(own));
  const save = async (mods) => {
    if (own && !taken && (await keep(withSet(sets, was?.name || own, { name: own, map, mods })))) onClose();
  };
  const now = () => installed.filter((m) => m.enabled).map(member);
  const maps = (s.maps || []).map((m) => [m.file, m.friendly || m.name]);
  // (its map may be switched off just now: the set keeps it)
  if (map && !maps.some(([f]) => f === map)) maps.unshift([map, mapLabel(map)]);
  return html`<${Dialog} title=${was ? was.name : 'Save as a set'} onClose=${onClose} footer=${html`
      <${Button} label="Cancel" onClick=${onClose} />
      ${was && html`<${Button} label="Take the mods that are on now" disabled=${!own || taken} onClick=${() => save(now())} />`}
      <${Button} kind="primary" icon="check" label="Save" disabled=${!own || taken} onClick=${() => save(was ? was.mods : now())} />`}>
    <div class="stack">
      <${Field} label="Name"><${Input} value=${name} onInput=${setName} /></${Field}>
      ${taken && html`<${Notice} kind="warn">${t('There is a set of this name already.')}</${Notice}>`}
      <${Field} label="Offer it with the map"><${Select} raw value=${map} options=${[['', t('None')], ...maps]} onChange=${setMap} /></${Field}>
    </div>
  </${Dialog}>`;
}

/** The card of the Mods page. */
export function ModSets({ installed }) {
  const s = useStore();
  useEffect(() => void readSets(), []);
  const [edit, setEdit] = useState(null);
  const [ask, confirm] = useConfirm();
  const [go, switching] = useSwitch();
  const sets = Array.isArray(s.cache.modSets) ? s.cache.modSets : null;
  const busy = Object.keys(s.pendingMods ?? {}).length > 0 || s.reading.mods;
  if (!installed.length && !sets?.length) return null;
  const drop = async (x) => {
    if (await ask({ title: x.name, text: 'Delete this set? The mods themselves stay as they are.', yes: 'Delete', danger: true })) keep(sets.filter((y) => y !== x));
  };
  const row = (x, label, plan) => html`<div class="list-item" key=${label} style="cursor:default">
    <div class="grow" style="min-width:0">
      <div class="title ellipsis">${label}</div>
      <div class="sub">${t('Mods')}: ${x ? x.mods.length : installed.length}${plan.missing.length ? ` - ${t('No longer installed: {mods}', { mods: plan.missing.join(', ') })}` : ''}</div>
    </div>
    <${Button} small kind=${changes(plan) ? '' : 'primary'} icon=${changes(plan) ? undefined : 'check'} label=${changes(plan) ? 'Switch' : 'On'} disabled=${busy || !changes(plan)} onClick=${() => go(x)} />
    ${x && html`<${Button} small kind="ghost" icon="edit" title="Change" onClick=${() => setEdit(x)} /><${Button} small kind="ghost" icon="trash" title="Delete" onClick=${() => drop(x)} />`}
  </div>`;
  return html`<${Card} title="Mod sets" hint="The mods that are on now, saved under a name: one click brings them back and switches the others off." actions=${html`<${Button} small icon="plus" label="Save as a set" disabled=${!sets || busy} onClick=${() => setEdit({ fresh: true })} />`}>
    ${s.readError.modSets && html`<${Notice} kind="danger">${s.readError.modSets}</${Notice}>`}
    ${!sets && !s.readError.modSets && html`<${Spinner} />`}
    ${sets && html`<div class="list" style="margin:0 -8px">
      ${row(null, t('All mods'), planOf(null, installed))}
      ${sets.map((x) => row(x, x.name, planOf(x, installed)))}
    </div>`}
    ${edit && html`<${SaveDialog} sets=${sets} was=${edit.fresh ? null : edit} installed=${installed} onClose=${() => setEdit(null)} />`}
    ${confirm}${switching}
  </${Card}>`;
}

const declined = new Set();
const offerKey = (map, name) => `${low(map)}|${low(name)}`;

/** Whether `mod` owns `map` (its folder or file, never a bare top-level folder like `maps`). */
const mapCovers = (mod, map) => {
  const file = low(map).replace(/\/+$/, '');
  const dir = file.endsWith('/global.cfg') ? file.slice(0, -'/global.cfg'.length) : file.replace(/\/[^/]*$/, '');
  return (mod.paths || []).some((p) => {
    const lp = low(p).replace(/\/+$/, '');
    if (!lp || !lp.includes('/')) return false;
    return lp === file || lp === dir || file.startsWith(`${lp}/`);
  });
};

/** What the Drive page offers: `own` for the chosen map (none when any set linked to it is
 * already on), and `offMaps` for sets that would switch a disabled map mod back on. */
export function offerState({ sets, map, installed, maps, declined: skip = new Set() }) {
  if (!Array.isArray(sets) || !Array.isArray(installed)) return { own: null, offMaps: [] };
  const chosen = low(map);
  const hasActive = (list) => list.some((x) => !changes(planOf(x, installed)));
  const linked = chosen ? sets.filter((x) => low(x.map) === chosen) : [];
  const own = linked.length && !hasActive(linked)
    ? linked.find((x) => !skip.has(offerKey(chosen, x.name))) || null
    : null;
  const offMaps = [];
  if (Array.isArray(maps)) {
    const available = new Set(maps.map((m) => low(m.file)));
    const byMap = new Map();
    for (const x of sets) {
      const m = low(x.map);
      if (!m || m === chosen || available.has(m)) continue;
      if (!byMap.has(m)) byMap.set(m, []);
      byMap.get(m).push(x);
    }
    for (const [m, list] of byMap) {
      if (hasActive(list)) continue;
      for (const x of list) {
        if (skip.has(offerKey(m, x.name))) continue;
        if (planOf(x, installed).on.some((mod) => mapCovers(mod, x.map))) offMaps.push(x);
      }
    }
  }
  return { own, offMaps };
}

/** On the Drive page: the set that goes with the chosen map, and sets that bring back maps
 * currently switched off as mods. */
export function ModSetOffer() {
  const s = useStore();
  const [, again] = useState(0);
  const [go, switching] = useSwitch();
  useEffect(() => {
    readSets();
    cached('mods', 'mods_status');
  }, []);
  if (s.choice?.lan_mode === 'join') return switching;
  const { own, offMaps } = offerState({
    sets: s.cache.modSets,
    map: s.choice?.map,
    installed: s.cache.mods?.installed,
    maps: s.maps,
    declined,
  });
  const busy = Object.keys(s.pendingMods ?? {}).length > 0;
  if (!own && !offMaps.length) return switching;
  const decline = (list) => {
    for (const x of list) declined.add(offerKey(x.map, x.name));
    again((n) => n + 1);
  };
  const offLabel = (x) => {
    const label = mapLabel(x.map);
    return low(x.name) === low(label) ? x.name : `${x.name} (${label})`;
  };
  return html`<${Notice}><div class="stack" style="gap:8px">
    ${own && html`<div class="row wrap">
      <span class="grow">${t('The mod set {name} goes with this map.', { name: own.name })}</span>
      ${busy ? html`<${Spinner} />` : html`<${Button} small kind="primary" label="Switch" onClick=${() => go(own)} />
      <${Button} small label="Not now" onClick=${() => decline([own])} />`}
    </div>`}
    ${offMaps.length > 0 && html`<div class="row wrap" style="gap:6px;align-items:center">
      <span class="grow">${t('Mod sets for maps that are switched off:')}</span>
      ${busy ? html`<${Spinner} />` : html`${offMaps.map((x) => html`<${Button} key=${offerKey(x.map, x.name)} small icon="map" onClick=${() => go(x, x.map)}>${offLabel(x)}</${Button}>`)}
      <${Button} small label="Not now" onClick=${() => decline(offMaps)} />`}
    </div>`}
  </div></${Notice}>${switching}`;
}
