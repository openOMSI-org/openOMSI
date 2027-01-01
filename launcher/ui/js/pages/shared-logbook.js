// What a company's drivers and workshop wrote about a bus, and where a bus that is missing here is found.

import { html, useState } from '../../vendor/preact-htm.js';
import { toast } from '../store.js';
import { t, language } from '../i18n.js';
import { call } from '../api.js';
import { Button, Dialog, Empty } from '../ui.js';
import { folderOf, roleMay } from '../shared-company-model.js';
import { Report } from './shared-report.js';

const NOTE_MAX = 200;
const dayOf = (day) => new Date(day + 'T12:00:00').toLocaleDateString(language(), { day: 'numeric', month: 'short' });
const notesOf = (told, bus) => told.company.records?.[bus]?.notes || [];
const writer = (told, id) => told.company.members.find((m) => m.id === id)?.name || t('Somebody who has left');

/** The newest note, for whoever takes the bus. */
export const LastNote = ({ told, bus }) => {
  const [n] = notesOf(told, bus);
  return n ? html`<p class="small" style="overflow-wrap:anywhere"><b>${t('Logbook')}</b> | ${writer(told, n.by)}, ${dayOf(n.date)}: ${n.text}</p>` : null;
};

export function Logbook({ told, act, bus, name }) {
  const [open, setOpen] = useState(false);
  const [text, setText] = useState('');
  const [busy, setBusy] = useState(false);
  const notes = notesOf(told, bus);
  const role = told.company.members.find((m) => m.id === told.me)?.role;
  const write = async (e) => {
    e.preventDefault();
    setBusy(true);
    if (await act({ do: 'write_on_bus', bus, text })) setText('');
    setBusy(false);
  };
  return html`<${Button} small icon="file" title="Logbook" onClick=${() => setOpen(true)}>${notes.length || ''}</${Button}>
    ${open && html`<${Dialog} title=${`${t('Logbook')} | ${name}`} onClose=${() => setOpen(false)}><div class="stack">
      ${role !== 'trainee' && html`<form class="stack" onSubmit=${write}>
        <textarea class="input" rows="2" maxlength=${NOTE_MAX} value=${text} aria-label=${t('What the next driver should know')} placeholder=${t('What the next driver should know')} onInput=${(e) => setText(e.currentTarget.value)}></textarea>
        <div class="row"><div class="grow"></div><${Button} small kind="primary" icon="check" label="Write it down" disabled=${busy || !text.trim()} onClick=${write} /></div>
      </form>`}
      ${!notes.length ? html`<${Empty} icon="file" text="Nothing written about this bus yet." />` : html`<div class="list" style="margin:0 -8px">${notes.map((n) => html`<div class="list-item" key=${n.id} style="align-items:flex-start">
        <div class="grow" style="min-width:0"><div class="sub">${writer(told, n.by)} | ${dayOf(n.date)}</div><div class="selectable" style="overflow-wrap:anywhere">${n.text}</div></div>
        ${(n.by === told.me || roleMay(role, 'service')) && html`<${Button} small kind="ghost" icon="trash" title="Delete" onClick=${() => act({ do: 'erase_on_bus', bus, note: n.id })} />`}
        ${n.by !== told.me && html`<${Report} told=${told} name=${n.text} member=${n.by} />`}
      </div>`)}</div>`}
    </div></${Dialog}>`}`;
}

/** Buses of the company that are not installed here: who made them, and their author's page. */
export function Missing({ buses }) {
  const [leaving, setLeaving] = useState(null);
  const models = [...new Map(buses.map((b) => [b.model.bus.toLowerCase(), b.model])).values()];
  if (!models.length) return null;
  const go = () => (setLeaving(null), call('open_url', { url: leaving }).catch((e) => toast(t(e.message), 'error')));
  return html`<div class="muted small">${t('Buses of the company you have not installed: {names}', { names: '' })}
    ${models.map((m) => html`<div class="row wrap" key=${m.bus}><span>${m.name} | ${m.maker ? t('by {author}', { author: m.maker }) : `${t('Folder')}: ${folderOf(m.bus)}`}</span>
      ${m.link && html`<${Button} small kind="ghost" icon="external" label="Open website" onClick=${() => setLeaving(m.link)} />`}</div>`)}
    ${leaving && html`<${Dialog} title="Open the website?" onClose=${() => setLeaving(null)} footer=${html`
        <${Button} label="Cancel" onClick=${() => setLeaving(null)} /><${Button} kind="primary" icon="external" label="Open website" onClick=${go} />`}>
      <p class="dim">${t('Opens {site} in your browser. The website is not part of openOMSI.', { site: leaving.split('/')[2] })}</p>
    </${Dialog}>`}
  </div>`;
}
