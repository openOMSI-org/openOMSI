// AI Lists (a tab of Settings): which AI cars, lorries and buses a map's traffic and depots are made of, and which
// buses run on which line. Nothing new is added to the game here: every choice is from the
// library of the AI vehicles installed (and the buses, with their repaints). The changes are kept
// beside the map, in the content folder, as the files OMSI reads (`omsi-launcher-core`'s
// `ai_lists`); the map's own files stay as they are, and "Reset" deletes the changes.

import { html, useEffect, useMemo, useState } from '../../vendor/preact-htm.js';
import { S, useStore, set, toast } from '../store.js';
import { t } from '../i18n.js';
import { call } from '../api.js';
import { Icon } from '../icons.js';
import { Button, Dialog, Empty, Notice, Search, Segmented, Select, Slider, Spinner, Tag, useConfirm } from '../ui.js';
import { BusPreview } from '../preview.js';
import { listsModel, dirty, shouldRead, layerFor, tickRow, tickAll, paintRows } from './ai-lists-model.js';
import { ListProfiles } from './ai-list-profiles.js';

const ai = () => S.ai;
const up = (patch) => set({ ai: { ...S.ai, ...patch } });
const norm = (f) => String(f || '').replace(/\//g, '\\').trim().toLowerCase();
const same = (a, b) => String(a || '').trim().toLowerCase() === String(b || '').trim().toLowerCase();
const clone = (x) => JSON.parse(JSON.stringify(x));
const key = (g) => `${g.depot ? 'd' : 'c'}:${String(g.name).trim().toLowerCase()}`;
const isRail = (g) => g.vehicles.length > 0 && g.vehicles.every((v) => /\.zug$/i.test(v.file));

/** The name of a vehicle file as the library knows it, else its file name. */
function nameOf(file) {
  const v = ai().libIndex?.get(norm(file));
  if (v) return v.name;
  const stem = String(file).split(/[\\/]/).pop().replace(/\.[^.]+$/, '');
  return stem.replace(/_/g, ' ');
}

const folderOf = (file) => String(file).split(/[\\/]/).slice(0, -1).join('\\');
const slash = (file) => String(file).replace(/\\/g, '/');
const focusOn = (file, paint = '') => up({ focus: { file, paint } });
const focused = (file) => ai().focus && norm(ai().focus.file) === norm(file);

/** The vehicle pointed at, drawn by the game's own renderer (the same preview as Drive's). */
function Stage({ file, paint = '' }) {
  const s = useStore();
  const c = s.choice || {};
  return html`<div class="card ail-stage">
    ${file
      ? html`<${BusPreview} class="ail-view" look=${{ bus: slash(file), paint, map: s.ai.map, weather: c.weather, time: c.time, date: c.date }} />
        <div class="card-body"><b>${nameOf(file)}</b><div class="muted small">${folderOf(file)}</div>${paint && html`<div class="muted small">${paint}</div>`}</div>`
      : html`<div class="ail-view empty"><${Icon} name="bus" size=${40} /><p class="muted">${t('Click a vehicle to see it here.')}</p></div>`}
  </div>`;
}

async function readLibrary(refresh = false) {
  if ((ai().lib && !refresh) || ai().libLoading) return;
  up({ libLoading: true });
  try {
    const lib = await call('ai_vehicles', { refresh });
    up({ lib, libIndex: new Map(lib.map((v) => [norm(v.file), v])), libLoading: false });
  } catch (e) {
    up({ libLoading: false, error: String(e.message || e) });
  }
}

const { read, save, reset: resetMap, change } = listsModel({ call, get: ai, up, toast, t });

const setGroup = (g, fn) => {
  const groups = clone(ai().groups);
  const i = groups.findIndex((x) => key(x) === key(g));
  if (i < 0) return;
  fn(groups[i]);
  change({ groups });
};

const modified = (g) => {
  const was = ai().data?.defaults.find((d) => key(d) === key(g));
  return !was || JSON.stringify(was) !== JSON.stringify(g);
};

const resetGroup = (g) => {
  const was = ai().data?.defaults.find((d) => key(d) === key(g));
  if (!was) return;
  change({ groups: ai().groups.map((x) => (key(x) === key(g) ? clone(was) : x)) });
};

/** The next fleet number of a depot: one above the largest number there. */
function nextNumber(g) {
  const nums = g.typgroups.flatMap((tg) => tg.entries.map((e) => e.number)).filter((n) => /^\d+$/.test(String(n).trim())).map(Number);
  return String((nums.length ? Math.max(...nums) : 0) + 1);
}

function newEntries(g, n) {
  const out = [];
  const probe = { typgroups: [...g.typgroups, { entries: [] }] };
  for (let i = 0; i < n; i++) {
    const number = nextNumber(probe);
    out.push({ number, registration: '', paint: '', from: null, to: null });
    probe.typgroups[probe.typgroups.length - 1].entries.push(out[out.length - 1]);
  }
  return out;
}

/** A type the depot lacks is added to it with a few buses, so that a line can run it. */
function ensureInDepot(groups, name, file) {
  const g = groups.find((x) => x.depot && same(x.name, name));
  if (!g || g.typgroups.some((tg) => norm(tg.file) === norm(file))) return false;
  g.typgroups.push({ file, entries: newEntries(g, 3) });
  return true;
}

// --- the vehicle picker ---------------------------------------------------------------

function Picker({ title, kinds, onPick, onClose, hint, multi }) {
  const s = useStore();
  const a = s.ai;
  const [q, setQ] = useState('');
  const [kind, setKind] = useState(kinds[0][0]);
  const [sel, setSel] = useState(null);
  const [ticked, setTicked] = useState([]);
  const tick = (v) => setTicked((x) => (x.some((y) => y.file === v.file) ? x.filter((y) => y.file !== v.file) : [...x, v]));
  useEffect(() => {
    readLibrary();
  }, []);
  const list = useMemo(() => {
    const words = q.toLowerCase().split(/\s+/).filter(Boolean);
    return (a.lib || []).filter((v) => (kind === 'all' || v.kind === kind) && words.every((w) => (v.name + ' ' + v.folder).toLowerCase().includes(w)));
  }, [a.lib, q, kind]);
  const c = s.choice || {};
  return html`<${Dialog} title=${title} onClose=${onClose} wide class="ail-dialog"
    footer=${html`<${Button} label="Cancel" onClick=${onClose} />${multi && ticked.length > 0
      ? html`<${Button} kind="primary" icon="plus" label=${t('Add the {n} ticked', { n: ticked.length })} onClick=${() => onPick(ticked)} />`
      : html`<${Button} kind="primary" label="Use this vehicle" disabled=${!sel} onClick=${() => sel && onPick([sel])} />`}`}>
    ${hint && html`<p class="dim" style="margin-bottom:10px">${t(hint)}</p>`}
    <div class="ail-picker">
      <div class="ail-picker-left">
        <div class="ail-picker-bar">
          <${Search} value=${q} onInput=${setQ} autofocus />
          ${kinds.length > 1 && html`<${Segmented} value=${kind} options=${kinds} onChange=${setKind} />`}
        </div>
        ${!a.lib && html`<div class="row muted" style="padding:16px"><${Spinner} /> ${t('Reading the vehicles…')}</div>`}
        ${a.lib && !list.length && html`<${Empty} icon="search" title="Nothing found" />`}
        <div class="ail-picker-list">
          ${list.slice(0, 300).map((v) => html`<div class="ail-pick-row">
            ${multi && html`<button type="button" role="checkbox" aria-checked=${ticked.some((y) => y.file === v.file)} aria-label=${v.name} class=${'ail-tick' + (ticked.some((y) => y.file === v.file) ? ' on' : '')} title=${t('Tick to add several at once')} onClick=${() => tick(v)}>${ticked.some((y) => y.file === v.file) && html`<${Icon} name="check" size=${14} />`}</button>`}
            <button class=${'ail-pick' + (sel && sel.file === v.file ? ' on' : '')} onClick=${() => setSel(v)} onDblClick=${() => onPick([v])}>
              <span class="grow"><b>${v.name}</b><small>${v.folder}</small></span>
              <${Tag}>${t(v.kind === 'bus' ? 'Bus' : v.kind === 'aircraft' ? 'Aircraft' : 'AI vehicle')}</${Tag}>
            </button>
          </div>`)}
          ${list.length > 300 && html`<p class="muted" style="padding:8px 4px">${t('Type to narrow the list down.')}</p>`}
        </div>
      </div>
      <div class="ail-picker-right">
        ${sel
          ? html`<${BusPreview} class="ail-view" look=${{ bus: slash(sel.file), paint: '', map: a.map, weather: c.weather, time: c.time, date: c.date }} /><div class="card-body"><b>${sel.name}</b><div class="muted small">${sel.folder}</div></div>`
          : html`<div class="ail-view empty"><${Icon} name="bus" size=${40} /><p class="muted">${t('Click a vehicle to see it before you choose it.')}</p></div>`}
      </div>
    </div>
  </${Dialog}>`;
}

const CAR_KINDS = [['all', 'All'], ['ai', 'Cars and lorries'], ['bus', 'Buses']];
const BUS_KINDS = [['bus', 'Buses'], ['all', 'All']];

// --- groups of random traffic and other pools -----------------------------------------

function Vehicles({ g }) {
  const total = g.vehicles.reduce((n, v) => n + Math.max(0, Number(v.weight) || 0), 0) || 1;
  return html`<div class="ail-rows">
    ${g.vehicles.map((v, i) => html`<div class=${'ail-row' + (focused(v.file) ? ' on' : '')} key=${i} onClick=${() => focusOn(v.file)}>
      <span class="grow"><b>${nameOf(v.file)}</b><small>${folderOf(v.file)}</small></span>
      <label class="ail-weight" title=${t('How often it appears next to the others')}>
        <input class="input" type="number" min="0" step="1" value=${v.weight} onInput=${(e) => setGroup(g, (x) => (x.vehicles[i].weight = Math.max(0, Number(e.currentTarget.value) || 0)))} />
        <span class="muted">${Math.round((100 * Math.max(0, Number(v.weight) || 0)) / total)}%</span>
      </label>
      <${Button} kind="ghost" small label="Replace" onClick=${() => up({ pick: { kind: 'replace', group: g, index: i } })} />
      <${Button} kind="ghost" small icon="trash" title="Remove" onClick=${() => setGroup(g, (x) => x.vehicles.splice(i, 1))} />
    </div>`)}
    ${!g.vehicles.length && html`<p class="muted">${t('This group has no vehicles: the map takes nothing from it.')}</p>`}
  </div>`;
}

function TrafficTab() {
  const s = useStore();
  const a = s.ai;
  const groups = a.groups.filter((g) => !g.depot && !isRail(g));
  const sel = groups.find((g) => key(g) === a.sel) || groups.find((g) => a.data.groups.find((d) => key(d) === key(g))?.random) || groups[0];
  const random = a.data.groups.filter((g) => g.random).map(key);
  return html`<div class="ail-cols">
    <div class="card ail-side">
      ${groups.map((g) => html`<button class=${'ail-item' + (sel && key(g) === key(sel) ? ' on' : '')} onClick=${() => up({ sel: key(g), focus: null })}>
        <span class="grow"><b>${g.name}</b><small>${t(random.includes(key(g)) ? 'Random traffic' : 'Used by the timetable or flight paths')}</small></span>
        ${modified(g) && html`<span class="ail-dot" title=${t('Changed')}></span>`}
        <span class="muted">${g.vehicles.length}</span>
      </button>`)}
    </div>
    <div class="card ail-main">
      ${sel
        ? html`<div class="card-head"><div><h2>${sel.name}</h2><div class="hint">${t(random.includes(key(sel)) ? 'The cars that make up the random traffic of this kind.' : 'Not part of the random traffic: the timetable or the flight paths use it.')}</div></div>
            <div class="row"><${Button} small icon="refresh" label="Reset group" disabled=${!modified(sel)} onClick=${() => resetGroup(sel)} /><${Button} small kind="primary" icon="plus" label="Add vehicle" onClick=${() => up({ pick: { kind: 'add', group: sel } })} /></div></div>
          <div class="card-body"><${Vehicles} g=${sel} /></div>`
        : html`<${Empty} icon="traffic" title="No groups" />`}
    </div>
    <${Stage} file=${a.focus?.file || sel?.vehicles[0]?.file} paint=${a.focus?.paint || ''} />
  </div>`;
}

// --- depots ---------------------------------------------------------------------------

// (the paint drop-down of the ticked buses: "Its own paint" under a value of its own, so that
// nothing is shown chosen until a paint is picked)
const OWN = 'own'.concat(String.fromCharCode(1));

function PaintSelect({ file, value, onChange, bulk }) {
  const s = useStore();
  const k = norm(file);
  const known = s.ai.paints?.[k];
  useEffect(() => {
    if (known || s.ai.paintsAsked?.has(k)) return;
    (s.ai.paintsAsked ||= new Set()).add(k);
    call('ai_vehicle_paints', { file })
      .then((p) => up({ paints: { ...ai().paints, [k]: p } }))
      .catch(() => up({ paints: { ...ai().paints, [k]: [] } }));
  }, [k]);
  const options = [[bulk ? OWN : '', 'Its own paint'], ...(known || []).map((p) => [p, p])];
  if (bulk) return html`<${Select} value=${null} placeholder="Paint" options=${options} onChange=${(p) => onChange(p === OWN ? '' : p)} raw=${false} />`;
  return html`<${Select} value=${value || ''} options=${options} onChange=${onChange} raw=${false} />`;
}

const dateText = (d) => (d ? `${String(d).slice(0, 4)}-${String(d).slice(4, 6)}-${String(d).slice(6, 8)}` : '');

/** The rows of type `ti` of depot `g` ticked to be given one paint (#4020). */
const ticksOf = (g, ti) => (ai().ticked?.group === key(g) && ai().ticked.type === ti ? ai().ticked.rows : []);
/** An edit that adds or removes rows or types: the ticks would point at other buses, so they go. */
const reshape = (g, fn) => {
  up({ ticked: null });
  setGroup(g, fn);
};

/** The depot file of one type (#3650): the group's, or one of the files next to the bus. */
function HofSelect({ file, value, onChange }) {
  const s = useStore();
  const k = norm(file);
  const known = s.ai.hofs?.[k];
  useEffect(() => {
    if (known || s.ai.hofsAsked?.has(k)) return;
    (s.ai.hofsAsked ||= new Set()).add(k);
    call('ai_vehicle_hofs', { file })
      .then((h) => up({ hofs: { ...ai().hofs, [k]: h } }))
      .catch(() => up({ hofs: { ...ai().hofs, [k]: [] } }));
  }, [k]);
  const options = [['', "The depot's file"], ...(known || []).map((h) => [h, h])];
  if (value && !options.some((o) => o[0] === value)) options.push([value, value]);
  return html`<span title=${t('The depot file (.hof) the buses of this type show their destinations from')} onClick=${(ev) => ev.stopPropagation()}><${Select} value=${value || ''} options=${options} onChange=${onChange} raw=${false} /></span>`;
}

function TypGroup({ g, ti }) {
  const tg = g.typgroups[ti];
  const ticks = ticksOf(g, ti);
  const stop = (fn) => (ev) => (ev.stopPropagation(), fn());
  return html`<div class="ail-type">
    <div class=${'ail-type-head' + (focused(tg.file) && !ai().focus.paint ? ' on' : '')} onClick=${() => focusOn(tg.file)}>
      <span class="grow"><b>${nameOf(tg.file)}</b><small>${folderOf(tg.file)}</small></span>
      ${ticks.length > 0 && html`<${Tag}>${ticks.length}</${Tag}>
        <span onClick=${(ev) => ev.stopPropagation()}><${PaintSelect} bulk file=${tg.file} onChange=${(p) => setGroup(g, (x) => paintRows(x.typgroups[ti].entries, ticks, p))} /></span>
        <${Button} small label="Clear" onClick=${stop(() => up({ ticked: null }))} />`}
      ${tg.entries.length > 0 && html`<${Button} small label="Select all" onClick=${stop(() => up({ ticked: tickAll(ai().ticked, key(g), ti, tg.entries.length) }))} />`}
      <${HofSelect} file=${tg.file} value=${tg.hof} onChange=${(h) => setGroup(g, (x) => (x.typgroups[ti].hof = h || null))} />
      <${Button} small label="Replace type" onClick=${() => up({ pick: { kind: 'type', group: g, index: ti } })} />
      <${Button} small icon="plus" label="Add bus" onClick=${() => reshape(g, (x) => x.typgroups[ti].entries.push(...newEntries(x, 1)))} />
      <${Button} kind="ghost" small icon="trash" title="Remove" onClick=${() => reshape(g, (x) => x.typgroups.splice(ti, 1))} />
    </div>
    <div class="ail-entries">
      ${tg.entries.map((e, i) => html`<div class=${'ail-entry' + (focused(tg.file) && ai().focus.paint && ai().focus.paint === e.paint ? ' on' : '')} key=${i} onClick=${() => focusOn(tg.file, e.paint)}>
        <button type="button" role="checkbox" aria-checked=${ticks.includes(i)} aria-label=${e.number} class=${'ail-tick' + (ticks.includes(i) ? ' on' : '')} onClick=${stop(() => up({ ticked: tickRow(ai().ticked, key(g), ti, i) }))}>${ticks.includes(i) && html`<${Icon} name="check" size=${14} />`}</button>
        <input class="input" value=${e.number} title=${t('Fleet number')} placeholder=${t('Number')} onInput=${(ev) => setGroup(g, (x) => (x.typgroups[ti].entries[i].number = ev.currentTarget.value))} />
        <input class="input" value=${e.registration} title=${t('Plate')} placeholder=${t('Plate')} onInput=${(ev) => setGroup(g, (x) => (x.typgroups[ti].entries[i].registration = ev.currentTarget.value))} />
        <${PaintSelect} file=${tg.file} value=${e.paint} onChange=${(p) => setGroup(g, (x) => (x.typgroups[ti].entries[i].paint = p))} />
        <span class="muted ail-dates">${e.from || e.to ? t('{from} to {to}', { from: dateText(e.from) || t('always'), to: dateText(e.to) || t('always') }) : ''}</span>
        <${Button} kind="ghost" small icon="x" title="Remove" onClick=${() => reshape(g, (x) => x.typgroups[ti].entries.splice(i, 1))} />
      </div>`)}
      ${!tg.entries.length && html`<p class="muted">${t('No bus of this type: it never runs.')}</p>`}
    </div>
  </div>`;
}

function DepotTab() {
  const s = useStore();
  const a = s.ai;
  const groups = a.groups.filter((g) => g.depot);
  const sel = groups.find((g) => key(g) === a.sel) || groups[0];
  if (!groups.length) return html`<${Empty} icon="garage" title="This map has no depot buses" text="Its timetable buses come from the plain groups of the other tab, or it has no timetable." />`;
  return html`<div class="ail-cols">
    <div class="card ail-side">
      ${groups.map((g) => html`<button class=${'ail-item' + (key(g) === key(sel) ? ' on' : '')} onClick=${() => up({ sel: key(g), focus: null, ticked: null })}>
        <span class="grow"><b>${g.name}</b><small>${g.hof || ''}</small></span>
        ${modified(g) && html`<span class="ail-dot" title=${t('Changed')}></span>`}
        <span class="muted">${g.typgroups.reduce((n, tg) => n + tg.entries.length, 0)}</span>
      </button>`)}
    </div>
    <div class="card ail-main">
      <div class="card-head"><div><h2>${sel.name}</h2><div class="hint">${t('The buses of this depot: the timetable draws its buses from here, in proportion to how many of each type there are.')}</div></div>
        <div class="row"><${Button} small icon="refresh" label="Reset group" disabled=${!modified(sel)} onClick=${() => resetGroup(sel)} /><${Button} small kind="primary" icon="plus" label="Add type" onClick=${() => up({ pick: { kind: 'newtype', group: sel } })} /></div></div>
      <div class="card-body">${sel.typgroups.map((_, i) => html`<${TypGroup} g=${sel} ti=${i} key=${i} />`)}</div>
    </div>
    <${Stage} file=${a.focus?.file || sel.typgroups[0]?.file} paint=${a.focus?.paint || ''} />
  </div>`;
}

// --- lines ----------------------------------------------------------------------------

function ruleOf(line) {
  return ai().rules.find((r) => same(r.line, line.name));
}

function setRule(line, patch) {
  const rules = clone(ai().rules);
  const i = rules.findIndex((r) => same(r.line, line.name));
  if (patch === null) {
    if (i >= 0) rules.splice(i, 1);
  } else if (i >= 0) rules[i] = { ...rules[i], ...patch };
  else rules.push({ line: line.name, mode: 'only', factor: 1, types: [], numbers: [], ...patch });
  change({ rules });
}

/** The line's own buses (#5013), by their fleet numbers: every one a bus of its depots. */
function OwnBuses({ line, rule }) {
  const numbers = rule.numbers || [];
  const buses = ai()
    .groups.filter((g) => g.depot && line.groups.some((n) => same(n, g.name)))
    .flatMap((g) => g.typgroups.flatMap((tg) => tg.entries.map((e) => ({ file: tg.file, number: String(e.number).trim(), paint: e.paint }))))
    .filter((b) => b.number);
  const text = (b) => [nameOf(b.file), b.paint].filter(Boolean).join(', ');
  const free = buses.filter((b) => !numbers.some((n) => same(n, b.number)));
  return html`<div class="ail-rows">
    <p class="muted">${t('The tours of this line take these buses in this order, with their fleet number, plate and paint. Further tours get other buses of the same types. Numbers and paints are set under Depot buses. On every day they go to the first tours of that day.')}</p>
    ${numbers.map((n, i) => {
      const b = buses.find((x) => same(x.number, n));
      return html`<div class=${'ail-row' + (b && focused(b.file) ? ' on' : '')} key=${n} onClick=${() => b && focusOn(b.file, b.paint)}>
        <span class="grow"><b>${n}</b><small>${b ? text(b) : ''}</small></span>
        <${Button} kind="ghost" small icon="trash" title="Remove" onClick=${() => setRule(line, { numbers: numbers.filter((_, j) => j !== i) })} />
      </div>`;
    })}
    <${Select} value=${null} placeholder="Add bus" raw options=${free.map((b) => [b.number, `${b.number}: ${text(b)}`])} disabled=${!free.length} onChange=${(n) => setRule(line, { numbers: [...numbers, n] })} />
  </div>`;
}

function LinesTab() {
  const s = useStore();
  const a = s.ai;
  const [q, setQ] = useState('');
  const lines = a.data.lines.filter((l) => l.groups.some((n) => a.groups.some((g) => g.depot && same(g.name, n))) && (!q || l.name.toLowerCase().includes(q.toLowerCase())));
  const sel = lines.find((l) => l.name === a.line) || lines[0];
  if (!a.data.lines.length) return html`<${Empty} icon="route" title="This map has no lines" />`;
  const rule = sel && ruleOf(sel);
  return html`<div class="ail-cols">
    <div class="card ail-side">
      <div style="padding:8px"><${Search} value=${q} onInput=${setQ} /></div>
      ${lines.map((l) => html`<button class=${'ail-item' + (sel && l.name === sel.name ? ' on' : '')} onClick=${() => up({ line: l.name, focus: null })}>
        <span class="grow"><b>${l.name}</b><small>${l.groups.join(', ')}</small></span>
        ${ruleOf(l) && html`<span class="ail-dot" title=${t('Changed')}></span>`}
      </button>`)}
    </div>
    <div class="card ail-main">
      ${sel
        ? html`<div class="card-head"><div><h2>${t('Line {name}', { name: sel.name })}</h2><div class="hint">${t('Which buses run on this line. The line keeps its tours and times: only the bus changes.')}</div></div>
            <div class="row"><${Button} small icon="refresh" label="Reset line" disabled=${!rule} onClick=${() => setRule(sel, null)} /></div></div>
          <div class="card-body ail-stack">
            ${sel.map_rule && !rule && html`<${Notice}>${t('The map has rules of its own for this line (a bus type or a fleet number for some of its tours). Choosing one here goes before them.')}</${Notice}>`}
            <${Segmented} value=${rule ? rule.mode : 'map'} onChange=${(m) => (m === 'map' ? setRule(sel, null) : setRule(sel, { mode: m }))}
              options=${[['map', 'As the map has it'], ['only', 'Only these types'], ['prefer', 'Mostly these types'], ['own', 'Its own buses']]} />
            ${rule && rule.mode === 'prefer' && html`<${Slider} label="Tours that get one of these types" value=${Math.round(rule.factor * 100)} min=${10} max=${100} step=${5} format=${(v) => v + '%'} onChange=${(v) => setRule(sel, { factor: v / 100 })} />`}
            ${rule?.mode === 'own' && html`<${OwnBuses} line=${sel} rule=${rule} />`}
            ${rule && rule.mode !== 'own' && html`<div class="ail-rows">
              ${rule.types.map((f, i) => html`<div class=${'ail-row' + (focused(f) ? ' on' : '')} key=${i} onClick=${() => focusOn(f)}>
                <span class="grow"><b>${nameOf(f)}</b><small>${folderOf(f)}</small></span>
                <${Button} kind="ghost" small icon="trash" title="Remove" onClick=${() => setRule(sel, { types: rule.types.filter((_, j) => j !== i) })} />
              </div>`)}
              ${!rule.types.length && html`<p class="muted">${t('Add the types this line runs.')}</p>`}
              <div><${Button} small kind="primary" icon="plus" label="Add type" onClick=${() => up({ pick: { kind: 'rule', line: sel } })} /></div>
            </div>`}
            ${!rule && html`<p class="muted">${t('The buses of this line are drawn from its depot as the map says.')}</p>`}
          </div>`
        : html`<${Empty} icon="route" title="No lines use a depot here" />`}
    </div>
    <${Stage} file=${a.focus?.file || rule?.types[0]} paint=${a.focus?.paint || ''} />
  </div>`;
}

// --- the page -------------------------------------------------------------------------

function onPick(vs) {
  const a = ai();
  if (a.busy || !vs.length) return;
  const v = vs[0];
  const p = a.pick;
  const groups = clone(a.groups);
  const g = p.group && groups.find((x) => key(x) === key(p.group));
  if (p.kind === 'replace') g.vehicles[p.index].file = v.file;
  else if (p.kind === 'add') {
    for (const w of vs) if (!g.vehicles.some((x) => norm(x.file) === norm(w.file))) g.vehicles.push({ file: w.file, weight: 1 });
  } else if (p.kind === 'type') {
    // the buses keep their numbers; a repaint of another model does not exist on this one
    g.typgroups[p.index].file = v.file;
    g.typgroups[p.index].entries.forEach((e) => (e.paint = ''));
  } else if (p.kind === 'newtype') {
    for (const w of vs) if (!g.typgroups.some((x) => norm(x.file) === norm(w.file))) g.typgroups.push({ file: w.file, entries: newEntries(g, 3) });
  } else if (p.kind === 'rule') {
    const rules = clone(a.rules);
    const r = rules.find((x) => same(x.line, p.line.name));
    const notes = [];
    for (const w of vs) {
      if (r && !r.types.some((f) => norm(f) === norm(w.file))) {
        r.types.push(w.file);
        // a type the line's depots do not have is added to them
        const added = p.line.groups.filter((n) => ensureInDepot(groups, n, w.file));
        if (added.length) notes.push(t('{type} was added to {depot}, with a few buses.', { type: w.name, depot: added.join(', ') }));
      }
    }
    if (notes.length) toast(notes.join(' '), 'info');
    // (a type added to a depot changes its shape: the ticks made before go, #4020)
    change({ groups, rules, pick: null, ticked: null });
    return;
  }
  change({ groups, pick: null, ticked: null });
}

export function AiListsPage() {
  const s = useStore();
  const maps = s.maps || [];
  if (!s.ai) S.ai = { map: null, date: '', loaded: null, data: null, groups: [], saved: [], rules: [], savedRules: [], tab: 'traffic', sel: null, line: null, pick: null, busy: false, lib: null, libIndex: null, paints: {} };
  const a = s.ai;
  const date = s.choice?.date || s.boot?.now?.date || '';
  const want = a.map && maps.some((m) => m.file === a.map) ? a.map : maps.find((m) => m.file === s.choice?.map)?.file || maps[0]?.file;
  const [ask, confirm] = useConfirm();
  useEffect(() => {
    const layer = layerFor(a, want, date);
    if (shouldRead(S.ai, want, date, layer)) {
      S.ai.date = date;
      read(want, date, layer);
    }
  }, [want, date, a.layer, a.loaded, a.busy, dirty(a)]);
  useEffect(() => {
    // (a vehicle installed since the last visit shows up: the library is read again, the old one shown meanwhile)
    readLibrary(!!ai().lib);
  }, []);
  if (!maps.length) return html`<${Notice}>${t('No maps found.')}</${Notice}>`;
  const d = a.data;
  const changed = d && dirty(a);
  const pk = a.pick;
  return html`<div class=${'ail' + (a.busy ? ' busy' : '')} inert=${a.busy || undefined}>
    <p class="dim">${t("Choose which AI cars and buses a map's traffic is made of, and which buses run on which line. You choose from the vehicles you have installed; nothing new is added, and the map's own lists stay as they are.")}</p>
    <div class="ail-bar">
      <div style="min-width:240px;flex:1;max-width:420px"><${Select} value=${want} raw options=${maps.map((m) => [m.file, m.name])} onChange=${(f) => !changed && !a.busy && up({ map: f, layer: '', loaded: null })} disabled=${changed || a.busy} /></div>
      ${d?.chrono?.length > 0 && html`<div style="min-width:200px"><${Select} value=${a.layer || ''} raw options=${[['', t('Every date (the map)')], ...d.chrono.map((c) => [c, t('Scenario {name}', { name: c })])]} onChange=${(layer) => !changed && !a.busy && up({ layer })} disabled=${changed || a.busy} /></div>`}
      <${Segmented} value=${a.tab} onChange=${(tab) => up({ tab })} options=${[['traffic', 'Traffic'], ['depot', 'Depot buses'], ['lines', 'Lines']]} />
      <div class="grow"></div>
      ${d?.edited && html`<${Tag}>${t('This map has your changes')}</${Tag}>`}
      <${Button} icon="refresh" label="Reset the map" disabled=${!d?.edited || a.busy} onClick=${async () => (await ask({ title: 'Reset the AI lists?', text: 'The map goes back to its own AI lists and line rules. Your changes to this map are deleted.', yes: 'Reset', danger: true })) && resetMap()} />
    </div>
    ${d && html`<${ListProfiles} a=${a} change=${change} />`}
    ${a.error && html`<${Notice} kind="danger">${a.error}</${Notice}>`}
    ${!d && !a.error && html`<div class="row muted" style="padding:16px"><${Spinner} /> ${t('Reading the lists…')}</div>`}
    ${d && html`<${Notice}>${d.layer
      ? t('Changes to the cars and depots hold only while the scenario {name} runs; line rules hold on every date. The lists shown are those of {date}.', { name: d.layer, date: d.date })
      : t('Changes hold on every date of this map. The lists shown are those of {date}.', { date: d.date })}</${Notice}>`}
    ${d && a.tab === 'traffic' && html`<${TrafficTab} />`}
    ${d && a.tab === 'depot' && html`<${DepotTab} />`}
    ${d && a.tab === 'lines' && html`<${LinesTab} />`}
    ${changed && html`<div class="ail-save"><span>${t('You have unsaved changes.')}</span>
      <${Button} label="Discard" onClick=${() => change({ groups: clone(a.saved), rules: clone(a.savedRules) })} />
      <${Button} kind="primary" icon="save" label="Save" disabled=${a.busy} onClick=${save} /></div>`}
    ${pk && html`<${Picker}
      title=${pk.kind === 'replace' ? 'Replace with' : pk.kind === 'rule' ? 'Add a type to the line' : pk.kind === 'add' ? 'Add a vehicle' : pk.kind === 'type' ? 'Replace the type with' : 'Add a type to the depot'}
      kinds=${pk.kind === 'type' || pk.kind === 'newtype' || pk.kind === 'rule' ? BUS_KINDS : CAR_KINDS}
      hint=${pk.kind === 'rule' ? 'A type the depot does not have yet is added to it with a few buses.' : ''}
      multi=${pk.kind === 'add' || pk.kind === 'newtype' || pk.kind === 'rule'}
      onPick=${onPick} onClose=${() => up({ pick: null })} />`}
    ${confirm}
  </div>`;
}
