// The office of a career's company: its accounts, its buses, its drivers, its lines and its
// depots. The company's name, colour and logo are the one of the Companies page.

import { html, useState, useEffect } from '../../vendor/preact-htm.js';
import { S, set, useStore } from '../store.js';
import { t, language } from '../i18n.js';
import { Icon } from '../icons.js';
import { Button, Card, Dialog, Empty, Field, Input, Picture, Select, Segmented, Tag, useConfirm } from '../ui.js';
import { busFile, loadCompanies, loadDepot, mapName } from '../data.js';
import { logoUrl } from '../company-model.js';
import { CHARACTERS } from '../career-text.js';
import { initials, weekBars, inspectionLeft, repairPrice } from '../career-model.js';
import { VisitDepot } from './depot.js';
import { act, Bar, cash, currencyNames, Entries, LineSign } from './career.js';

export const TABS = [['accounts', 'Accounts'], ['buses', 'Buses'], ['staff', 'Drivers'], ['lines', 'Lines'], ['depots', 'Depots']];
const AIMS = { punctual: 'Punctuality', comfort: 'Smoothness' };
export const km = (n) => `${Math.round(n).toLocaleString(language())} km`;
const day = (iso) => new Date(iso + 'T12:00:00').toLocaleDateString(language(), { day: 'numeric', month: 'short' });

/** A career's own office; the buses it changes are the depot's too. */
const SOLO = {
  may: () => true,
  act: async (op, args) => {
    const r = await act(op, args);
    if (r !== undefined && ['buy', 'sell', 'service'].includes(op)) loadDepot();
    return r;
  },
};

export function FoundCompany({ onClose }) {
  const s = useStore();
  const [id, setId] = useState('');
  const [name, setName] = useState('');
  const [color, setColor] = useState('#f47f30');
  const [depot, setDepot] = useState('');
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    loadCompanies();
  }, []);
  const known = s.companies || [];
  const found = async () => {
    setBusy(true);
    const r = await act('found', { id, name: name.trim(), color: id ? '' : color, depot: depot.trim() });
    setBusy(false);
    if (r === undefined) return;
    loadCompanies();
    onClose();
  };
  return html`<${Dialog} title="Found your company" onClose=${onClose} footer=${html`<${Button} kind="primary" icon="garage" label="Open the doors" disabled=${busy || (!id && !name.trim()) || !depot.trim()} onClick=${found} />`}>
    <div class="stack">
      <p class="dim">${t('From now on you drive for yourself: your trips earn more, and the bills are yours too.')}</p>
      ${known.length > 0 && html`<${Field} label="Company"><${Select} raw value=${id} options=${[['', t('New company')], ...known.map((c) => [c.id, c.name])]} onChange=${setId} /></${Field}>`}
      ${!id && html`<div class="grid-2">
        <${Field} label="Company name"><${Input} value=${name} maxlength="48" placeholder="Grand Paris Bus" onInput=${setName} /></${Field}>
        <${Field} label="Colour"><input class="input company-colour" type="color" value=${color} onChange=${(e) => setColor(e.currentTarget.value)} /></${Field}>
      </div>`}
      <${Field} label="Depot name"><${Input} value=${depot} maxlength="48" placeholder="Grand Paris-Moulon" onInput=${setDepot} /></${Field}>
    </div>
  </${Dialog}>`;
}

function Accounts({ view, desk }) {
  const c = view.career;
  const f = c.firm;
  const bars = weekBars([f.week, ...f.weeks]);
  const sides = [['income', 'Income'], ['costs', 'Expenses']];
  const step = Math.min(5000, view.prices.credit);
  return html`<div class="career-two">
    <${Card} title="This week">
      <div class="stack">
        ${sides.map(([side, label]) => html`<div><div class="muted small">${t(label)}</div>${Object.keys(f.week[side]).length
          ? html`<${Entries} list=${Object.entries(f.week[side]).map(([kind, amount]) => ({ kind, amount: side === 'costs' ? -amount : amount }))} />`
          : html`<div class="muted">-</div>`}</div>`)}
        <div class="week-bars" role="img" aria-label=${t('Results of the last weeks')}>${bars.map((b) => html`<span title=${`${day(b.from)}: ${cash(b.net)}`}><i class=${b.net < 0 ? 'down' : ''} style=${`height:${Math.max(2, Math.abs(b.part) * 48)}%`}></i></span>`)}</div>
      </div>
    </${Card}>
    <div class="stack">
      <${Card} title="Bank">
        <div class="stack">
          <div class="row"><span class="grow">${t('Loan')}</span><b class="num">${cash(f.loan)}</b></div>
          <div class="row"><span class="grow">${t('The bank would still lend')}</span><b class="num">${cash(view.prices.credit)}</b></div>
          ${desk.may('currency') && html`<${Field} label="Currency" help="Only the way amounts are shown changes. The rate is the game's own and never moves."><${Select} raw value=${view.prices.currency} options=${currencyNames(view.prices.currencies)} onChange=${(code) => desk.act('currency', { code })} /></${Field}>`}
          ${desk.may('borrow') && html`<div class="row wrap">
            <${Button} label=${t('Borrow {money}', { money: cash(step) })} disabled=${step <= 0} onClick=${() => desk.act('borrow', { amount: step })} />
            <${Button} label="Give back" disabled=${!f.loan || c.money <= 0} onClick=${() => desk.act('borrow', { amount: -Math.min(5000, f.loan) })} />
          </div>`}
        </div>
      </${Card}>
      <${Card} title="Last entries"><${Entries} list=${c.ledger.slice(0, 10)} /></${Card}>
    </div>
  </div>`;
}

function Buses({ view, desk }) {
  const s = useStore();
  const c = view.career;
  const f = c.firm;
  const [ask, confirm] = useConfirm();
  const [buying, setBuying] = useState(null);
  const [signing, setSigning] = useState(null);
  const places = f.depots.reduce((n, d) => n + d.places, 0);
  return html`<div class="stack">
    <${Card} title="Your buses" hint=${`${f.buses.length} / ${places}`}>
      ${!f.buses.length
        ? html`<${Empty} icon="bus" text="An empty yard and a lot of room. Your first bus is for sale just below." />`
        : html`<div class="career-cards">${f.buses.map((b) => {
            const kept = s.depot?.find((d) => d.id === b.depot_bus);
            const sign = desk.shared ? desk.record(b.id) : kept;
            const out = desk.shared && desk.out(b.id);
            const left = inspectionLeft(b, c.date);
            const driver = f.staff.filter((x) => x.bus === b.id).map((x) => x.name).join(', ');
            const repair = repairPrice(b, view.prices.repair_point);
            return html`<section class="career-card" key=${b.id}>
              <div>
                <b class="ellipsis">${kept?.name || b.model.name}</b>
                <div class="muted small">${[km(b.km), desk.shared && sign.number, sign?.plate, driver, b.leased && t('Leased')].filter(Boolean).join(' | ')}</div>
                ${out && html`<div class="small warn-text">${t('On the road')}: ${out}</div>`}
                <div class=${'small ' + (b.broken ? 'danger-text' : left < 7 ? 'warn-text' : 'muted')}>${b.broken ? t('Broken down') : left >= 0 ? t('Inspection due in {n} days', { n: left }) : t('The inspection has run out')}</div>
              </div>
              <div><label class="gauge"><span>${t('Condition')}</span><${Bar} value=${b.condition} kind=${b.condition < 40 ? 'low' : ''} /><b class="num">${Math.round(b.condition)}</b></label>
              <label class="gauge"><span>${t('Clean')}</span><${Bar} value=${b.clean} kind=${b.clean < 35 ? 'low' : ''} /><b class="num">${Math.round(b.clean)}</b></label></div>
              <div class="row wrap">${desk.log?.(b)}${desk.shared && !out && html`
                ${desk.may('refuel') && html`<${Button} small icon=${b.model.electric ? 'bolt' : 'fuel'} title=${`${t(b.model.electric ? 'Charge' : 'Refuel')} (${t('The company pays the fuel by the kilometre')})`} disabled=${sign.works?.includes('refuel')} onClick=${() => desk.act('service', { id: b.id, what: 'refuel' })} />`}
                ${desk.may('sign_bus') && html`<${Button} small icon="edit" title="Livery, number and plate" onClick=${() => setSigning(b)} />`}`}
                ${!out && desk.may('service') && html`
                <${Button} small icon="repair" disabled=${b.condition > 99 && !b.broken} title="Repair" aria=${`${t('Repair')}, ${cash(repair)}`} onClick=${() => desk.act('service', { id: b.id, what: 'repair' })}>${cash(repair)}</${Button}>
                <${Button} small icon="wash" disabled=${b.clean > 99} title="Wash" aria=${`${t('Wash')}, ${cash(view.prices.wash)}`} onClick=${() => desk.act('service', { id: b.id, what: 'wash' })}>${cash(view.prices.wash)}</${Button}>
                <${Button} small icon="check" disabled=${left > 60} title="Inspection" aria=${`${t('Inspection')}, ${cash(view.prices.inspection)}`} onClick=${() => desk.act('service', { id: b.id, what: 'inspect' })}>${cash(view.prices.inspection)}</${Button}>`}
                ${!out && desk.may('sell') && html`<${Button} small kind="ghost" label=${b.leased ? 'Give back' : 'Sell'} onClick=${async () => (await ask({ title: b.leased ? 'Give the bus back' : 'Sell the bus', text: t('{name} leaves your depot, with its plate and its history.', { name: kept?.name || b.model.name }), yes: b.leased ? 'Give back' : 'Sell', danger: true })) && desk.act('sell', { id: b.id })} />`}
              </div>
            </section>`;
          })}</div>`}
    </${Card}>
    <${Card} title="For sale this week" hint="New offers every Monday">
      ${!f.market.length ? html`<${Empty} icon="bus" text="No bus for sale this week." />` : html`<div class="career-cards">${f.market.map((l) => html`<section class="career-card" key=${l.id}>
        <div><b class="ellipsis">${l.model.name}</b><div class="muted small">${t(l.leased ? 'Lease' : l.km < 100 ? 'New' : 'Used')} | ${km(l.km)}</div></div>
        <label class="gauge"><span>${t('Condition')}</span><${Bar} value=${l.condition} /><b class="num">${Math.round(l.condition)}</b></label>
        <div class="row"><b class="num grow price">${l.leased ? t('{money} a week', { money: cash(l.price) }) : cash(l.price)}</b>${desk.may('buy') && html`<${Button} small kind="primary" label=${l.leased ? 'Lease' : 'Buy'} disabled=${c.money < l.price || f.buses.length >= places} onClick=${() => setBuying(l)} />`}</div>
      </section>`)}</div>`}
    </${Card}>
    ${buying && html`<${Livery} desk=${desk} lot=${buying} onClose=${() => setBuying(null)} />`}
    ${signing && html`<${Sign} desk=${desk} bus=${signing} onClose=${() => setSigning(null)} />`}
    ${confirm}
  </div>`;
}

const paintsOf = (file) => {
  const v = S.vehicles?.find((x) => busFile(x.file) === busFile(file));
  return [['', v?.default_paint ? `${t('Standard')} (${v.default_paint})` : t('Standard')], ...(v?.paints || []).map((p) => [p, p])];
};

/** How a bus of a shared company looks, for everybody who drives it. */
function Sign({ desk, bus, onClose }) {
  const old = desk.record(bus.id);
  const [paint, setPaint] = useState(old.paint || '');
  const [number, setNumber] = useState(old.number || '');
  const [plate, setPlate] = useState(old.plate || '');
  const [busy, setBusy] = useState(false);
  const paints = paintsOf(bus.model.bus);
  const save = async () => {
    setBusy(true);
    const r = await desk.act('sign_bus', { id: bus.id, paint, plate, number });
    setBusy(false);
    if (r !== undefined) onClose();
  };
  return html`<${Dialog} title=${bus.model.name} onClose=${onClose} footer=${html`<${Button} kind="primary" label="Save" disabled=${busy} onClick=${save} />`}><div class="stack">
    <${Field} label="Livery"><${Select} raw value=${paint} options=${paints.some(([p]) => p === paint) ? paints : [...paints, [paint, paint]]} onChange=${setPaint} /></${Field}>
    <${Field} label="Fleet number"><${Input} value=${number} maxlength="24" onInput=${setNumber} /></${Field}>
    <${Field} label="Number plate"><${Input} value=${plate} maxlength="24" onInput=${setPlate} /></${Field}>
  </div></${Dialog}>`;
}

function Livery({ desk, lot, onClose }) {
  const [paint, setPaint] = useState('');
  const [busy, setBusy] = useState(false);
  const paints = paintsOf(lot.model.bus);
  return html`<${Dialog} title=${lot.model.name} onClose=${onClose} footer=${html`<${Button} kind="primary" disabled=${busy} onClick=${async () => {
    setBusy(true);
    const r = await desk.act('buy', { id: lot.id, paint });
    setBusy(false);
    if (r !== undefined) onClose();
  }}>${t(lot.leased ? 'Lease' : 'Buy')}, ${cash(lot.price)}</${Button}>`}>
    ${desk.shared ? html`<p>${km(lot.km)}, ${t('Condition')} ${Math.round(lot.condition)}</p>` : html`<${Field} label="Livery" help="It joins your depot with its own number plate and keeps its kilometres and its wear."><${Select} raw value=${paint} options=${paints} onChange=${setPaint} /></${Field}>`}
  </${Dialog}>`;
}

function Person({ d, children }) {
  return html`<section class="career-card" key=${d.id}>
    <div class="row"><span class="avatar">${initials(d.name)}</span><div class="grow" style="min-width:0"><b class="ellipsis">${d.name}</b><div class="muted small">${[t(CHARACTERS[d.character] || ''), t('{money} a day', { money: cash(d.wage) }), d.trainee && t('Your trainee')].filter(Boolean).join(' | ')}</div></div></div>
    <div><label class="gauge"><span>${t('Skill')}</span><${Bar} value=${d.skill} /><b class="num">${Math.round(d.skill)}</b></label>
    <label class="gauge"><span>${t('Morale')}</span><${Bar} value=${d.morale} kind=${d.morale < 30 ? 'low' : ''} /><b class="num">${Math.round(d.morale)}</b></label></div>
    ${children}
  </section>`;
}

function Staff({ view, desk }) {
  const s = useStore();
  const f = view.career.firm;
  const [ask, confirm] = useConfirm();
  const lines = [['', t('No line')], ...f.contracts.map((c) => [c.id, `${t('Line')} ${c.line}`])];
  const buses = [['', t('No bus')], ...f.buses.map((b) => [b.id, s.depot?.find((d) => d.id === b.depot_bus)?.name || b.model.name])];
  return html`<div class="stack">
    <${Card} title="Your drivers">${!f.staff.length
      ? html`<${Empty} icon="users" text="Nobody yet. A driver needs a line and a bus, and brings in money while you drive." />`
      : html`<div class="career-cards">${f.staff.map((d) => {
          const give = (p) => desk.act('assign', { id: d.id, contract: d.contract, bus: d.bus, hours: d.hours, ...p });
          return html`<${Person} d=${d}>
            <div class="stack tight">${desk.may('assign') && html`<div class="row"><${Select} aria=${`${d.name}, ${t('Line')}`} raw value=${d.contract} options=${lines} onChange=${(contract) => give({ contract })} /><${Select} aria=${`${d.name}, ${t('Bus')}`} raw value=${d.bus} options=${buses} onChange=${(bus) => give({ bus })} /></div>`}
            <div class="row">${desk.may('assign') && html`<${Segmented} value=${d.hours} options=${[['early', 'Early'], ['late', 'Late']]} onChange=${(hours) => give({ hours })} />`}${d.hours !== d.wants && html`<span class="small warn-text">${t(d.wants === 'early' ? 'Would rather work early' : 'Would rather work late')}</span>`}<span class="grow"></span>${desk.may('dismiss') && html`<${Button} small kind="ghost" label="Dismiss" onClick=${async () => (await ask({ title: 'Dismiss', text: t('{name} leaves with a week of pay, and the others will not like it.', { name: d.name }), yes: 'Dismiss', danger: true })) && desk.act('dismiss', { id: d.id })} />`}</div>
            ${desk.may('care') && html`<div class="row wrap">
              <${Button} small icon="book" title="Send on a course" aria=${`${t('Send on a course')}, ${cash(view.prices.training)}`} disabled=${d.skill >= 95} onClick=${() => desk.act('care', { id: d.id, what: 'train' })}>${cash(view.prices.training)}</${Button}>
              <${Button} small icon="plus" label="Raise" onClick=${() => desk.act('care', { id: d.id, what: 'raise' })} />
              <${Button} small icon="sun" label="Day off" disabled=${d.morale >= 95} onClick=${() => desk.act('care', { id: d.id, what: 'leave' })} />
            </div>`}</div>
          </${Person}>`;
        })}</div>`}</${Card}>
    <${Card} title="Looking for work" hint="New faces every Monday">${!f.applicants.length
      ? html`<${Empty} icon="user" text="Nobody is looking for work this week." />`
      : html`<div class="career-cards">${f.applicants.map((d) => html`<${Person} d=${d}><div class="row"><span class="muted small grow">${t(d.wants === 'early' ? 'Would rather work early' : 'Would rather work late')}</span>${desk.may('hire') && html`<${Button} small kind="primary" label="Hire" onClick=${() => desk.act('hire', { id: d.id })} />`}</div></${Person}>`)}</div>`}</${Card}>
    ${confirm}
  </div>`;
}

function ContractFacts({ c, home }) {
  return html`<div class="row"><${LineSign} line=${c.line} /><div class="grow" style="min-width:0"><b>${t('{money} a trip', { money: cash(c.trip_pay) })}</b><div class="muted small">${c.map !== home ? `${mapName(c.map)} | ` : ''}${t('{n} trips a week', { n: c.trips_week })}</div><div class="muted small">${t('{aim} of at least {n}, for a bonus of {money}', { aim: t(AIMS[c.aim]), n: Math.round(c.target), money: cash(c.bonus) })}</div></div></div>`;
}

function LinesTab({ view, desk }) {
  const c = view.career;
  const f = c.firm;
  const [ask, confirm] = useConfirm();
  return html`<div class="stack">
    <${Card} title="Your contracts">${!f.contracts.length
      ? html`<${Empty} icon="route" text="No line is yours yet. The town offers some below." />`
      : html`<div class="career-cards">${f.contracts.map((x) => {
          const mean = x.marked ? x.marks / x.marked : null;
          return html`<section class="career-card" key=${x.id}>
            <${ContractFacts} c=${x} home=${c.map} />
            <div><label class="gauge"><span>${t('This week')}</span><${Bar} value=${x.done_week} max=${x.trips_week} /><b class="num">${Math.min(x.done_week, x.trips_week)}</b></label>
            <label class="gauge"><span>${t(AIMS[x.aim])}</span><${Bar} value=${mean ?? 0} kind=${mean != null && mean < x.target ? 'low' : ''} /><b class="num">${mean == null ? '-' : Math.round(mean)}</b></label></div>
            <div class="row"><span class="muted small grow">${t('Until {date}', { date: day(x.until) })}</span>${desk.may('give_up') && html`<${Button} small kind="ghost" label="Give it up" onClick=${async () => (await ask({ title: 'Give it up', text: t('Line {line} goes back to the town. It costs a penalty and part of your good name.', { line: x.line }), yes: 'Give it up', danger: true })) && desk.act('give_up', { id: x.id })} />`}</div>
          </section>`;
        })}</div>`}</${Card}>
    <${Card} title="On offer this week">${!f.offers.length
      ? html`<${Empty} icon="route" text="No line on offer this week." />`
      : html`<div class="career-cards">${f.offers.map((x) => html`<section class="career-card" key=${x.id}><${ContractFacts} c=${x} home=${c.map} /><div class="row"><span class="grow"></span>${desk.may('sign') && html`<${Button} small kind="primary" label="Sign" disabled=${!f.buses.length} title=${f.buses.length ? '' : 'A contract needs a bus first'} onClick=${() => desk.act('sign', { id: x.id })} />`}</div></section>`)}</div>`}</${Card}>
    ${f.tenders.length > 0 && html`<${Card} title="Tenders" hint="The best bid takes all the lines of the lot"><div class="career-cards">${f.tenders.map((x) => html`<section class="career-card" key=${x.id}>
      <div class="row wrap">${x.lines.map((l) => html`<${LineSign} line=${l.line} />`)}<span class="muted small">${mapName(x.lines[0].map)}</span></div>
      <div class="small">${t('Decided on {date}', { date: day(x.closes) })}</div>
      ${desk.may('bid') && html`<${Segmented} value=${x.bid} options=${[['', 'No bid'], ['low', 'Low price'], ['fair', 'Fair price'], ['high', 'High price']]} onChange=${(bid) => desk.act('bid', { id: x.id, bid })} />`}
    </section>`)}</div></${Card}>`}
    ${confirm}
  </div>`;
}

function Depots({ view, desk }) {
  const c = view.career;
  const f = c.firm;
  const [name, setName] = useState('');
  const p = view.prices;
  return html`<div class="depot-cards">
    ${f.depots.map((d) => {
      const used = f.buses.filter((b) => b.site === d.id).length;
      const build = (what) => desk.act('build', { id: d.id, what });
      return html`<${Card} key=${d.id} title=${d.name} hint=${t('{n} of {all} places taken', { n: used, all: d.places })}>
        <div class="stack">
          <div class="yard" aria-hidden="true">${Array.from({ length: d.places }, (_, i) => html`<span class=${i < used ? 'taken' : ''}><${Icon} name="bus" size=${18} /></span>`)}</div>
          <div class="row wrap">
            ${!desk.shared && html`<${VisitDepot} kind="primary" />`}
            ${desk.may('build') && html`<${Button} icon="plus" disabled=${c.money < p.place || d.places >= 20} onClick=${() => build('place')}>${t('One more place')}, ${cash(p.place)}</${Button}>`}
            ${d.workshop ? html`<${Tag} kind="ok">${t('Workshop')}</${Tag}>` : desk.may('build') && html`<${Button} icon="repair" title="Repairs at half the price" disabled=${c.money < p.workshop} onClick=${() => build('workshop')}>${t('Workshop')}, ${cash(p.workshop)}</${Button}>`}
            ${d.chargers ? html`<${Tag} kind="ok">${t('Chargers')}</${Tag}>` : desk.may('build') && html`<${Button} icon="bolt" title="Electric buses can move in, and their energy costs less" disabled=${c.money < p.chargers} onClick=${() => build('chargers')}>${t('Chargers')}, ${cash(p.chargers)}</${Button}>`}
          </div>
        </div>
      </${Card}>`;
    })}
    ${c.chapter >= 5 && desk.may('build') && html`<${Card} title="Another depot"><div class="stack"><${Field} label="Depot name"><${Input} value=${name} maxlength="48" onInput=${setName} /></${Field}><div><${Button} icon="garage" disabled=${!name.trim() || c.money < p.depot} onClick=${async () => (await desk.act('build', { what: 'depot', name: name.trim() })) !== undefined && setName('')}>${t('Build')}, ${cash(p.depot)}</${Button}></div></div></${Card}>`}
  </div>`;
}

/** One tab of an office. `desk`: how it does things (`act`), and what the player `may` do. */
export function OfficePage({ tab, view, desk }) {
  const Page = { accounts: Accounts, buses: Buses, staff: Staff, lines: LinesTab, depots: Depots }[tab];
  return html`<${Page} view=${view} desk=${desk} />`;
}

export function Office({ view }) {
  const s = useStore();
  const [tab, setTab] = useState('accounts');
  const f = view.career.firm;
  useEffect(() => {
    if (!s.companies) loadCompanies();
  }, []);
  const company = s.companies?.find((c) => c.id === f.company);
  return html`<div class="stack">
    <header class="office-head">
      <${Picture} class="company-logo" src=${logoUrl(company?.logo)} icon="garage" />
      <div class="grow" style="min-width:0"><b class="ellipsis">${company?.name || t('Your company')}</b><span>${t('Since {date}', { date: day(f.founded) })}</span></div>
      <label class="gauge image"><span>${t('Image')}</span><${Bar} value=${f.image} /><b class="num">${Math.round(f.image)}</b></label>
      <${Button} icon="edit" label="Name, colour and logo" onClick=${() => set({ page: 'companies', companySel: f.company })} />
    </header>
    <${Segmented} value=${tab} options=${TABS} onChange=${setTab} />
    <${OfficePage} tab=${tab} view=${view} desk=${SOLO} />
  </div>`;
}
