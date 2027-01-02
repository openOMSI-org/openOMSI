import { html, useContext, useState, useMemo, useEffect, useRef } from '../../vendor/preact-htm.js';
import { S, useStore, remembered, remember } from '../store.js';
import { t } from '../i18n.js';
import { SetvarDialog } from '../preview.js';
import { Icon } from '../icons.js';
import { Search, Segmented, Empty, Spinner, Notice, Field, Select, Input, Button, Tag } from '../ui.js';
import { choose, curBus, busFile, serverBuses, selectableVehicles, noServerBus, curMap, transportRefusal } from '../data.js';
import { families, toggleFavourite } from './bus-picker.js';

const favKey = (file) => file.replace(/\\/g, '/').toLowerCase();

export function withoutMaker(name, maker) {
  if (!maker || !name.toLowerCase().startsWith(maker.toLowerCase())) return name;
  const rest = name.slice(maker.length).replace(/^[\s\-–|:,/]+/, '');
  return rest || name;
}

/** The models of `families` under their makes. (The game's "Place a vehicle" follows the same
 * rules: crates/omsi-launcher-model/src/bus_list.rs, pinned by tests/fixtures/bus-list.json.) */
export function byMaker(fams) {
  const by = new Map();
  for (const f of fams) {
    if (!by.has(f.maker)) by.set(f.maker, []);
    by.get(f.maker).push(f);
  }
  return [...by.entries()].map(([maker, fs]) => ({ maker, fams: fs, count: fs.reduce((n, f) => n + f.versions.length, 0) }));
}

export const isFavourite = (file) => S.favourites.includes(favKey(file));

function takeBus(file) {
  const c = S.choice;
  if (file === c.bus) return;
  // (a hand-picked depot file stays when the new bus has one of that name, as the game's own launcher kept it)
  const v = selectableVehicles().find((x) => x.file === file);
  const keep = c.hof_manual && v?.hofs?.some((h) => h.toLowerCase() === (c.hof || '').toLowerCase());
  choose({ bus: file, paint: '', number: '', ...(keep ? {} : { hof_manual: false }) });
}

const press = (fn) => ({
  tabIndex: 0,
  onClick: fn,
  onKeyDown: (e) => {
    if (e.target !== e.currentTarget || (e.key !== 'Enter' && e.key !== ' ')) return;
    e.preventDefault();
    fn();
  },
});

function Star({ file }) {
  const on = isFavourite(file);
  return html`<button type="button" class=${'star' + (on ? ' on' : '')} title=${t(on ? 'Remove from the favourites' : 'Add to the favourites')}
    onClick=${(e) => (e.stopPropagation(), toggleFavourite(file))}><${Icon} name="star" /></button>`;
}

const curMapRefusal = (v) => transportRefusal(curMap(), v);

/** The arrival announcements are on and this bus's scripts have no IBIS forward key for them
 *  to press: they stay silent on it (#3281). */
const NO_ANNOUNCE = "This bus's IBIS has no forward key, so the arrival announcements stay silent on it.";
const noAnnounce = (v) => !!S.settings?.auto_announce && !S.settings.announce_universal && v.auto_announce === false;

function BusRow({ v, label, sub, indent, chosen }) {
  return html`<div class=${'bus-row bus' + (indent === 2 ? ' deep' : '') + (chosen ? ' on' : '')} aria-current=${chosen} ...${press(() => takeBus(v.file))}>
    <div class="grow">
      <div class="title ellipsis" title=${label}>${label}</div>
      ${sub && html`<div class="sub ellipsis">${sub}</div>`}
    </div>
    ${curMapRefusal(v) && html`<span class="warn-fg" title=${curMapRefusal(v)}><${Icon} name="alert" size=${16} /></span>`}
    ${v.missing_packs?.length > 0 && html`<span class="warn-fg" title=${t('Parts missing')}><${Icon} name="alert" size=${16} /></span>`}
    ${noAnnounce(v) && html`<${Tag} title=${t(NO_ANNOUNCE)}>${t('No auto announce')}</${Tag}>`}
    ${v.installed && html`<${Tag}>${t('Mod')}</${Tag}>`}
    ${v.server_catalog && html`<${Tag}>${t('Server')}</${Tag}>`}
    <${Star} file=${v.file} />
  </div>`;
}

function FamilyRows({ f, chosen, open, toggle, all }) {
  if (f.versions.length === 1) {
    const v = f.versions[0].v;
    const label = withoutMaker(v.name, f.maker);
    const paints = v.paints.length ? t('{n} paints', { n: v.paints.length + 1 }) : null;
    return html`<${BusRow} v=${v} label=${label} sub=${paints} indent=${1} chosen=${v.file === chosen} />`;
  }
  const shown = all || open.has(f.key);
  const has = f.versions.some((x) => x.v.file === chosen);
  return html`<div class=${'bus-row family' + (has ? ' has' : '')} aria-expanded=${shown} ...${press(() => toggle(f.key))}>
      <div class="grow">
        <div class="title ellipsis" title=${f.name}>${withoutMaker(f.name, f.maker)}</div>
        <div class="sub ellipsis">${t('{n} versions', { n: f.versions.length })}</div>
      </div>
      <${Icon} name=${shown ? 'down' : 'right'} size=${18} />
    </div>
    ${shown && f.versions.map((x) => html`<${BusRow} key=${x.v.file} v=${x.v} label=${x.label} sub=${x.v.paints.length ? t('{n} paints', { n: x.v.paints.length + 1 }) : null} indent=${2} chosen=${x.v.file === chosen} />`)}`;
}

export function BusList() {
  const s = useStore();
  const [q, setQ] = useState('');
  const [show, setShow] = useState('all');
  const joined = serverBuses(s.choice);
  const all = selectableVehicles(s.choice);
  const ql = q.trim().toLowerCase();
  const list = all
    .filter((v) => show !== 'fav' || s.favourites.includes(favKey(v.file)))
    .filter((v) => show !== 'mods' || v.installed)
    .filter((v) => !ql || `${v.name} ${v.manufacturer} ${v.type_name} ${v.folder}`.toLowerCase().includes(ql));
  const fams = useMemo(() => families(list, s.favourites), [list.map((x) => x.file).join('|'), s.favourites]);
  const makers = useMemo(() => byMaker(fams), [fams]);
  const chosen = s.choice.bus;
  const [open, setOpen] = useState(() => new Set());
  const box = useRef();
  useEffect(() => {
    const f = fams.find((x) => x.versions.some((y) => y.v.file === chosen));
    if (!f) return;
    setOpen((o) => new Set([...o, 'm:' + f.maker, f.key]));
    requestAnimationFrame(() => box.current?.querySelector('.bus-row.on')?.scrollIntoView({ block: 'nearest' }));
  }, [!!s.vehicles, chosen]);
  const toggle = (key) => setOpen((o) => {
    const n = new Set(o);
    if (n.has(key)) n.delete(key);
    else n.add(key);
    return n;
  });
  if (!s.vehicles) {
    return html`<div class="row muted"><${Spinner} /> ${s.vehiclesProgress ? t('Reading the buses… {done} of {total}', s.vehiclesProgress) : t('Reading the buses…')}</div>`;
  }
  if (s.errors.vehicles) return html`<${Notice} kind="danger">${s.errors.vehicles}</${Notice}>`;
  if (!all.length) return html`<${Notice} kind="warn">${t(joined ? 'The server offers none of the vehicles installed here' : 'No bus is installed.')}</${Notice}>`;
  const everything = !!ql || show !== 'all';
  return html`<div class="bus-pick">
    <${Search} value=${q} onInput=${setQ} placeholder="Search buses" />
    <div class="row">
      <span class="muted small grow">${t('{n} buses', { n: list.length })}</span>
      <${Segmented} value=${show} options=${[['all', 'All'], ['fav', 'Starred'], ['mods', 'Mods']]} onChange=${setShow} />
    </div>
    <div class="bus-list" ref=${box}>
      ${makers.length === 0 && html`<${Empty} icon="bus" title=${show === 'fav' ? 'No starred bus' : 'No bus found'} text=${show === 'fav' ? 'Star a bus to find it here.' : null} />`}
      ${makers.map((m) => {
        const key = 'm:' + m.maker;
        if (m.count === 1) {
          const v = m.fams[0].versions[0].v;
          return html`<div key=${key} class=${'bus-row maker' + (v.file === chosen ? ' on' : '')} aria-current=${v.file === chosen} ...${press(() => takeBus(v.file))}>
            <${Icon} name="bus" size=${20} />
            <div class="grow">
              <div class="title ellipsis">${m.maker || v.name}</div>
              <div class="sub ellipsis">${m.maker ? withoutMaker(v.name, m.maker) : v.type_name}</div>
            </div>
            <${Star} file=${v.file} />
          </div>`;
        }
        const shown = everything || open.has(key);
        const has = m.fams.some((f) => f.versions.some((x) => x.v.file === chosen));
        return html`<div key=${key} class=${'bus-row maker' + (has ? ' has' : '') + (shown ? ' open' : '')} aria-expanded=${shown} ...${press(() => toggle(key))}>
            <${Icon} name="bus" size=${20} />
            <div class="grow">
              <div class="title ellipsis">${m.maker || t('Other')}</div>
              <div class="sub ellipsis">${t('{n} buses', { n: m.count })}</div>
            </div>
            <${Icon} name=${shown ? 'down' : 'right'} size=${18} />
          </div>
          ${shown && m.fams.map((f) => html`<${FamilyRows} key=${f.key} f=${f} chosen=${chosen} open=${open} toggle=${toggle} all=${!!ql} />`)}`;
      })}
    </div>
  </div>`;
}

/** A `[setvar]` of the bus's repaints: one of the values they give it, or a typed one. */
export function SetvarField({ variable, labels }) {
  const setvars = useStore().choice.setvars || {};
  const value = setvars[variable.name] ?? '';
  const values = variable.values.some((x) => x.value === '0') ? variable.values : [{ value: '0', paints: [] }, ...variable.values];
  const typed = values.some((x) => x.value === value) ? '' : value;
  const [draft, setDraft] = useState(typed);
  useEffect(() => setDraft(typed), [variable.name, value]);
  const pick = (next) => {
    const { [variable.name]: _, ...others } = setvars;
    choose({ setvars: next === '' ? others : { ...others, [variable.name]: next } });
  };
  const commit = () => {
    const text = draft.trim().replace(',', '.');
    if (/^[+-]?\d+(\.\d+)?$/.test(text)) pick(String(Number(text)));
    else if (text === '' && typed) pick('');
    else setDraft(typed);
  };
  const paints = (x) => x.paints.slice(0, 3).join(', ') + (x.paints.length > 3 ? ` +${x.paints.length - 3}` : '');
  const options = values.map((x) => {
    const text = labels?.[x.value] || paints(x);
    return [x.value, text ? `${x.value} - ${text}` : x.value];
  });
  return html`<${Field} label=${variable.name}>
    <${Select} raw value=${value} options=${[['', t('Automatic')], ...options]} onChange=${pick} />
    <${Input} value=${draft} placeholder="Custom" onInput=${setDraft} onChange=${commit} />
  </${Field}>`;
}

/** The given `[setvar]` variables of the bus, a field each. */
export function Setvars({ variables }) {
  return html`<div class="grid-2">${variables.map((x) => html`<${SetvarField} key=${x.name} variable=${x} />`)}</div>`;
}

const setvarLabel = 'Setvars';

export function SetvarButton() {
  const dialog = useContext(SetvarDialog);
  if (!dialog) return null;
  return html`<button type="button" class="btn sv-open" aria-haspopup="dialog"
    disabled=${!dialog.bus} onClick=${dialog.show}>
    <span aria-hidden="true">◉</span> ${setvarLabel}
  </button>`;
}

export function BusOptions() {
  const dialog = useContext(SetvarDialog);
  const s = useStore();
  const c = s.choice;
  const v = curBus();
  const [more, setMore] = useState(() => remembered('bus-details', '0') === '1');
  if (!v) return null;
  const paints = [['', v.default_paint ? `${t('Standard')} (${v.default_paint})` : t('Standard')], ...v.paints.map((p) => [p, p])];
  const at = Math.max(0, paints.findIndex(([p]) => p === c.paint));
  const step = (d) => choose({ paint: paints[(at + d + paints.length) % paints.length][0] });
  const numbers = v.numbers || [];
  // The onboard computer the bus's repaints name (an IBIS unit, a ticket printer): the player
  // picks one of the values a paint gives the variable, and the game gets it over the paint's
  // own [setvar], before its {init} - the pack's own [visible] mesh and script swap do the rest.
  const setvars = c.setvars || {};
  const computers = (v.variables || []).filter((x) => x.onboard_computer && x.values.length > 0);
  const others = (v.variables || []).filter((x) => !x.onboard_computer);
  const pickOnboard = (name, value) => {
    const next = { ...setvars };
    if (value === '') delete next[name];
    else next[name] = value;
    choose({ setvars: next });
  };
  const hofs = [['', `${t('Automatic')}${s.hof ? ` (${s.hof})` : ''}`], ...v.hofs.map((h) => [h, h])];
  const flip = () => {
    setMore(!more);
    remember('bus-details', more ? '0' : '1');
  };
  return html`<div class="stack bus-options">
    ${noServerBus() && html`<${Notice} kind="danger">${t('The server has no available vehicles')}</${Notice}>`}
    ${v.server_only && html`<${Notice} kind="info">${t('Server-only bus: required files will be verified and fetched for this session when you start.')}</${Notice}>`}
    <${Field} label="Livery">
      <div class="row livery">
        <div class="grow"><${Select} raw value=${c.paint} options=${paints} onChange=${(paint) => choose({ paint })} /></div>
        <${Button} icon="left" title="Preview previous livery" disabled=${paints.length < 2} onClick=${() => step(-1)} />
        <${Button} icon="right" title="Preview next livery" disabled=${paints.length < 2} onClick=${() => step(1)} />
        <span class="muted small num count">${at + 1} / ${paints.length}</span>
      </div>
    </${Field}>
    ${computers.map((x, i) => html`<${Field} key=${x.name} label=${i === 0 ? 'Onboard computer' : `${t('Onboard computer')} (${x.name})`}>
      <${Select} raw value=${setvars[x.name] ?? ''} options=${[['', t('Automatic')], ...x.values.map((val) => [val.value, `${val.value} - ${val.paints.join(', ')}`])]} onChange=${(value) => pickOnboard(x.name, value)} />
    </${Field}>`)}
    ${v.missing_packs?.length > 0 && html`<${Notice} kind="warn">${t('Parts of this bus come from packs that are not installed: {packs}', { packs: v.missing_packs.join(', ') })}</${Notice}>`}
    ${noAnnounce(v) && html`<${Notice} kind="info">${t(NO_ANNOUNCE)}</${Notice}>`}
    <button type="button" class="disclose" aria-expanded=${more} onClick=${flip}>
      <${Icon} name=${more ? 'down' : 'right'} size=${18} /><span>${t('Vehicle settings & details')}</span>
    </button>
    ${more && html`<div class="stack" style="gap:12px">
      <div class="grid-2">
        <${Field} label="Fleet number">
          ${numbers.length > 0 && html`<${Select} raw value=${c.number} options=${[['', `${t('Automatic')} (${numbers[0][0]})`], ...numbers.map(([n, p]) => [n, p ? `${n} - ${p}` : n])]} onChange=${(number) => choose({ number })} />`}
          <${Input} value=${numbers.length > 0 && numbers.some(([n]) => n === c.number) ? '' : c.number} placeholder=${numbers.length > 0 ? 'Custom' : 'Automatic'} onInput=${(number) => choose({ number })} />
        </${Field}>
        <${Field} label="Number plate"><${Input} value=${c.plate} placeholder="Automatic" onInput=${(plate) => choose({ plate })} /></${Field}>
      </div>
      <${Field} label="Depot file">
        <${Select} raw value=${c.hof_manual ? c.hof : ''} options=${hofs} onChange=${(h) => choose({ hof: h, hof_manual: !!h })} />
      </${Field}>
      ${dialog ? html`<${SetvarButton} />` : others.length > 0 && html`
        <div class="stack" style="gap:8px"><b>${setvarLabel}</b><${Setvars} variables=${others} /></div>`}
      ${v.description && html`<p class="dim selectable bus-about">${v.description}</p>`}
      <div class="muted small selectable ellipsis" title=${v.file}>${v.file}</div>
    </div>`}
  </div>`;
}
