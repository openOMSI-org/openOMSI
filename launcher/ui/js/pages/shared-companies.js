// The companies a player runs together with others (`services/companies`,
// `crates/omsi-shared-company`): who is in them, who may do what, and the player's own devices.

import { html, useEffect, useState } from '../../vendor/preact-htm.js';
import { S, toast, useStore } from '../store.js';
import { t } from '../i18n.js';
import { call, onPhone } from '../api.js';
import { Icon } from '../icons.js';
import { Button, Card, Dialog, Empty, Field, Input, Notice, Select, Spinner, Tabs, Tag, Toggle, useConfirm } from '../ui.js';
import { mapName } from '../data.js';
import { cash, countIn, currencyNames } from './career.js';
import { OfficePage, TABS } from './career-office.js';
import { Board } from './shared-board.js';
import { News, Notices, seen } from './shared-news.js';
import { Report } from './shared-report.js';
import { Logbook } from './shared-logbook.js';
import { Profile } from './shared-profile.js';
import { Results } from './shared-results.js';
import { roleChoices, newCode, officeOpen, orderOf, roleMay, outWith } from '../shared-company-model.js';

const ROLES = { director: 'Director', dispatcher: 'Planner', workshop: 'Mechanic', driver: 'Driver', trainee: 'Trainee' };
const EVERY_MS = 15000;
const failed = (e) => toast(t(e.message), 'error');
const copy = (text) => navigator.clipboard.writeText(text).then(() => toast(t('Copied'), 'ok'), failed);

/** A few fields to fill in; `onSave` closes the dialog by succeeding. */
function Ask({ title, note, fields, yes, onSave, onClose }) {
  const [values, setValues] = useState(Object.fromEntries(fields.map((f) => [f.id, f.value || ''])));
  const [busy, setBusy] = useState(false);
  const ready = !busy && fields.every((f) => values[f.id].trim());
  const save = async (e) => {
    e?.preventDefault();
    if (!ready) return;
    setBusy(true);
    try {
      await onSave(values);
      onClose();
    } catch (err) {
      failed(err);
      setBusy(false);
    }
  };
  return html`<${Dialog} title=${title} onClose=${onClose} footer=${html`
      <${Button} label="Cancel" onClick=${onClose} />
      <${Button} kind="primary" icon="check" label=${yes} disabled=${!ready} onClick=${save} />`}>
    <form class="stack" onSubmit=${save}>
      ${note && html`<p class="dim">${t(note)}</p>`}
      ${fields.map((f, i) => html`<${Field} label=${f.label}>${f.options ? html`<${Select} raw value=${values[f.id]} options=${f.options} onChange=${(v) => setValues((old) => ({ ...old, [f.id]: v }))} />` : html`<${Input} value=${values[f.id]} maxlength=${f.max} autofocus=${i === 0} onInput=${(v) => setValues((old) => ({ ...old, [f.id]: v }))} />`}</${Field}>`)}
      <button type="submit" hidden></button>
    </form>
  </${Dialog}>`;
}

function Person({ p, told, children }) {
  return html`<div class="list-item" style="flex-wrap:wrap">
    <span class="avatar">${(p.name[0] || '?').toUpperCase()}</span>
    <div class="grow" style="min-width:80px">
      <div class="title ellipsis">${p.name} ${told.steam?.includes(p.id) && html`<span class="muted" title="Steam"><${Icon} name="steam" size=${14} /></span>`}</div>
    </div>
    ${children}
    ${p.id !== told.me && html`<${Report} told=${told} name=${p.name} member=${p.id} />`}
  </div>`;
}

/** Once a week somebody brings the lines of a map and buses to buy. */
function OpenOffice({ told, onTold }) {
  const s = useStore();
  const c = told.company;
  const [map, setMap] = useState('');
  const [busy, setBusy] = useState(false);
  const maps = (s.maps || []).map((m) => m.file);
  const usual = c.firm.contracts[0]?.map || c.lines[0]?.map || s.choice?.map;
  const file = map || maps.find((m) => mapName(m) === mapName(usual)) || maps[0] || '';
  const open = async () => {
    setBusy(true);
    await call('shared_company_open_week', { id: told.id, map: file }).then(onTold, failed);
    setBusy(false);
  };
  return html`<${Card} title="Open the office for this week" hint="The town offers the lines of this map, and dealers offer buses you have."><div class="row wrap">
    <div class="grow" style="min-width:200px"><${Select} raw value=${file} options=${maps.map((m) => [m, mapName(m)])} onChange=${setMap} aria=${t('Map')} /></div>
    ${busy && html`<${Spinner} />`}
    <${Button} kind="primary" icon="check" label="Open the office" disabled=${busy || !file} onClick=${open} />
  </div></${Card}>`;
}

function Detail({ told, act, onTold }) {
  const [tab, setTab] = useState('board');
  const c = told.company;
  const role = c.members.find((m) => m.id === told.me)?.role;
  const desk = { shared: true, record: (bus) => c.records?.[bus] || {}, out: (bus) => c.members.find((m) => m.id === outWith(c.board, bus)?.member)?.name, may: (op) => roleMay(role, op), log: (b) => html`<${Logbook} told=${told} act=${act} bus=${b.id} name=${b.model.name} />`, act: (op, args) => act(orderOf(op, args)) };
  countIn(told.prices);
  const view = { prices: told.prices, career: { firm: c.firm, money: c.money, ledger: c.ledger, date: told.today, map: '', chapter: 6 } };
  return html`<div class="stack career shared-office">
    <${Profile} told=${told} act=${act} role=${role}><span class="muted">${t('Money')}</span><b class="num">${cash(c.money)}</b></${Profile}>
    ${!officeOpen(c, told.today) && roleMay(role, 'plan') && html`<${OpenOffice} told=${told} onTold=${onTold} />`}
    <${Tabs} value=${tab} options=${[['board', 'Board'], ['news', 'News'], ['results', 'Results'], ['members', 'Members'], ...TABS]} onChange=${setTab} />
    ${tab === 'board' ? html`<${Board} told=${told} act=${act} onTold=${onTold} role=${role} />`
      : tab === 'news' ? html`<${News} told=${told} act=${act} role=${role} roles=${ROLES} />`
      : tab === 'results' ? html`<${Results} told=${told} act=${act} role=${role} />`
      : tab === 'members' ? html`<${Members} told=${told} act=${act} />`
      : html`<${OfficePage} tab=${tab} view=${view} desk=${desk} />`}
  </div>`;
}

function Members({ told, act }) {
  const [ask, confirm] = useConfirm();
  const c = told.company;
  const mine = c.members.find((m) => m.id === told.me)?.role;
  const boss = mine === 'director';
  const sure = async (title, text, yes, order) => (await ask({ title, text, yes, danger: true })) && act(order);
  const invitation = c.invitation ? `${told.id}-${c.invitation}` : c.open ? told.id : '';
  const exportIt = async () => {
    const folder = await call('pick_folder', { title: t('Choose where to save the company') }).catch(() => null);
    if (folder) call('shared_company_save', { id: told.id, folder }).then((file) => toast(t('Saved as {file}', { file }), 'ok'), failed);
  };
  return html`<div class="stack">
    <${Card} title="Members" hint=${String(c.members.length)}><div class="list" style="margin:0 -8px">
      ${c.members.map((m) => html`<${Person} key=${m.id} p=${m} told=${told}>
        ${boss && m.id !== told.me
          ? html`<div style="flex:none;width:150px"><${Select} value=${m.role} options=${roleChoices(mine).map((r) => [r, ROLES[r]])} onChange=${(role) => act({ do: 'set_role', member: m.id, role })} aria=${t('Role')} /></div>
              <${Button} small kind="ghost" label="Hand over" onClick=${() => sure(t('Hand the company over to {name}?', { name: m.name }), 'You become a planner.', 'Hand over', { do: 'hand_over', member: m.id })} />
              <${Button} small kind="ghost" icon="trash" title="Remove" onClick=${() => sure(t('Remove {name} from the company?', { name: m.name }), 'The invitation stops working too.', 'Remove', { do: 'exclude', member: m.id })} />`
          : html`<${Tag}>${t(ROLES[m.role])}</${Tag}>`}
      </${Person}>`)}
    </div></${Card}>
    ${c.waiting.length > 0 && html`<${Card} title="Requests to join" actions=${c.waiting.length > 1 && html`<${Button} small kind="ghost" label="Decline all" onClick=${() => act({ do: 'refuse_all' })} />`}><div class="list" style="margin:0 -8px">
      ${c.waiting.map((m) => html`<${Person} key=${m.id} p=${m} told=${told}>
        <${Button} small kind="primary" icon="check" label="Accept" onClick=${() => act({ do: 'accept', member: m.id, role: 'driver' })} />
        <${Button} small label="Decline" onClick=${() => act({ do: 'refuse', member: m.id })} />
      </${Person}>`)}
    </div></${Card}>`}
    ${boss && html`<${Card} title="Invitation"><div class="stack">
      <div class="row wrap">
        ${invitation && html`<b class="selectable grow" style="overflow-wrap:anywhere">${invitation}</b><${Button} small icon="copy" label="Copy" onClick=${() => copy(invitation)} />`}
        <${Button} small kind=${c.invitation ? 'ghost' : 'primary'} label="New invitation" onClick=${() => act({ do: 'invite', code: newCode() })} />
      </div>
      <${Toggle} checked=${c.open} label="Anybody can ask to join" help="A director or a planner answers each request." onChange=${(open) => act({ do: 'open', open })} />
    </div></${Card}>`}
    <div class="row wrap">${boss && !onPhone && html`<${Button} icon="download" label="Export the company..." onClick=${exportIt} />`}<div class="grow"></div>
      <${Button} kind="danger" label="Leave the company" onClick=${() => sure('Leave the company?', c.members.length > 1 ? 'You need a new invitation to come back.' : 'You are the last member: the company is deleted.', 'Leave', { do: 'leave' })} /></div>
    ${confirm}
  </div>`;
}

function Devices({ player, run }) {
  const { friends } = useStore();
  const [code, setCode] = useState(null);
  const [typing, setTyping] = useState(false);
  const [ask, confirm] = useConfirm();
  const show = () => call('shared_company_code').then((c) => (setCode(c.code), run('player')), failed);
  const remove = async (d) => (await ask({ title: 'Remove this device?', text: 'This device is no longer you in your companies. Your Steam sign-in ends on your other devices.', yes: 'Remove', danger: true })) && run('remove_device', { device: d.id });
  const forget = async () => (await ask({ title: 'Delete my player', text: 'The company service forgets your devices and your Steam link at once.', yes: 'Delete', danger: true })) && run('forget');
  return html`<${Card} title="Your devices"><div class="stack">
    <div class="muted small">${t('Be the same player on several devices: with your Steam account, or with a code.')}</div>
    ${player.devices.length > 0 && html`<div class="list" style="margin:0 -8px">${player.devices.map((d) => html`<div class="list-item" key=${d.id}>
      <div class="grow title">${d.name}</div>
      ${d.here ? html`<${Tag}>${t('This device')}</${Tag}>` : html`<${Button} small kind="ghost" icon="trash" title="Remove" onClick=${() => remove(d)} />`}
    </div>`)}</div>`}
    <div class="row wrap">
      ${player.steam
        ? html`<span class="row muted small"><${Icon} name="steam" size=${16} />${t('Linked with your Steam account')}</span>`
        : friends?.signed_in && html`<${Button} small icon="steam" label="Link my Steam account" onClick=${() => run('steam')} />`}
      <${Button} small label="Add a device" onClick=${show} />
      <${Button} small kind="ghost" label="Type a code" onClick=${() => setTyping(true)} />
      ${player.me && !player.companies.length && html`<${Button} small kind="ghost" icon="trash" label="Delete my player" onClick=${forget} />`}
    </div>
    ${code && html`<${Dialog} title="Add a device" onClose=${() => setCode(null)}><div class="stack">
      <p>${t('Type this code on your other device, on the Companies page. It works once, for ten minutes.')}</p>
      <p class="selectable" style="font-size:28px;font-weight:700;text-align:center">${code}</p>
      <${Notice} kind="warn">${t('This code is for you alone: whoever types it becomes you.')}</${Notice}>
    </div></${Dialog}>`}
    ${typing && html`<${Ask} title="Type a code" note="Your other device shows it under Add a device." yes="Add this device" fields=${[{ id: 'code', label: 'Code', max: 20 }]} onSave=${(v) => run('device', v, true)} onClose=${() => setTyping(false)} />`}
    ${confirm}
  </div></${Card}>`;
}

export function SharedCompanies() {
  const [open, setOpen] = useState(false);
  const [currencies, setCurrencies] = useState([]);
  const [player, setPlayer] = useState(null);
  const [told, setTold] = useState(null);
  const [dialog, setDialog] = useState(null);
  const [error, setError] = useState('');
  const run = (cmd, args = {}, raise = false) => call('shared_company_' + cmd, args).then((p) => (setPlayer(p), setError('')), (e) => {
    if (raise) throw e;
    failed(e);
  });
  const look = () => call('shared_company_player').then((p) => (setPlayer(p), setError('')), (e) => setError(e.message));
  useEffect(() => {
    call('shared_company_list').then((l) => {
      setOpen(l.open);
      setCurrencies(l.currencies);
      if (l.open) look();
    }, () => {});
  }, []);
  const show = async (answer) => {
    setTold(answer.company ? answer : null);
    await look();
  };
  const id = told?.id;
  useEffect(() => {
    if (!id) return;
    const every = setInterval(() => call('shared_company_look', { id }).then((a) => setTold((now) => (now?.id === id ? (a.company ? a : null) : now)), () => {}), EVERY_MS);
    return () => clearInterval(every);
  }, [id]);
  if (!open) return null;
  const pick = (c) => call('shared_company_look', { id: c.id }).then((a) => (seen(c.id), show(a)), (e) => (failed(e), setTold(null), look()));
  const act = (order) => call('shared_company_do', { id, act: order }).then((a) => show(a).then(() => a), (e) => (failed(e), look(), undefined));
  const name = S.config?.profile || '';
  const importIt = async () => {
    const path = await call('pick_file', { title: t('Choose a company file') }).catch(() => null);
    if (path) setDialog({ path });
  };
  const you = { id: 'player', label: 'Your name', max: 32, value: name };
  return html`<div class="stack">
    <${Notices} onOpen=${(id) => pick({ id })} />
    <${Card} class="shared-list" title="Companies with other players" actions=${html`${!onPhone && html`<${Button} small kind="ghost" icon="folder" label="Import..." onClick=${importIt} />`}<${Button} small label="Join a company" onClick=${() => setDialog('join')} /><${Button} small kind="primary" icon="plus" label="Found a company" onClick=${() => setDialog('found')} />`}>
      ${error ? html`<${Notice} kind="warn">${t(error)}</${Notice}>` : !player ? html`<${Spinner} />` : !player.companies.length
        ? html`<${Empty} icon="users" text="Run a company together. It is there when you are not, and nobody has to host." />`
        : html`<div class="list" style="margin:0 -8px">${player.companies.map((c) => html`<div class=${'list-item' + (c.id === id ? ' on' : '')} key=${c.id} role="button" tabindex="0" onClick=${() => pick(c)} onKeyDown=${(e) => e.key === 'Enter' && e.target === e.currentTarget && pick(c)}>
            <${Icon} name="building" /><div class="grow title ellipsis">${c.waiting ? t('Waiting for an answer') : c.name}</div>
            ${c.waiting && html`<${Button} small label="Cancel" onClick=${(e) => (e.stopPropagation(), call('shared_company_do', { id: c.id, act: { do: 'leave' } }).then(show, (x) => (failed(x), look())))} />`}
          </div>`)}</div>`}
    </${Card}>
    ${told && html`<${Detail} key=${id} told=${told} act=${act} onTold=${setTold} />`}
    ${player && html`<${Devices} player=${player} run=${run} />`}
    ${dialog === 'found' && html`<${Ask} title="Found a company" yes="Create" fields=${[{ id: 'name', label: 'Company name', max: 48 }, { id: 'depot', label: 'Depot name', max: 48 }, { id: 'currency', label: 'Currency', value: 'EUR', options: currencyNames(currencies) }, you]} onSave=${(v) => call('shared_company_found', v).then(show)} onClose=${() => setDialog(null)} />`}
    ${dialog?.path && html`<${Ask} title="Go on with a saved company" note="Its buses, lines and money come back in a new company. Its members are not in the file: invite them again." yes="Create" fields=${[you]} onSave=${(v) => call('shared_company_restore', { ...v, path: dialog.path }).then(show)} onClose=${() => setDialog(null)} />`}
    ${dialog === 'join' && html`<${Ask} title="Join a company" yes="Join" fields=${[{ id: 'invitation', label: 'Invitation', max: 120 }, you]} onSave=${(v) => call('shared_company_join', v).then(show)} onClose=${() => setDialog(null)} />`}
  </div>`;
}
