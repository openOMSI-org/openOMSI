// The board of a company with several players: who drives which trip, and when each can drive.

import { html, useEffect, useState } from '../../vendor/preact-htm.js';
import { S, set, toast, useStore } from '../store.js';
import { t, clockTime, language } from '../i18n.js';
import { call } from '../api.js';
import { Icon } from '../icons.js';
import { Button, Card, Dialog, Empty, Field, Notice, Select, Spinner, Tag, Toggle, useConfirm } from '../ui.js';
import { busFile, busName, choose, curBus, loadDepot, mapName, start } from '../data.js';
import { BusPicker } from './bus-picker.js';
import { LineSign, LENGTHS, cash, drive, takeKept } from './career.js';
import { LastNote, Logbook, Missing } from './shared-logbook.js';
import { boardRows, busesAtHome, daysAfter, offeredDuties, openDuties, roleMay, roomMaps, weekdayOf } from '../shared-company-model.js';

const DAYS_SHOWN = 15;
const STATES = { reserved: ['Reserved'], driving: ['On the road', 'warn'], done: ['Driven', 'ok'], missed: ['Missed', 'danger'] };
const dayName = (day, weekday = 'long') => new Date(day + 'T12:00:00').toLocaleDateString(language(), { weekday, day: 'numeric', month: 'short' });
const weekdays = Array.from({ length: 7 }, (_, i) => new Date(Date.UTC(2024, 0, 1 + i, 12)));

function Trip({ shift, children }) {
  const format = useStore().settings?.time_format;
  return html`<div class="list-item" style="flex-wrap:wrap">
    <${LineSign} line=${shift.line} />
    <div class="grow" style="min-width:130px">
      <div class="title ellipsis">${clockTime(shift.start / 60, format)} - ${clockTime(shift.end / 60, format)} | ${shift.from} - ${shift.to}</div>
      <div class="sub">${t(shift.trips === 1 ? '1 trip, {km} km' : '{n} trips, {km} km', { n: shift.trips, km: Math.round(shift.km) })}</div>
    </div>
    ${children}
  </div>`;
}

const nameOf = (told, id) => told.company.members.find((m) => m.id === id)?.name || '';

const GOES_ON = ['My game may go on with the room', "When whoever hosts leaves, another player's game goes on with it. For that, the other players in the room are told your game's internet address."];

const goOn = async (on) => set({ goes_on: await call('shared_company_goes_on', { on }) });

/** Asked once, before the first room; the switch beside the rooms changes the answer. False when it was closed. */
async function askGoesOn(ask) {
  if ((await call('shared_company_list')).goes_on != null) return true;
  const on = await ask({ title: GOES_ON[0], text: GOES_ON[1], yes: 'Yes', no: 'No' });
  if (on != null) await goOn(on);
  return on != null;
}

/** Into the company's room on a map: opened when nobody is there. Null while somebody else opens it. */
async function enterRoom(told, map) {
  const r = await call('shared_company_enter', { id: told.id, map });
  if (r.opening) return toast(t('{name} is opening this map. Try again in a minute.', { name: nameOf(told, r.opening) }), 'error'), null;
  return { lan: r.host ? 'host' : `join:${r.code}`, company_room: told.id };
}

function Together({ told }) {
  const s = useStore();
  const [busy, setBusy] = useState(false);
  const [picking, setPicking] = useState(false);
  const [ask, question] = useConfirm();
  const running = s.poll.instances?.length > 0;
  useEffect(() => void call('shared_company_list').then((r) => set({ goes_on: r.goes_on }), () => {}), []);
  const maps = roomMaps(told.company, told.rooms || [], (s.maps || []).map((m) => m.file));
  if (!maps.length) return null;
  const go = async (map) => {
    if (!curBus()) return toast(t('Choose a bus'), 'error');
    setBusy(true);
    try {
      const room = (await askGoesOn(ask)) && (await enterRoom(told, map));
      if (room) {
        choose({ map, entry: -1, start_trip: null, lan_mode: 'off', lan_ws_fallback: null });
        await start({ line: null, tour: null, trip: null, whole_tour: false, ...room });
      }
    } catch (e) {
      toast(t(e.message), 'error');
    }
    setBusy(false);
  };
  return html`<${Card} title="Drive together" hint="Whoever opens the company's map finds the others there. When one leaves, the rest drive on." actions=${html`
      <${Button} small icon="bus" onClick=${() => setPicking(true)}><span class="ellipsis">${curBus() ? busName(curBus().file) : t('Choose a bus')}</span></${Button}>`}>
    <div class="list" style="margin:0 -8px">${maps.map(({ file, room }) => html`<div class="list-item" key=${file} style="flex-wrap:wrap">
      <${Icon} name="map" /><div class="grow" style="min-width:130px"><div class="title ellipsis">${mapName(file)}</div>
        ${room && html`<div class="sub">${room.opening ? t('{name} is opening this map. Try again in a minute.', { name: nameOf(told, room.host) }) : `${t('Players')}: ${room.players}`}</div>`}</div>
      <${Button} small kind=${room ? 'primary' : ''} icon="play" label=${room ? 'Join' : "Open the company's map"} disabled=${busy || running || !s.vehicles} onClick=${() => go(file)} />
    </div>`)}</div>
    ${s.goes_on != null && html`<${Toggle} checked=${s.goes_on} label=${GOES_ON[0]} help=${GOES_ON[1]} onChange=${(on) => goOn(on).catch((e) => toast(t(e.message), 'error'))} />`}
    ${picking && html`<${BusPicker} onTake=${choose} onClose=${() => setPicking(false)} />`}
    ${question}
  </${Card}>`;
}

const QUICK = ['10', '20', '30', '45'];

/** "I have 20 minutes": what is free, leaves next and is over by then. `onDrive` takes it and sets out. */
function Quick({ told, disabled, onDrive, onClose }) {
  const [minutes, setMinutes] = useState('20');
  const [found, setFound] = useState(null);
  useEffect(() => {
    let here = true;
    const now = new Date();
    setFound(null);
    call('shared_company_quick', { id: told.id, minutes: Number(minutes), now: now.getHours() * 3600 + now.getMinutes() * 60 }).then((f) => here && setFound(f), (e) => here && (setFound([]), toast(t(e.message), 'error')));
    return () => (here = false);
  }, [minutes]);
  return html`<${Dialog} title="I have a little time" onClose=${onClose}><div class="stack">
    <${Select} raw value=${minutes} options=${QUICK.map((n) => [n, t('{n} minutes', { n })])} onChange=${setMinutes} aria=${t('Time')} />
    ${!found ? html`<${Spinner} />` : !found.length ? html`<${Empty} icon="calendar" text="No free trip of the company is that short today." />` : html`<div class="list" style="margin:0 -8px">${found.map((shift) => html`<${Trip} key=${`${shift.map}|${shift.tour}|${shift.first}`} shift=${shift}>
      <span class="muted small">${mapName(shift.map)}</span>
      <${Button} small kind="primary" icon="play" label="Drive" disabled=${disabled} onClick=${() => onDrive(shift)} />
    </${Trip}>`)}</div>`}
  </div></${Dialog}>`;
}

/** Shifts whose drivers cannot drive them. */
function Offered({ told, act }) {
  const duties = offeredDuties(told.company.board, told.me);
  if (!duties.length) return null;
  return html`<${Card} title="Who takes these shifts?" hint="Their drivers cannot drive them."><div class="list" style="margin:0 -8px">${duties.map((d) => html`<${Trip} key=${d.id} shift=${d.shift}>
    <${Tag}>${dayName(d.date)}</${Tag}><b class="ellipsis">${nameOf(told, d.member)}</b>
    <${Button} small kind="primary" label="Take it over" onClick=${() => act({ do: 'take_over', duty: d.id })} />
  </${Trip}>`)}</div></${Card}>`;
}

function Mine({ told, act, onTold }) {
  const s = useStore();
  const [on, setOn] = useState(null);
  const [busy, setBusy] = useState(false);
  const [picking, setPicking] = useState(false);
  const [wanted, setWanted] = useState(null);
  const [quick, setQuick] = useState(false);
  const [ask, question] = useConfirm();
  const running = s.poll.instances?.length > 0;
  useEffect(() => {
    let here = true;
    call('shared_company_on_duty').then((d) => here && setOn(d), () => {});
    return () => (here = false);
  }, [told, running]);
  const once = (f) => async () => {
    setBusy(true);
    await f().catch((e) => toast(t(e.message), 'error'));
    setBusy(false);
  };
  const go = async (duty, together) => {
    if (!duty.bus && !bus && !curBus()) return toast(t('Choose a bus'), 'error');
    if (together && !(await askGoesOn(ask))) return;
    const now = await call('shared_company_start_duty', { id: told.id, duty: duty.id, bus });
    onTold(now);
    const room = together ? await enterRoom(told, duty.shift.map) : {};
    if (!room) return;
    if (now.lent) await loadDepot();
    const own = now.lent ? takeKept(S.depot.find((b) => b.id === now.lent), now.lent) : {};
    if (own) await drive(duty.shift, now.drive_on, Math.min(now.next, duty.shift.trips - 1), { ...own, ...room });
  };
  const { firm, board, records } = told.company;
  const duties = openDuties(board, told.me);
  const here = (b) => s.vehicles?.some((v) => busFile(v.file) === busFile(b.model.bus));
  const home = busesAtHome(firm, board, told.today);
  const free = home.filter(here);
  const missing = s.vehicles ? home.filter((b) => !here(b)) : [];
  // (the shift on the road keeps its bus)
  const out = duties.find((d) => d.state === 'driving');
  const bus = out ? out.bus : free.some((b) => b.id === wanted) || wanted === '' ? wanted : free[0]?.id || '';
  const driveNow = async (shift) => {
    if (!bus && !curBus()) return toast(t('Choose a bus'), 'error');
    const now = await act({ do: 'take_duty', member: told.me, date: told.today, shift });
    const taken = now?.company?.board.find((d) => d.member === told.me && d.state === 'reserved' && d.date === told.today && d.shift.map === shift.map && d.shift.tour === shift.tour && d.shift.first === shift.first);
    if (!taken) return;
    setQuick(false);
    await go(taken);
  };
  const title = (b) => [b.model.name, records?.[b.id]?.number].filter(Boolean).join(' | ');
  const chosen = firm.buses.find((b) => b.id === bus);
  return html`<${Card} title="Your shifts" actions=${html`${!out && firm.contracts.length > 0 && html`<${Button} small icon="clock" label="I have a little time" disabled=${busy || running || !s.vehicles} onClick=${() => setQuick(true)} />`}${duties.length > 0 && html`
      ${!out && free.length > 0 && html`<${Select} raw value=${bus} aria=${t('Bus')} options=${[...free.map((b) => [b.id, title(b)]), ['', t('A bus of my own')]]} onChange=${setWanted} />`}
      ${!bus && html`<${Button} small icon="bus" onClick=${() => setPicking(true)}><span class="ellipsis">${curBus() ? busName(curBus().file) : t('Choose a bus')}</span></${Button}>`}
      ${chosen && html`<${Logbook} told=${told} act=${act} bus=${chosen.id} name=${title(chosen)} />`}`}`}>
    ${duties.length > 0 && html`${chosen && html`<${LastNote} told=${told} bus=${chosen.id} />`}<${Missing} buses=${missing} />`}
    ${!duties.length ? html`<${Empty} icon="calendar" text="Nothing planned. Take a trip on the board below." />` : html`<div class="list" style="margin:0 -8px">${duties.map((d) => {
      const driven = on?.company === told.id && on.duty === d.id ? on.driven : 0;
      return html`<${Trip} key=${d.id} shift=${d.shift}>
        <${Tag}>${dayName(d.date)}</${Tag}>
        ${d.bus && html`<${Tag}>${title(firm.buses.find((b) => b.id === d.bus) || { model: { name: t('Bus') } })}</${Tag}>`}
        ${d.state === 'driving' && html`<span class="muted small">${driven ? t('{n} of {all} trips driven', { n: driven, all: d.shift.trips }) : t(running ? STATES.driving[0] : 'No trip finished yet.')}</span>`}
        ${driven > 0 && html`<${Button} small kind="primary" icon="check" label="End the shift" title="The company and you are paid for the trips you have driven" disabled=${busy || running} onClick=${once(async () => onTold(await call('shared_company_end_duty')))} />`}
        ${driven < d.shift.trips && html`<${Button} small kind=${driven ? '' : 'primary'} icon="play" label=${d.state === 'driving' ? 'Drive on' : 'Drive'} disabled=${busy || running || !s.vehicles} onClick=${once(() => go(d))} />
          <${Button} small icon="users" label="With the others" title="In the company's room on this map. The clock is that of whoever opened it." disabled=${busy || running || !s.vehicles} onClick=${once(() => go(d, true))} />`}
        ${d.offered && html`<${Tag} kind="warn">${t('Looking for somebody else')}</${Tag}>`}
        ${d.state === 'reserved' && told.company.members.length > 1 && html`<${Button} small kind="ghost" label=${d.offered ? 'I can drive it after all' : 'I cannot drive this one'} title="The others are asked who takes it. It stays yours until somebody does." onClick=${() => act({ do: 'offer_duty', duty: d.id, on: !d.offered })} />`}
        <${Button} small kind="ghost" icon="refresh" label=${d.weekly ? 'No longer each week' : 'Each week'} title=${d.weekly ? 'What is on the board already stays there.' : 'The same shift on this day of every week, two weeks ahead'} onClick=${() => act(d.weekly ? { do: 'end_weekly', weekly: d.weekly } : { do: 'each_week', duty: d.id })} />
        ${!driven && html`<${Button} small kind="ghost" label="Put the shift back" disabled=${busy || running} onClick=${() => act({ do: 'drop_duty', duty: d.id })} />`}
      </${Trip}>`;
    })}</div>`}
    ${picking && html`<${BusPicker} onTake=${choose} onClose=${() => setPicking(false)} />`}
    ${quick && html`<${Quick} told=${told} disabled=${busy} onDrive=${(shift) => once(() => driveNow(shift))()} onClose=${() => setQuick(false)} />`}
    ${question}
  </${Card}>`;
}

function Plan({ told, act, role }) {
  const c = told.company;
  const plans = roleMay(role, 'plan');
  const [day, setDay] = useState(told.today);
  const [key, setKey] = useState('');
  const [minutes, setMinutes] = useState('60');
  const [read, setRead] = useState({});
  const date = day < told.today ? told.today : day;
  const contract = c.firm.contracts.find((x) => x.id === key) || c.firm.contracts[0];
  const asked = contract && JSON.stringify([contract.map, contract.line, date, minutes]);
  useEffect(() => {
    if (!asked) return;
    let here = true;
    const keep = (r) => here && setRead({ asked, ...r });
    call('shared_company_shifts', { map: contract.map, line: contract.line, date, minutes: Number(minutes) }).then((shifts) => keep({ shifts }), (e) => keep({ shifts: [], error: e.message }));
    return () => (here = false);
  }, [asked]);
  if (!contract) return html`<${Card} title="Who drives what"><${Empty} icon="route" text="The company serves no line yet. A director signs the first one under Lines." /></${Card}>`;
  const names = Object.fromEntries(c.members.map((m) => [m.id, m.name]));
  const others = c.members.filter((m) => m.id !== told.me).map((m) => [m.id, m.free?.[weekdayOf(date)] ? t('{name} (free)', { name: m.name }) : m.name]);
  const take = (shift, member) => act({ do: 'take_duty', member, date, shift });
  const rows = read.asked === asked && boardRows(read.shifts, c.board, date, contract);
  return html`<${Card} title="Who drives what"><div class="stack">
    <div class="grid-3">
      <${Field} label="Day"><${Select} raw value=${date} options=${Array.from({ length: DAYS_SHOWN }, (_, i) => daysAfter(told.today, i)).map((d) => [d, dayName(d)])} onChange=${setDay} /></${Field}>
      <${Field} label="Line"><${Select} raw value=${contract.id} options=${c.firm.contracts.map((x) => [x.id, `${x.line} | ${mapName(x.map)}`])} onChange=${setKey} /></${Field}>
      <${Field} label="Length of a shift"><${Select} value=${minutes} options=${LENGTHS} onChange=${setMinutes} /></${Field}>
    </div>
    ${read.asked === asked && read.error && html`<${Notice} kind="warn">${t(read.error)}</${Notice}>`}
    ${!rows ? html`<${Spinner} />` : !rows.length ? !read.error && html`<${Empty} icon="calendar" text="This line does not run that day." />` : html`<div class="list board-trips">${rows.map(({ shift, duty }) => html`<${Trip} key=${duty?.id || `${shift.tour}|${shift.first}`} shift=${shift}>
      ${duty
        ? html`<b class="ellipsis">${names[duty.member] || t('Somebody who has left')}</b>
            ${duty.pay > 0 && html`<span class="num muted">${cash(duty.pay)}</span>`}
            <${Tag} kind=${STATES[duty.state][1]}>${t(STATES[duty.state][0])}</${Tag}>
            ${plans && duty.member !== told.me && ['reserved', 'driving'].includes(duty.state) && html`<${Button} small kind="ghost" label="Take it back" onClick=${() => act({ do: 'drop_duty', duty: duty.id })} />`}`
        : html`${plans && others.length > 0 && html`<div style="flex:none;width:170px"><${Select} raw value="" options=${[['', t('Give it to…')], ...others]} aria=${t('Give it to…')} onChange=${(m) => m && take(shift, m)} /></div>`}
            <${Button} small kind="primary" label="Take it" onClick=${() => take(shift, told.me)} />`}
    </${Trip}>`)}</div>`}
  </div></${Card}>`;
}

function Free({ told, act }) {
  const short = (d) => d.toLocaleDateString(language(), { weekday: 'short', timeZone: 'UTC' });
  const long = (d) => d.toLocaleDateString(language(), { weekday: 'long', timeZone: 'UTC' });
  return html`<${Card} title="Who can drive when" hint="Press the days you can drive, so that others can plan with you."><div class="free-days">
    <span></span>${weekdays.map((d) => html`<span class="muted small">${short(d)}</span>`)}
    ${told.company.members.map((m) => html`<b class="ellipsis" key=${m.id}>${m.name}</b>${weekdays.map((d, i) => {
      const free = !!m.free?.[i];
      const sign = free && html`<${Icon} name="check" size=${16} />`;
      return m.id === told.me
        ? html`<button type="button" class=${free ? 'on' : ''} aria-pressed=${free} aria-label=${long(d)} onClick=${() => act({ do: 'free', days: weekdays.map((_, k) => !!m.free?.[k] !== (k === i)) })}>${sign}</button>`
        : html`<span class=${free ? 'on' : ''} role="img" aria-label=${free ? long(d) : ''}>${sign}</span>`;
    })}`)}
  </div></${Card}>`;
}

export const Board = ({ told, act, onTold, role }) => html`<div class="stack">
  <${Together} told=${told} />
    <${Mine} told=${told} act=${act} onTold=${onTold} />
  <${Offered} told=${told} act=${act} />
  <${Plan} told=${told} act=${act} role=${role} />
  <${Free} told=${told} act=${act} />
</div>`;
