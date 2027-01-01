// What is new in the companies a player runs together with others: messages, what was done, and what waits for the player.

import { html, useEffect, useState } from '../../vendor/preact-htm.js';
import { S, set, useStore } from '../store.js';
import { t, language } from '../i18n.js';
import { call } from '../api.js';
import { Icon } from '../icons.js';
import { Button, Card, Empty } from '../ui.js';
import { NOTICES, eventKey, noteRights, noticeKey } from '../shared-company-model.js';
import { Report } from './shared-report.js';

const LOOK_MS = 5 * 60000;
const NOTE_MAX = 280;

const dayOf = (day) => new Date(day + 'T12:00:00').toLocaleDateString(language(), { day: 'numeric', month: 'short' });

/** For the count in the menu. Nobody in a company asks nothing. */
export async function lookForNotices() {
  const { open, companies } = await call('shared_company_list').catch(() => ({}));
  set({ companyNotices: open && companies.length ? await call('shared_company_notices').catch(() => S.companyNotices || []) : [] });
  return open;
}

export async function watchCompanies() {
  if (await lookForNotices()) setInterval(() => !S.poll.instances?.length && lookForNotices(), LOOK_MS);
}

/** The player looks at a company now. */
export const seen = (id) => call('shared_company_seen', { id }).then(() => set({ companyNotices: (S.companyNotices || []).filter((n) => n.company !== id) }), () => {});

export function Notices({ onOpen }) {
  const all = useStore().companyNotices || [];
  if (!all.length) return null;
  return html`<${Card} title="New for you"><div class="list" style="margin:0 -8px">${all.map((n) => html`<div class="list-item" role="button" tabindex="0" onClick=${() => onOpen(n.company)} onKeyDown=${(e) => e.key === 'Enter' && onOpen(n.company)}>
    <${Icon} name=${NOTICES[n.kind][1]} /><div class="grow" style="min-width:0"><div class="title">${t(noticeKey(n.kind), { ...n, who: n.who || t('Somebody who has left') })}</div><div class="sub ellipsis">${[n.name, n.date && dayOf(n.date)].filter(Boolean).join(' | ')}</div></div>
  </div>`)}</div></${Card}>`;
}

export function News({ told, act, role, roles }) {
  const c = told.company;
  const [text, setText] = useState('');
  const [busy, setBusy] = useState(false);
  const newest = c.notes?.[0]?.id;
  useEffect(() => void seen(told.id), [newest]);
  const name = (id) => c.members.find((m) => m.id === id)?.name || t('Somebody who has left');
  const done = (c.events || []).flatMap((e) => {
    const key = eventKey(e.what);
    return key ? [[e.date, t(key, { name: name(e.by), member: name(e.member), n: e.n, about: e.what === 'set_role' ? t(roles[e.about]) : e.about })]] : [];
  });
  const write = async (e) => {
    e.preventDefault();
    setBusy(true);
    if (await act({ do: 'write', text })) setText('');
    setBusy(false);
  };
  return html`<div class="stack">
    <${Card} title="Messages"><div class="stack">
      ${role !== 'trainee' && html`<form class="stack" onSubmit=${write}>
        <textarea class="input" rows="2" maxlength=${NOTE_MAX} value=${text} aria-label=${t('A message for everybody in the company')} placeholder=${t('A message for everybody in the company')} onInput=${(e) => setText(e.currentTarget.value)}></textarea>
        <div class="row"><div class="grow"></div><${Button} small kind="primary" icon="check" label="Send" disabled=${busy || !text.trim()} onClick=${write} /></div>
      </form>`}
      ${!c.notes?.length ? html`<${Empty} icon="users" text="No messages yet." />` : html`<div class="list" style="margin:0 -8px">${c.notes.map((n) => html`<div class="list-item" key=${n.id} style="align-items:flex-start">
        <div class="grow" style="min-width:0"><div class="sub">${name(n.by)} | ${dayOf(n.date)}</div><div class="selectable" style="overflow-wrap:anywhere">${n.text}</div></div>
        ${noteRights(role, n.by === told.me) && html`<${Button} small kind="ghost" icon="trash" title="Delete" onClick=${() => act({ do: 'erase', note: n.id })} />`}
        ${n.by !== told.me && html`<${Report} told=${told} name=${n.text} member=${n.by} />`}
      </div>`)}</div>`}
    </div></${Card}>
    <${Card} title="What was done" hint="The last 30 days">
      ${!done.length ? html`<${Empty} icon="calendar" text="Nothing yet." />` : html`<div class="list company-events">${done.map(([date, text]) => html`<div class="list-item"><span class="muted small" style="flex:none;width:64px">${dayOf(date)}</span>
        <span class="grow" style="min-width:0;overflow-wrap:anywhere">${text}</span></div>`)}</div>`}
    </${Card}>
  </div>`;
}
