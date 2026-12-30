// Companies: a name, a logo, a fleet and the lines a company runs, kept on this computer
// (`companies.json`). The company is the player's alone; members and invitations are not part of this
// page (issue #1072).

import { html, useState, useEffect, useRef } from '../../vendor/preact-htm.js';
import { S, useStore, set, toast } from '../store.js';
import { t, language } from '../i18n.js';
import { call, onPhone } from '../api.js';
import { Icon } from '../icons.js';
import { Button, Card, Field, Input, Select, Empty, Notice, PageHead, Picture, Tag, useConfirm } from '../ui.js';
import { busName, mapName, loadCompanies } from '../data.js';
import { BusPicker } from './bus-picker.js';
import { NameDialog } from './depot.js';
import {
  WEEK, hasDay, toggleDay, toTime, fromTime, daysSummary, fitLogo, coverCrop, logoUrl, numberOptions, otherNumbers, newLine,
} from '../company-model.js';

const FLEET_MAX = 200;
const LINES_MAX = 100;

const vehicleOf = (file) => S.vehicles?.find((v) => v.file.replace(/\\/g, '/').toLowerCase() === file.toLowerCase());

/** The short names of the week from Monday, in the interface's language. */
function weekNames(style = 'short') {
  const lang = language();
  // (1 January 2024 was a Monday)
  return WEEK.map((_, i) => new Date(2024, 0, 1 + i).toLocaleDateString(lang, { weekday: style }));
}

/** A picture file shrunk to a square logo of a few KB, as the base64 of a PNG. */
async function logoOf(file) {
  const bitmap = await createImageBitmap(file);
  const { sx, sy, side } = coverCrop(bitmap.width, bitmap.height);
  const b64 = fitLogo((px) => {
    const canvas = document.createElement('canvas');
    canvas.width = canvas.height = px;
    canvas.getContext('2d').drawImage(bitmap, sx, sy, side, side, 0, 0, px, px);
    return canvas.toDataURL('image/png').split(',')[1] || '';
  });
  bitmap.close?.();
  return b64;
}

function replace(c) {
  set({ companies: (S.companies || []).map((x) => (x.id === c.id ? c : x)) });
}

/** Changes the company, and shows what the file holds now (or why it was refused). */
async function save(id, patch) {
  try {
    replace(await call('company_update', { id, patch }));
    return true;
  } catch (e) {
    toast(t(e.message), 'error');
    await loadCompanies();
    return false;
  }
}

function Logo({ c }) {
  const input = useRef();
  const pick = async (e) => {
    const file = e.currentTarget.files?.[0];
    e.currentTarget.value = '';
    if (!file) return;
    try {
      const b64 = await logoOf(file);
      if (!b64) return toast(t('This picture is too detailed for a logo. Try a simpler one.'), 'error');
      replace(await call('company_logo', { id: c.id, logo: b64 }));
    } catch (err) {
      toast(t(err?.message?.includes('PNG') || err?.message?.includes('big') ? err.message : 'This file is not a picture the launcher can read.'), 'error');
    }
  };
  const clear = async () => {
    try {
      replace(await call('company_logo', { id: c.id, logo: null }));
    } catch (e) {
      toast(t(e.message), 'error');
    }
  };
  return html`<div class="company-logo-row">
    <${Picture} class="company-logo" src=${logoUrl(c.logo)} icon="building" style=${c.logo ? '' : `color:${c.color}`} />
    <div class="stack" style="gap:8px">
      <input ref=${input} type="file" accept="image/*" hidden onChange=${pick} />
      ${/* (the Android app has no file dialogs) */ !onPhone && html`<${Button} small icon="file" label="Choose a picture..." onClick=${() => input.current?.click()} />`}
      ${c.logo && html`<${Button} small icon="trash" label="Remove the picture" onClick=${clear} />`}
    </div>
  </div>`;
}

function FleetRow({ f, fleet, onChange, onRemove }) {
  const v = vehicleOf(f.bus);
  const [number, setNumber] = useState(f.number);
  const [name, setName] = useState(f.name);
  useEffect(() => (setNumber(f.number), setName(f.name)), [f.id, f.number, f.name]);
  const paints = v ? [['', v.default_paint ? `${t('Standard')} (${v.default_paint})` : t('Standard')], ...v.paints.map((p) => [p, p])] : [['', t('Standard')]];
  const offered = numberOptions(v, otherNumbers(fleet, f.id));
  return html`<div class="company-fleet-row">
    <div class="company-bus">
      <${Icon} name="bus" />
      <div style="min-width:0">
        <div class="ellipsis">${busName(f.bus)}</div>
        ${!v && html`<div class="small muted">${t('not installed')}</div>`}
      </div>
    </div>
    <${Field} label="Livery"><${Select} raw value=${f.paint} options=${paints} disabled=${!v} onChange=${(paint) => onChange({ paint })} /></${Field}>
    <${Field} label="Fleet number">${offered.length
      ? html`<${Select} raw value=${f.number} options=${[['', t('None')], ...offered, ...(f.number && !offered.some(([n]) => n === f.number) ? [[f.number, f.number]] : [])]} onChange=${(n) => onChange({ number: n })} />`
      : html`<${Input} value=${number} placeholder="None" onInput=${setNumber} onBlur=${() => number.trim() !== f.number && onChange({ number: number.trim() })} />`}</${Field}>
    <${Field} label="Name"><${Input} value=${name} placeholder="Name (e.g. my Citaro)" onInput=${setName} onBlur=${() => name.trim() !== f.name && onChange({ name: name.trim() })} /></${Field}>
    <${Button} kind="danger" icon="trash" title="Remove from the fleet" onClick=${onRemove} />
  </div>`;
}

function LineRow({ l, maps, onChange, onRemove }) {
  const days = weekNames('narrow');
  const long = weekNames('long');
  const [line, setLine] = useState(l.line);
  const [tour, setTour] = useState(l.tour);
  useEffect(() => (setLine(l.line), setTour(l.tour)), [l.id, l.line, l.tour]);
  const options = [...maps.map((m) => [m.file, m.friendly || m.name]), ...(l.map && !maps.some((m) => m.file === l.map) ? [[l.map, mapName(l.map)]] : [])];
  return html`<div class="company-line-row">
    <${Field} label="Map"><${Select} raw value=${l.map} options=${options} placeholder="Choose a map" disabled=${!!l.contract} onChange=${(map) => onChange({ map })} /></${Field}>
    <${Field} label="Line"><${Input} value=${line} placeholder="42" disabled=${!!l.contract} onInput=${setLine} onBlur=${() => line.trim() && line.trim() !== l.line && onChange({ line: line.trim() })} /></${Field}>
    <${Field} label="Tour (empty: every tour)"><${Input} value=${tour} onInput=${setTour} onBlur=${() => tour.trim() !== l.tour && onChange({ tour: tour.trim() })} /></${Field}>
    <${Field} label="Days">
      <div class="company-days" role="group">
        ${days.map((d, i) => html`<button type="button" class=${'company-day' + (hasDay(l.days, i) ? ' on' : '')} title=${long[i]} aria-pressed=${hasDay(l.days, i)} onClick=${() => onChange({ days: toggleDay(l.days, i) })}>${d}</button>`)}
      </div>
    </${Field}>
    <${Field} label="First departure"><input class="input" type="time" value=${toTime(l.start)} onChange=${(e) => { const m = fromTime(e.currentTarget.value); if (m != null) onChange({ start: m }); }} /></${Field}>
    <${Field} label="Last departure"><input class="input" type="time" value=${toTime(l.end)} onChange=${(e) => { const m = fromTime(e.currentTarget.value); if (m != null) onChange({ end: m }); }} /></${Field}>
    ${l.contract
      ? html`<${Tag} title=${t('This line comes from a contract of your career and leaves with it.')}>${t('Career contract')}</${Tag}>`
      : html`<${Button} kind="danger" icon="trash" title="Remove the line" onClick=${onRemove} />`}
  </div>`;
}

function Detail({ c }) {
  const s = useStore();
  const [name, setName] = useState(c.name);
  const [description, setDescription] = useState(c.description);
  const [adding, setAdding] = useState(false);
  const [ask, confirm] = useConfirm();
  useEffect(() => (setName(c.name), setDescription(c.description)), [c.id, c.name, c.description]);
  const names = weekNames();
  const setFleet = (fleet) => save(c.id, { fleet });
  const setLines = (lines) => save(c.id, { lines });
  const remove = async () => {
    if (!(await ask({ title: 'Delete the company', text: t('{name} is deleted from this computer, with its fleet and its lines. A copy you exported stays where you saved it.', { name: c.name }), yes: 'Delete', danger: true }))) return;
    try {
      await call('company_remove', { id: c.id });
      set({ companySel: null });
    } catch (e) {
      toast(t(e.message), 'error');
    }
    loadCompanies();
  };
  const exportIt = async () => {
    const folder = await call('pick_folder', { title: t('Choose where to save the company') }).catch(() => null);
    if (!folder) return;
    try {
      const file = await call('company_export', { id: c.id, folder });
      toast(t('Saved as {file}', { file }), 'ok');
    } catch (e) {
      toast(t(e.message), 'error');
    }
  };
  const addBus = ({ bus, paint }) => {
    const v = vehicleOf(bus);
    return setFleet([...c.fleet, { id: '', bus, paint: paint || '', number: '', name: v?.name || busName(bus) }]);
  };
  const patchFleet = (id, patch) => setFleet(c.fleet.map((f) => (f.id === id ? { ...f, ...patch } : f)));
  const patchLine = (id, patch) => setLines(c.lines.map((l) => (l.id === id ? { ...l, ...patch } : l)));
  return html`<div class="company-detail stack">
    <${Card} title="Company">
      <div class="stack">
        <${Logo} c=${c} />
        <div class="grid-2">
          <${Field} label="Name"><${Input} value=${name} maxlength="48" onInput=${setName} onBlur=${() => name.trim() && name.trim() !== c.name ? save(c.id, { name: name.trim() }) : setName(c.name)} /></${Field}>
          <${Field} label="Colour"><input class="input company-colour" type="color" value=${c.color} onChange=${(e) => save(c.id, { color: e.currentTarget.value })} /></${Field}>
        </div>
        <${Field} label="Description">
          <textarea class="input" rows="3" maxlength="280" value=${description} onInput=${(e) => setDescription(e.currentTarget.value)} onBlur=${() => description.trim() !== c.description && save(c.id, { description: description.trim() })}></textarea>
        </${Field}>
      </div>
    </${Card}>
    <${Card} title="Fleet" hint=${`${c.fleet.length} / ${FLEET_MAX}`} actions=${html`<${Button} small kind="primary" icon="plus" label="Add a bus" disabled=${!s.vehicles?.length || c.fleet.length >= FLEET_MAX} onClick=${() => setAdding(true)} />`}>
      ${!c.fleet.length
        ? html`<${Empty} icon="bus" text="The buses of the company show up here. Each can have its own livery and fleet number." />`
        : html`<div class="stack">${c.fleet.map((f) => html`<${FleetRow} key=${f.id} f=${f} fleet=${c.fleet} onChange=${(p) => patchFleet(f.id, p)} onRemove=${() => setFleet(c.fleet.filter((x) => x.id !== f.id))} />`)}</div>`}
    </${Card}>
    <${Card} title="Lines" hint=${`${c.lines.length} / ${LINES_MAX}`} actions=${html`<${Button} small kind="primary" icon="plus" label="Add a line" disabled=${c.lines.length >= LINES_MAX} onClick=${() => setLines([...c.lines, { ...newLine(s.choice?.map || s.maps?.[0]?.file || ''), line: String(c.lines.length + 1) }])} />`}>
      ${!c.lines.length
        ? html`<${Empty} icon="route" text="The lines the company runs, and the days and hours it runs them." />`
        : html`<div class="stack">${c.lines.map((l) => html`<${LineRow} key=${l.id} l=${l} maps=${s.maps || []} onChange=${(p) => patchLine(l.id, p)} onRemove=${() => setLines(c.lines.filter((x) => x.id !== l.id))} />`)}</div>
          <div class="muted small" style="margin-top:10px">${c.lines.map((l) => `${l.line} (${daysSummary(l.days, names)} ${toTime(l.start)}-${toTime(l.end)})`).join(' · ')}</div>`}
    </${Card}>
    <div class="row wrap">
      ${!onPhone && html`<${Button} icon="download" label="Export the company..." onClick=${exportIt} />`}
      <div class="grow"></div>
      <${Button} kind="danger" icon="trash" label="Delete the company" onClick=${remove} />
    </div>
    ${adding && html`<${BusPicker} title="Add a bus to the fleet" yes="Add to the fleet" onTake=${addBus} onClose=${() => setAdding(false)} />`}
    ${confirm}
  </div>`;
}

export function CompaniesPage() {
  const s = useStore();
  const [naming, setNaming] = useState(false);
  useEffect(() => {
    loadCompanies();
  }, []);
  const all = s.companies || [];
  const c = all.find((x) => x.id === s.companySel) || all[0];
  const create = async (name) => {
    try {
      const id = await call('company_create', { name });
      await loadCompanies();
      set({ companySel: id });
      setNaming(false);
    } catch (e) {
      toast(t(e.message), 'error');
    }
  };
  const importIt = async () => {
    const path = await call('pick_file', { title: t('Choose a company file') }).catch(() => null);
    if (!path) return;
    try {
      const id = await call('company_import', { path });
      await loadCompanies();
      set({ companySel: id });
      toast(t('Company imported.'), 'ok');
    } catch (e) {
      toast(t(e.message), 'error');
    }
  };
  return html`
    <${PageHead} title="Companies" text="Companies are saved on this computer. Your career can run one of them."
      actions=${html`${!onPhone && html`<${Button} icon="folder" label="Import..." onClick=${importIt} />`}<${Button} kind="primary" icon="plus" label="New company" onClick=${() => setNaming(true)} />`} />
    ${s.errors.companies && html`<${Notice} kind="danger">${s.errors.companies}</${Notice}>`}
    ${!all.length
      ? html`<${Card}><${Empty} icon="building" text="Your companies show up here once created." /></${Card}>`
      : html`<div class="company">
          <${Card} body=${false} class="company-list">
            ${all.map((x) => html`<div class=${'list-item' + (x.id === c?.id ? ' on' : '')} onClick=${() => set({ companySel: x.id })}>
              <${Picture} class="company-thumb" src=${logoUrl(x.logo)} icon="building" style=${x.logo ? '' : `color:${x.color}`} />
              <div class="grow" style="min-width:0">
                <div class="title ellipsis">${x.name}</div>
                <div class="sub ellipsis">${t('{buses} buses, {lines} lines', { buses: x.fleet.length, lines: x.lines.length })}</div>
              </div>
            </div>`)}
          </${Card}>
          ${c && html`<${Detail} key=${c.id} c=${c} />`}
        </div>`}
    ${naming && html`<${NameDialog} title="New company" label="Company name" placeholder="Grand Paris Bus" onSave=${create} onClose=${() => setNaming(false)} />`}
  `;
}
