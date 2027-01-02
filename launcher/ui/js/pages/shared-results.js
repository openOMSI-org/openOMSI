// What each member of a company drove, week by week, and the weekly target.

import { html, useState } from '../../vendor/preact-htm.js';
import { t, language } from '../i18n.js';
import { km } from './career-office.js';
import { Card, Empty, Field, Segmented, Select, Tag } from '../ui.js';
import { Bar, cash } from './career.js';
import { mondayOf, ranking, weeksOf } from '../shared-company-model.js';

const TRIPS = [0, 3, 5, 10, 15, 20, 30, 50];
const BONUS = [0, 25, 50, 100, 200, 500, 1000];
const SHARES = [0, 10, 20, 25, 30, 35, 40, 50, 60, 70, 80];
const among = (all, n) => [...new Set([...all, n])].sort((a, b) => a - b).map(String);

const dayOf = (day) => new Date(day + 'T12:00:00').toLocaleDateString(language(), { day: 'numeric', month: 'long' });

function Goal({ c, me, today, boss, act }) {
  const { trips = 0, bonus = 0 } = c.target || {};
  const mine = c.members.find((m) => m.id === me)?.weeks?.find((w) => w.from === mondayOf(today));
  const driven = mine?.trips || 0;
  const save = (next) => act({ do: 'target', trips, bonus, ...next });
  return html`<${Card} title="Weekly target" hint="Whoever drives this many trips from Monday to Sunday gets the bonus once."><div class="stack">
    ${trips > 0 && html`<label class="gauge"><span>${t('{n} of {all} trips this week', { n: driven, all: trips })}</span><${Bar} value=${Math.min(driven, trips)} max=${trips} /><b class="num">${cash(bonus)}</b></label>`}
    ${!trips && !boss && html`<div class="muted small">${t('No target')}</div>`}
    ${boss && html`<div class="grid-3">
      <${Field} label="Trips a week"><${Select} raw value=${String(trips)} options=${among(TRIPS, trips).map((n) => [n, n === '0' ? t('No target') : n])} onChange=${(n) => save({ trips: Number(n) })} /></${Field}>
      <${Field} label="Bonus"><${Select} raw disabled=${!trips} value=${String(bonus)} options=${among(BONUS, bonus).map((n) => [n, cash(Number(n))])} onChange=${(n) => save({ bonus: Number(n) })} /></${Field}>
      <${Field} label="Drivers' share of the pay" help="It counts for shifts taken from now on."><${Select} raw value=${String(c.share ?? 35)} options=${among(SHARES, c.share ?? 35).map((n) => [n, `${n} %`])} onChange=${(n) => act({ do: 'share', percent: Number(n) })} /></${Field}>
    </div>`}
  </div></${Card}>`;
}

export function Results({ told, act, role }) {
  const c = told.company;
  const weeks = weeksOf(c.members, told.today);
  const [asked, setWeek] = useState('');
  const [by, setBy] = useState('trips');
  const week = weeks.includes(asked) ? asked : weeks[0];
  const rows = ranking(c.members, week, by);
  return html`<div class="stack">
    <${Goal} c=${c} me=${told.me} today=${told.today} boss=${role === 'director'} act=${act} />
    <${Card} title="Ranking" hint="The last eight weeks are kept."><div class="stack">
      <div class="row wrap">
        <div style="min-width:200px"><${Select} raw value=${week} options=${weeks.map((w) => [w, t('Week from {day}', { day: dayOf(w) })])} onChange=${setWeek} aria=${t('Week')} /></div>
        <${Segmented} value=${by} options=${[['trips', 'Trips'], ['metres', 'Distance'], ['mark', 'Mark']]} onChange=${setBy} />
      </div>
      ${!rows.length ? html`<${Empty} icon="users" text="Nobody has driven this week." />` : html`<div class="list" style="margin:0 -8px">${rows.map((r) => html`<div class=${'list-item' + (r.id === told.me ? ' on' : '')} key=${r.id} style="flex-wrap:wrap">
        <b class="num" style="width:28px">${r.place}</b>
        <div class="grow" style="min-width:120px"><div class="title ellipsis">${r.name}</div>
          <div class="sub num">${t('Trips')}: ${r.trips} | ${km(r.metres / 1000)} | ${t('Mark')}: ${Math.round(r.mark)}</div></div>
        ${r.bonus > 0 && html`<${Tag} kind="ok">${t('Bonus')}: ${cash(r.bonus)}</${Tag}>`}
        <span class="num">${cash(r.pay + r.bonus)}</span>
      </div>`)}</div>`}
    </div></${Card}>
  </div>`;
}
