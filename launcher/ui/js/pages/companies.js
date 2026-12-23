// Companies: a name, a logo, a fleet and the lines a company runs, kept on this computer
// (`companies.json`). The company is the player's alone; members and invitations are not part of this
// page (issue #1072).

import { html, useState, useEffect, useRef } from '../../vendor/preact-htm.js';
import { S, useStore, set, toast } from '../store.js';
import { t, language } from '../i18n.js';
import { call } from '../api.js';
import { Icon } from '../icons.js';
import { Button, Card, Dialog, Field, Input, Select, Empty, Notice, PageHead, Picture, Tag, useConfirm } from '../ui.js';
import { busName, mapName, loadCompanies } from '../data.js';
import { BusPicker } from './bus-picker.js';
import { NameDialog } from './depot.js';
import {
  WEEK, hasDay, toggleDay, toTime, fromTime, daysSummary, fitLogo, coverCrop, logoUrl, numberOptions, otherNumbers, newLine,
  isOwn, hostingLabel, joinLine, joinDone, memberName, people, shiftText, stayed, visitsByKey, myPart,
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
    <${Picture} class="company-logo" src=${logoUrl(c.logo)} icon="users" style=${c.logo ? '' : `color:${c.color}`} />
    <div class="stack" style="gap:8px">
      <input ref=${input} type="file" accept="image/*" hidden onChange=${pick} />
      <${Button} small icon="file" label="Choose a picture..." onClick=${() => input.current?.click()} />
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
    <${Field} label="Map"><${Select} raw value=${l.map} options=${options} placeholder="Choose a map" onChange=${(map) => onChange({ map })} /></${Field}>
    <${Field} label="Line"><${Input} value=${line} placeholder="42" onInput=${setLine} onBlur=${() => line.trim() && line.trim() !== l.line && onChange({ line: line.trim() })} /></${Field}>
    <${Field} label="Tour (empty: every tour)"><${Input} value=${tour} onInput=${setTour} onBlur=${() => tour.trim() !== l.tour && onChange({ tour: tour.trim() })} /></${Field}>
    <${Field} label="Days">
      <div class="company-days" role="group">
        ${days.map((d, i) => html`<button type="button" class=${'company-day' + (hasDay(l.days, i) ? ' on' : '')} title=${long[i]} aria-pressed=${hasDay(l.days, i)} onClick=${() => onChange({ days: toggleDay(l.days, i) })}>${d}</button>`)}
      </div>
    </${Field}>
    <${Field} label="First departure"><input class="input" type="time" value=${toTime(l.start)} onChange=${(e) => { const m = fromTime(e.currentTarget.value); if (m != null) onChange({ start: m }); }} /></${Field}>
    <${Field} label="Last departure"><input class="input" type="time" value=${toTime(l.end)} onChange=${(e) => { const m = fromTime(e.currentTarget.value); if (m != null) onChange({ end: m }); }} /></${Field}>
    <${Button} kind="danger" icon="trash" title="Remove the line" onClick=${onRemove} />
  </div>`;
}

/** Text to the clipboard (a text field's selection where the page may not write to it). */
async function copy(text) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const box = document.createElement('textarea');
    box.value = text;
    document.body.appendChild(box);
    box.select();
    document.execCommand('copy');
    box.remove();
  }
  toast(t('Copied.'), 'ok');
}

const hostingOf = (s, id) => (s.companyHosting || []).find((h) => h.id === id);

/** The invitation of a company of this player: its code, who may come in, opening it and who
 * waits at the door. */
function Invitation({ c }) {
  const s = useStore();
  const [code, setCode] = useState('');
  const [busy, setBusy] = useState(false);
  const [ask, confirm] = useConfirm();
  const h = hostingOf(s, c.id);
  const state = hostingLabel(h);
  // (a company that was never opened has no code yet: asking would make it)
  useEffect(() => {
    setCode('');
    if (c.owner) call('company_invite', { id: c.id }).then(setCode).catch(() => {});
  }, [c.id, c.owner]);
  const run = async (fn) => {
    setBusy(true);
    try {
      await fn();
    } catch (e) {
      toast(t(e.message), 'error');
    }
    setBusy(false);
    await Promise.all([loadCompanies(), loadHosting()]);
  };
  const toggle = () => run(() => (h ? call('company_close', { id: c.id }) : call('company_open', { id: c.id })));
  const newCode = async () => {
    if (!(await ask({ title: 'Another invitation code', text: 'The code you gave out stops working. People already in the company stay in it.', yes: 'Make another code' }))) return;
    run(async () => setCode(await call('company_invite_new', { id: c.id })));
  };
  const decide = (w, accept) => run(() => call('company_decide', { id: c.id, ticket: w.ticket, accept }));
  const mode = c.invite_mode || 'approve';
  return html`<${Card} title="Invitation" actions=${html`<${Button} small kind=${h ? '' : 'primary'} icon=${h ? 'stop' : 'play'} label=${h ? 'Close the company' : 'Open the company'} disabled=${busy} onClick=${toggle} />`}>
    <div class="stack">
      <div class="row wrap">
        <${Tag} kind=${state.kind}>${t(state.text)}</${Tag}>
        ${state.reason && html`<span class="muted small">${t(state.reason)}</span>`}
      </div>
      <${Field} label="Invitation code" help="Give this code to the people who should join. It works while the company is open on this computer.">
        <div class="row">
          <div class="grow"><input class="input company-code" readonly value=${code || t('Open the company to get the code')} onFocus=${(e) => e.currentTarget.select()} /></div>
          <${Button} icon="copy" title="Copy the code" disabled=${!code} onClick=${() => copy(code)} />
          <${Button} icon="refresh" title="Another invitation code" disabled=${!code || busy} onClick=${newCode} />
        </div>
      </${Field}>
      <${Field} label="Who gets in">
        <${Select} raw value=${mode} options=${[['approve', t('Each person waits for my answer')], ['open', t('Anyone with the code gets in')]]} onChange=${(invite_mode) => save(c.id, { invite_mode })} />
      </${Field}>
      ${h?.waiting?.length > 0 && html`<div class="stack company-waiting">
        <b>${t('Waiting at the door')}</b>
        ${h.waiting.map((w) => html`<div class="row company-person">
          <${Icon} name="person" />
          <div class="grow" style="min-width:0"><div class="ellipsis">${w.name}</div><div class="muted small">${w.who}</div></div>
          <${Button} small kind="primary" icon="check" label="Let in" disabled=${busy} onClick=${() => decide(w, true)} />
          <${Button} small icon="x" label="Turn down" disabled=${busy} onClick=${() => decide(w, false)} />
        </div>`)}
      </div>`}
    </div>
    ${confirm}
  </${Card}>`;
}

/** The people of a company; the owner of it can take one out. */
function Members({ c }) {
  const [ask, confirm] = useConfirm();
  const own = isOwn(c);
  const list = people(c);
  const [seen, setSeen] = useState({});
  // (what this computer's sessions saw of each member: only the owner has it)
  useEffect(() => {
    if (own) call('company_history', { id: c.id }).then((v) => setSeen(visitsByKey(v))).catch(() => {});
  }, [c.id, c.revision]);
  const days = weekNames('narrow');
  const long = weekNames('long');
  const shift = async (m, patch) => {
    const a = m.assignment || {};
    const next = { days: a.days || 0, start: a.start || 0, end: a.end || 0, ...patch };
    // (the first day turned on brings a working day's hours)
    if (!a.days && next.days && !next.end) Object.assign(next, { start: 360, end: 840 });
    try {
      await call('company_shift', { id: c.id, key: m.key, ...next });
    } catch (e) {
      toast(t(e.message), 'error');
    }
    loadCompanies();
  };
  const assign = async (m, patch) => {
    const given = { line: m.assignment?.line || '', bus: m.assignment?.bus || '', ...patch };
    try {
      await call('company_assign', { id: c.id, key: m.key, ...given });
    } catch (e) {
      toast(t(e.message), 'error');
    }
    loadCompanies();
  };
  const remove = async (m) => {
    if (!(await ask({ title: 'Take out of the company', text: t('{name} leaves the company. They can ask in again with the code.', { name: m.name }), yes: 'Take out', danger: true }))) return;
    try {
      await call('company_member_remove', { id: c.id, key: m.key });
    } catch (e) {
      toast(t(e.message), 'error');
    }
    loadCompanies();
  };
  const clearHistory = async () => {
    if (!(await ask({
      title: 'Clear visit history',
      text: t('Clear all recorded visits for this company? This cannot be undone.'),
      yes: 'Clear visit history',
      danger: true,
    }))) return;
    try {
      await call('company_history_clear', { id: c.id });
      setSeen({});
      toast(t('Visit history cleared.'), 'ok');
    } catch (e) {
      toast(t(e.message), 'error');
    }
  };
  return html`<${Card} title="Members" hint=${String(list.length)} actions=${own && Object.keys(seen).length > 0 && html`<${Button} small kind="danger" icon="trash" title="Clear visit history" onClick=${clearHistory} />`}>
    <div class="stack">
      ${list.map((m) => html`<div class="row company-person">
        <${Icon} name=${m.owner ? 'badge' : 'person'} />
        <div class="grow" style="min-width:0"><div class="ellipsis">${m.owner ? t('The owner') : m.name}</div>${!m.owner && html`<div class="muted small">${m.id}</div>`}${own && !m.owner && seen[m.key] && html`<div class="muted small">${t('{sessions} sessions, {time} here, last {date}', { sessions: seen[m.key].sessions, time: stayed(seen[m.key].seconds), date: new Date(seen[m.key].last * 1000).toLocaleDateString() })}</div>`}</div>
        ${own && !m.owner && html`<${Button} small kind="danger" icon="trash" title="Take out of the company" onClick=${() => remove(m)} />`}
        ${own && !m.owner && (c.lines.length > 0 || c.fleet.length > 0) && html`<div class="company-given">
          <${Select} raw value=${m.assignment?.line || ''} title="Line given"
            options=${[['', t('Any line')], ...c.lines.map((l) => [l.id, `${l.line}${l.tour ? ` / ${l.tour}` : ''} - ${mapName(l.map)}`])]}
            onChange=${(line) => assign(m, { line })} />
          <${Select} raw value=${m.assignment?.bus || ''} title="Bus given"
            options=${[['', t('Any bus')], ...c.fleet.map((f) => [f.id, `${f.number ? `#${f.number} ` : ''}${f.name || busName(f.bus)}`])]}
            onChange=${(bus) => assign(m, { bus })} />
          <div class="company-shift">
            <span class="muted small">${t('Shift')}</span>
            <div class="company-days" role="group">
              ${days.map((d, i) => html`<button type="button" class=${'company-day' + (hasDay(m.assignment?.days || 0, i) ? ' on' : '')} title=${long[i]} aria-pressed=${hasDay(m.assignment?.days || 0, i)} onClick=${() => shift(m, { days: toggleDay(m.assignment?.days || 0, i) })}>${d}</button>`)}
            </div>
            ${(m.assignment?.days || 0) > 0 && html`<input class="input" type="time" value=${toTime(m.assignment.start)} onChange=${(e) => { const v = fromTime(e.currentTarget.value); if (v != null) shift(m, { start: v }); }} />
              <input class="input" type="time" value=${toTime(m.assignment.end)} onChange=${(e) => { const v = fromTime(e.currentTarget.value); if (v != null) shift(m, { end: v }); }} />`}
          </div>
        </div>`}
      </div>`)}
      ${list.length === 1 && html`<div class="muted small">${t('Nobody has joined yet.')}</div>`}
    </div>
    ${confirm}
  </${Card}>`;
}

/** A company of somebody else's that this player is in: to be read, not changed. */
function MemberView({ c }) {
  const s = useStore();
  const [ask, confirm] = useConfirm();
  const leave = async () => {
    if (!(await ask({ title: 'Leave the company', text: t('{name} is taken off this computer. You can ask in again with the invitation code.', { name: c.name }), yes: 'Leave', danger: true }))) return;
    try {
      await call('company_remove', { id: c.id });
      set({ companySel: null });
    } catch (e) {
      toast(t(e.message), 'error');
    }
    loadCompanies();
  };
  const names = weekNames();
  const mine = myPart(c);
  const [updating, setUpdating] = useState(false);
  // (the owner's newer copy, asked for again with the code this player came in with)
  const refresh = async () => {
    setUpdating(true);
    try {
      const job = await call('company_member_refresh', { id: c.id });
      for (let i = 0; i < 40; i++) {
        await new Promise((r) => setTimeout(r, 1500));
        const st = await call('company_join_status', { job });
        if (st.phase === 'joined') {
          await loadCompanies();
          toast(t('The company is up to date.'), 'ok');
          break;
        }
        if (st.phase === 'waiting' || st.phase === 'denied') {
          call('company_join_cancel', { job }).catch(() => {});
          toast(t('The owner has to let you in again: you may have been taken out.'), 'error');
          break;
        }
        if (st.phase === 'failed') {
          toast(t(st.message), 'error');
          break;
        }
      }
    } catch (e) {
      toast(t(e.message), 'error');
    }
    setUpdating(false);
  };
  return html`<div class="company-detail stack">
    <${Card} title=${c.name} actions=${html`<${Button} small icon="refresh" label="Update from the owner" disabled=${updating} onClick=${refresh} />`}>
      <div class="stack">
        <div class="company-logo-row">
          <${Picture} class="company-logo" src=${logoUrl(c.logo)} icon="users" style=${c.logo ? '' : `color:${c.color}`} />
          <div class="stack" style="gap:6px">
            <${Tag} kind="ok">${t('You are a member')}</${Tag}>
            <div class="muted small">${t('You joined as {name}.', { name: c.membership.name })}</div>
          </div>
        </div>
        ${c.description && html`<p class="dim">${c.description}</p>`}
        ${(mine.line || mine.bus || mine.shift) && html`<div class="stack" style="gap:4px">
          <b>${t('Your part')}</b>
          ${mine.line && html`<div class="small">${t('Line')}: ${mine.line.line}${mine.line.tour ? ` / ${mine.line.tour}` : ''} - ${mapName(mine.line.map)}</div>`}
          ${mine.bus && html`<div class="small">${t('Bus')}: ${mine.bus.name || busName(mine.bus.bus)}${mine.bus.number ? ` #${mine.bus.number}` : ''}</div>`}
          ${mine.shift && html`<div class="small">${t('Shift')}: ${shiftText(mine.shift, names)}</div>`}
        </div>`}
        <${Notice}>${t('This company is its owner’s: only the owner changes it. To get the owner’s latest changes, ask in again with the invitation code.')}</${Notice}>
      </div>
    </${Card}>
    <${Members} c=${c} />
    <${Card} title="Fleet" hint=${String(c.fleet.length)}>
      ${!c.fleet.length ? html`<${Empty} icon="bus" text="The company has no buses yet." />` : html`<div class="stack">${c.fleet.map((f) => html`<div class="row company-person">
        <${Icon} name="bus" />
        <div class="grow" style="min-width:0"><div class="ellipsis">${f.name || busName(f.bus)}</div><div class="muted small ellipsis">${[busName(f.bus), f.paint, f.number && `#${f.number}`].filter(Boolean).join(' - ')}${vehicleOf(f.bus) ? '' : ` - ${t('not installed')}`}</div></div>
      </div>`)}</div>`}
    </${Card}>
    <${Card} title="Lines" hint=${String(c.lines.length)}>
      ${!c.lines.length ? html`<${Empty} icon="route" text="The company has no lines yet." />` : html`<div class="stack">${c.lines.map((l) => html`<div class="row company-person">
        <span class="line-badge">${l.line}</span>
        <div class="grow" style="min-width:0"><div class="ellipsis">${mapName(l.map)}${l.tour ? ` / ${l.tour}` : ''}</div><div class="muted small">${daysSummary(l.days, names)} ${toTime(l.start)}-${toTime(l.end)}</div></div>
      </div>`)}</div>`}
    </${Card}>
    <div class="row wrap"><div class="grow"></div><${Button} kind="danger" icon="trash" label="Leave the company" onClick=${leave} /></div>
    ${confirm}
  </div>`;
}

/** Asking a company in with its invitation code: the code and the name to go by, then what the
 * company says. */
function JoinDialog({ onClose }) {
  const s = useStore();
  const [code, setCode] = useState('');
  const [name, setName] = useState(memberName(s.config?.profile));
  const [job, setJob] = useState(null);
  const [state, setState] = useState(null);
  const [error, setError] = useState('');
  const finished = useRef(false);
  useEffect(() => {
    if (!job) return undefined;
    let alive = true;
    const tick = async () => {
      try {
        const st = await call('company_join_status', { job });
        if (!alive) return;
        setState(st);
        if (joinDone(st)) {
          if (st.phase === 'joined' && !finished.current) {
            finished.current = true;
            await loadCompanies();
            set({ companySel: st.id });
            toast(t('You joined {company}.', { company: st.company }), 'ok');
          }
          return;
        }
      } catch (e) {
        if (alive) setState({ phase: 'failed', message: e.message });
        return;
      }
      if (alive) timer = setTimeout(tick, 1500);
    };
    let timer = setTimeout(tick, 400);
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [job]);
  const start = async () => {
    setError('');
    setState({ phase: 'finding' });
    try {
      setJob(await call('company_join_start', { code: code.trim(), name: name.trim() }));
    } catch (e) {
      setState(null);
      setError(t(e.message));
    }
  };
  const close = () => {
    if (job && !joinDone(state)) call('company_join_cancel', { job }).catch(() => {});
    onClose();
  };
  const line = joinLine(state);
  const working = state && !joinDone(state);
  const text = line.raw ? t(line.text) : t(line.text, line.vars);
  return html`<${Dialog} title="Join a company" onClose=${close} footer=${html`
      <${Button} label=${state?.phase === 'joined' ? 'Close' : 'Cancel'} onClick=${close} />
      ${state?.phase !== 'joined' && html`<${Button} kind="primary" icon="check" label=${state?.phase === 'denied' || state?.phase === 'failed' ? 'Try again' : 'Ask to join'} disabled=${working || !code.trim() || !name.trim()} onClick=${() => { setJob(null); finished.current = false; start(); }} />`}`}>
    <div class="stack">
      <${Field} label="Invitation code" help="The owner gives it to you. The company must be open on the owner's computer.">
        <${Input} value=${code} placeholder="EMP-XXXX-XXXX-XXXX-XXXX" autofocus onInput=${setCode} onKeyDown=${(e) => e.key === 'Enter' && code.trim() && name.trim() && !working && start()} />
      </${Field}>
      <${Field} label="Your name in the company" help="What the owner sees when you ask in.">
        <${Input} value=${name} maxlength="32" onInput=${setName} />
      </${Field}>
      ${error && html`<${Notice} kind="danger">${error}</${Notice}>`}
      ${state && html`<${Notice} kind=${state.phase === 'joined' ? 'ok' : state.phase === 'failed' || state.phase === 'denied' ? 'danger' : ''} icon=${working ? 'clock' : state.phase === 'joined' ? 'check' : 'alert'}>${text}</${Notice}>`}
    </div>
  </${Dialog}>`;
}

async function loadHosting() {
  try {
    set({ companyHosting: await call('company_hosting') });
  } catch {
    // (a launcher that cannot say keeps what it knew)
  }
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
        <${Field} label="Description" help="Shown to the people you invite once companies can be shared.">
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
    <${Invitation} c=${c} />
    <${Members} c=${c} />
    <div class="row wrap">
      <${Button} icon="download" label="Export the company..." onClick=${exportIt} />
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
  const [joining, setJoining] = useState(false);
  useEffect(() => {
    loadCompanies();
    loadHosting();
    // (who waits at an open company's door, and whether it is reachable)
    const timer = setInterval(loadHosting, 3000);
    return () => clearInterval(timer);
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
    <${PageHead} title="Companies" text="Your own bus companies: a name, a logo, a fleet and the lines it runs. Saved on this computer."
      actions=${html`<${Button} icon="folder" label="Import..." onClick=${importIt} /><${Button} icon="users" label="Join a company" onClick=${() => setJoining(true)} /><${Button} kind="primary" icon="plus" label="New company" onClick=${() => setNaming(true)} />`} />
    ${s.errors.companies && html`<${Notice} kind="danger">${s.errors.companies}</${Notice}>`}
    ${!all.length
      ? html`<${Card}><${Empty} icon="users" text="Your companies show up here once created." /></${Card}>`
      : html`<div class="company">
          <${Card} body=${false} class="company-list">
            ${all.map((x) => html`<div class=${'list-item' + (x.id === c?.id ? ' on' : '')} onClick=${() => set({ companySel: x.id })}>
              <${Picture} class="company-thumb" src=${logoUrl(x.logo)} icon="users" style=${x.logo ? '' : `color:${x.color}`} />
              <div class="grow" style="min-width:0">
                <div class="title ellipsis">${x.name}${hostingOf(s, x.id)?.waiting?.length > 0 && html` <span class="count-dot" title=${t('Waiting at the door')}>${hostingOf(s, x.id).waiting.length}</span>`}</div>
                <div class="sub ellipsis">${[isOwn(x) ? (hostingOf(s, x.id)?.phase === 'online' ? t('Open') : '') : t('Member'), t('{buses} buses, {lines} lines', { buses: x.fleet.length, lines: x.lines.length })].filter(Boolean).join(' - ')}</div>
              </div>
            </div>`)}
          </${Card}>
          ${c && (isOwn(c) ? html`<${Detail} key=${c.id} c=${c} />` : html`<${MemberView} key=${c.id} c=${c} />`)}
        </div>`}
    ${joining && html`<${JoinDialog} onClose=${() => setJoining(false)} />`}
    ${naming && html`<${NameDialog} title="New company" label="Company name" placeholder="Grand Paris Bus" onSave=${create} onClose=${() => setNaming(false)} />`}
  `;
}
