// Career: a driver's own story on the map of their choice, from the first day to the whole
// network. The rules are `omsi-campaign`'s; this page shows them and starts the shifts.

import { html, useState, useEffect } from '../../vendor/preact-htm.js';
import { S, set, useStore, toast } from '../store.js';
import { t, clockTime, longDate, language } from '../i18n.js';
import { call } from '../api.js';
import { Icon } from '../icons.js';
import { Button, Card, Dialog, Empty, Field, Input, Notice, Segmented, Select, Spinner, Tag, Tabs, useConfirm } from '../ui.js';
import { usePhoto, PhotoLayer, PhotoCredit } from '../backdrop.js';
import { busFile, busName, choose, curBus, fitDateToMap, loadDepot, mapName, start, updateHof } from '../data.js';
import { BusPicker } from './bus-picker.js';
import { Office, FoundCompany } from './career-office.js';
import { CHAPTERS, STEPS, GOALS, ENDINGS, DIFFICULTIES, ENTRIES, ROLES } from '../career-text.js';
import { words, speaker, initials, money, gradeOf, dutyOf, fitBuses, knownLines, closeRegulars } from '../career-model.js';

let shown;
/** The prices of the company on the page: its amounts are in its currency. */
export const countIn = (prices) => (shown = prices);
export const cash = (n) => money(n, language(), shown);
export const currencyNames = (codes) => codes.map((c) => [c, `${new Intl.DisplayNames(language(), { type: 'currency' }).of(c)} (${c})`]).sort((a, b) => a[1].localeCompare(b[1]));
const KINDS = { early: 'Early shift', day: 'Day shift', late: 'Late shift', night: 'Night shift' };
export const LENGTHS = [['30', 'About half an hour'], ['60', 'About an hour'], ['120', 'About two hours'], ['240', 'A real working day']];

export async function loadCareer() {
  try {
    const career = await call('career_get');
    set({ career, errors: { ...S.errors, career: null } });
    if (career?.needs_week) await act('plan');
  } catch (e) {
    set({ career: S.career ?? null, errors: { ...S.errors, career: e.message } });
  }
}

const doing = new Set();

/** Do something in the career; its answer, or undefined when it was refused (or is being done
 * already: a double click). */
export async function act(op, args = {}) {
  const key = JSON.stringify([op, args]);
  if (doing.has(key)) return undefined;
  doing.add(key);
  try {
    const career = await call('career_do', { op, ...args });
    set({ career, errors: { ...S.errors, career: null } });
    return career?.result ?? null;
  } catch (e) {
    toast(t(e.message), 'error');
    return undefined;
  } finally {
    doing.delete(key);
  }
}

/** Enter and Space press a row that acts as a button. */
const pressed = (e) => {
  if (e.key !== 'Enter' && e.key !== ' ') return;
  e.preventDefault();
  e.currentTarget.click();
};

/** A line's number as its destination sign shows it. */
export const LineSign = ({ line, big }) => html`<span class=${'line-sign' + (big ? ' big' : '')}>${line}</span>`;

export function Bar({ value, max = 100, kind = '' }) {
  return html`<div class=${'progress ' + kind}><div style=${`width:${Math.max(0, Math.min(100, (100 * value) / (max || 1)))}%`}></div></div>`;
}

/** Someone speaking: their initials, who they are, and what they say. */
export function Says({ note, cast, children }) {
  const name = speaker(note, cast);
  const role = Object.hasOwn(ROLES, note.who) && ROLES[note.who];
  return html`<div class=${'says ' + (role ? note.who : '')}>
    <span class="avatar">${initials(name || (role ? t(role) : ''))}</span>
    <div class="grow">
      <div class="says-who"><b>${name || t(role || '')}</b>${name && role && html`<span>${t(role)}</span>`}</div>
      <p>${words(note, cast, t, cash)}</p>
      ${children}
    </div>
  </div>`;
}

function Gain({ icon, value, of, show = String }) {
  if (!value) return null;
  return html`<span class=${'gain ' + (value > 0 ? 'up' : 'down')} title=${t(of)}><${Icon} name=${icon} size=${15} />${value > 0 ? '+' : ''}${show(value)}</span>`;
}

// --- the first page: what a career is, and how to begin one ---------------------------

function Begin() {
  const s = useStore();
  const photo = usePhoto(true);
  const [open, setOpen] = useState(false);
  return html`<header class=${'home-hero career-hero begin' + (photo ? ' has-photo' : '')}>
      <${PhotoLayer} photo=${photo} />
      <div class="home-hero-body">
        <span class="home-eyebrow">${t('Career')}</span>
        <b class="home-title">${t('Tomorrow, 5:12. Your first bus.')}</b>
        <p class="career-pitch">${t('Begin as a trainee on a map you love. Learn its lines, win its people over, and one day put your own name on the depot door.')}</p>
        <div class="home-actions"><${Button} big kind="primary" icon="play" label="Begin a career" disabled=${!s.maps?.length} onClick=${() => setOpen(true)} /></div>
      </div>
      <${PhotoCredit} class="home-credit" photo=${photo} />
    </header>
    <div class="career-promises">
      ${[
        ['A roster from the real timetable', 'Early, late and night shifts cut out of the lines of your map, as long as you have time for.'],
        ['People who remember you', 'A tutor, a dispatcher, regulars at their stops, and a rival who would like you to fail.'],
        ['A company, if you want one', 'Buy a used bus, hire drivers, sign lines. Or stay at the wheel to the end: that is an ending too.'],
      ].map(([title, text]) => html`<section><h2>${t(title)}</h2><p>${t(text)}</p></section>`)}
    </div>
    <ol class="career-road">${CHAPTERS.map(([title, text], i) => html`<li><span class="num">${i + 1}</span><b>${t(title)}</b><p>${t(text)}</p></li>`)}</ol>
    ${open && html`<${NewCareer} onClose=${() => setOpen(false)} />`}`;
}

function NewCareer({ onClose }) {
  const s = useStore();
  const [map, setMap] = useState(s.choice?.map || s.maps[0]?.file);
  const [name, setName] = useState(s.config?.profile || '');
  const [difficulty, setDifficulty] = useState('normal');
  const [minutes, setMinutes] = useState('30');
  const [owner, setOwner] = useState(false);
  const [busy, setBusy] = useState(false);
  const begin = async () => {
    setBusy(true);
    try {
      const career = await call('career_new', { map, name: name.trim(), difficulty, minutes: Number(minutes), owner, date: fitDateToMap(s.choice.date, map) });
      set({ career });
      onClose();
    } catch (e) {
      toast(t(e.message), 'error');
      setBusy(false);
    }
  };
  return html`<${Dialog} title="Begin a career" onClose=${busy ? undefined : onClose} class="career-new" footer=${html`
      ${busy && html`<span class="row muted grow"><${Spinner} />${t('Reading the timetables…')}</span>`}
      <${Button} kind="primary" icon="play" label="Begin" disabled=${busy || !map || !name.trim()} onClick=${begin} />`}>
    <div class="stack">
      <div class="grid-2">
        <${Field} label="Your name"><${Input} value=${name} maxlength="40" onInput=${setName} /></${Field}>
        <${Field} label="Map"><${Select} raw value=${map} options=${(s.maps || []).map((m) => [m.file, m.friendly || m.name])} onChange=${setMap} /></${Field}>
      </div>
      <${Field} label="How demanding?">
        <div class="career-choices" role="radiogroup">${DIFFICULTIES.map(([id, title, text]) => html`<button type="button" role="radio" aria-checked=${difficulty === id} class=${'career-choice' + (difficulty === id ? ' on' : '')} onClick=${() => setDifficulty(id)}><b>${t(title)}</b><span>${t(text)}</span></button>`)}</div>
      </${Field}>
      <${Field} label="Length of a shift" help="You can change it later, and stop after any trip."><${Select} value=${minutes} options=${LENGTHS} onChange=${setMinutes} /></${Field}>
      <${Field} label="Where do you begin?"><${Segmented} value=${owner ? 'owner' : 'trainee'} options=${[['trainee', 'As a trainee'], ['owner', 'With my own company']]} onChange=${(v) => setOwner(v === 'owner')} /></${Field}>
    </div>
  </${Dialog}>`;
}

// --- today ------------------------------------------------------------------------------

/** The buses a shift can be driven with: the company's, or any for an employee. */
function ShiftBus({ c, bus, setBus }) {
  const s = useStore();
  const [picking, setPicking] = useState(false);
  if (c.firm?.buses.length) {
    return html`<${Select} raw value=${bus} options=${[['', t('A bus lent by the town')], ...fitBuses(c.firm, c.date).map((b) => [b.id, s.depot?.find((d) => d.id === b.depot_bus)?.name || b.model.name])]} onChange=${setBus} />`;
  }
  return html`<${Button} icon="bus" onClick=${() => setPicking(true)}><span class="ellipsis">${curBus() ? busName(curBus().file) : t('Choose a bus')}</span></${Button}>
    ${picking && html`<${BusPicker} onTake=${(b) => (choose(b), act('favourite', { bus: b.bus }))} onClose=${() => setPicking(false)} />`}`;
}

/** Take the bus of a shift: one of the company's, or the chosen model. Its part of the duty; null: there is none. */
function takeBus(c, id) {
  const owned = c.firm?.buses.find((b) => b.id === id);
  const kept = owned && S.depot?.find((d) => d.id === owned.depot_bus);
  return takeKept(kept, id, c.firm);
}

export function takeKept(kept, id, firm) {
  const file = kept ? kept.bus : S.choice.bus;
  const v = S.vehicles?.find((x) => busFile(x.file) === busFile(file || ''));
  if (!v || (id && !kept)) {
    toast(t(S.vehicles ? 'Choose a bus' : 'Reading the buses…'), S.vehicles ? 'error' : 'info');
    return null;
  }
  // (a bus lent by the town is none of the depot's)
  const lent = firm ? { paint: '', plate: '', number: '' } : {};
  choose({ bus: v.file, hof_manual: false, ...(kept ? { paint: kept.paint, plate: kept.plate, number: kept.number } : lent) });
  return kept ? { depot: kept.id } : {};
}

export async function drive(shift, day, done, own = {}) {
  const { choice, extra } = dutyOf(shift, day, done);
  choose(choice);
  // (another map had it fitted to its years; the roster is of the career's own date)
  if (S.choice.date !== choice.date) choose({ date: choice.date });
  await updateHof();
  return start({ ...extra, ...own });
}

async function driveShift(c, shift, bus, own) {
  const taken = takeBus(c, bus);
  if (!taken) return;
  if ((await act('go', { bus })) === undefined) return;
  if (!(await drive(shift, c.date, 0, { ...taken, ...own }))) await act('stand_down');
}

/** Back into the game after a break: from the first trip of the shift that is still to drive. */
async function resume(c, shift) {
  const taken = takeBus(c, c.active.bus);
  if (taken) await drive(shift, c.date, Math.min(c.active.trips.length, shift.leaves.length - 1), taken);
}

function Incident({ incident, cast }) {
  const [busy, setBusy] = useState(false);
  const open = incident.chosen == null;
  const answer = async (choice) => {
    setBusy(true);
    await act('answer', { choice });
    setBusy(false);
  };
  return html`<section class="career-incident">
    <${Says} note=${incident.note} cast=${cast}>
      ${open && html`<div class="row wrap">${incident.answers.map((a, i) => html`<${Button} disabled=${busy} onClick=${() => answer(i)}>${a.text || words({ kind: a.id, vars: incident.note.vars }, cast, t)}</${Button}>`)}</div>`}
    </${Says}>
    ${!open && incident.reply && (incident.reply.text || incident.reply.kind) && html`<div class="incident-reply">
      <b>${incident.answers[incident.chosen].text || words({ kind: incident.answers[incident.chosen].id, vars: incident.note.vars }, cast, t)}</b>
      <p>${words(incident.reply, cast, t, cash)}</p>
      <${Gain} icon="star" of="Reputation" value=${Number(incident.reply.vars?.reputation || 0)} />
      <${Gain} icon="balance" of="Money" value=${Number(incident.reply.vars?.money || 0)} show=${cash} />
    </div>`}
  </section>`;
}

const PARTS = [['punctuality', 'Punctuality'], ['smoothness', 'Smoothness'], ['safety', 'Safety'], ['passengers', 'Passengers'], ['tickets', 'Tickets']];

function DrivenTrip({ trip, view, onUnfair }) {
  return html`<div class=${'driven' + (trip.unfair ? ' unfair' : '')}>
    <b class=${'driven-mark ' + (trip.mark >= view.great ? 'great' : trip.mark >= view.good ? 'good' : '')}>${Math.round(trip.mark)}</b>
    <div class="grow" style="min-width:0">
      <div class="ellipsis">${trip.terminus}</div>
      <div class="driven-parts">${PARTS.filter(([k]) => trip.marks[k] != null).map(([k, label]) => html`<span title=${`${t(label)}: ${Math.round(trip.marks[k])}`}><i>${t(label)}</i><${Bar} value=${trip.marks[k]} /></span>`)}</div>
    </div>
    ${onUnfair && html`<${Button} small kind="ghost" label=${trip.unfair ? 'Count it after all' : 'That was unfair'} title="A trip spoilt by something that was not your doing does not have to count" onClick=${() => onUnfair(!trip.unfair)} />`}
  </div>`;
}

function Today({ view }) {
  const s = useStore();
  const c = view.career;
  const photo = usePhoto(true);
  const day = c.week.find((d) => d.date === c.date);
  const shift = c.active?.shift || day?.shift;
  const incident = c.active?.evening || day?.incident;
  const waiting = incident && incident.chosen == null;
  const first = (c.firm && fitBuses(c.firm, c.date)[0]?.id) || '';
  const [bus, setBus] = useState(first);
  const [busy, setBusy] = useState(false);
  const [ask, confirm] = useConfirm();
  useEffect(() => setBus(first), [first]);
  useEffect(() => {
    const v = !c.firm && c.favourite_bus && s.vehicles?.find((x) => busFile(x.file) === busFile(c.favourite_bus));
    if (v && s.choice.bus !== v.file) choose({ bus: v.file });
  }, [c.id, !!s.vehicles]);
  const running = s.poll.instances?.length > 0;
  const once = (f) => async () => {
    setBusy(true);
    try {
      await f();
    } finally {
      setBusy(false);
    }
  };
  const endDay = once(async () => {
    if (!c.active && shift && !c.firm && !(await ask({ title: 'Stay at home today?', text: 'Someone else has to drive your shift. The dispatcher will remember it.', yes: 'Stay at home' }))) return;
    const report = await act('end_day');
    if (report) set({ careerReport: report });
    if (S.career?.needs_week) await act('plan');
  });
  const trips = c.active?.trips || [];
  return html`<header class=${'home-hero career-hero' + (photo ? ' has-photo' : '')}>
      <${PhotoLayer} photo=${photo} />
      <div class="home-hero-body">
        <span class="home-eyebrow">${t('Chapter {n}: {title}', { n: c.chapter, title: t(CHAPTERS[c.chapter - 1][0]) })}</span>
        ${shift
          ? html`<div class="career-line"><${LineSign} line=${shift.line} big /><b class="home-title ellipsis">${shift.to}</b></div>
              <div class="career-pitch">${[longDate(c.date), `${t(KINDS[shift.kind] || KINDS.day)}, ${clockTime(shift.start / 60, s.settings?.time_format)} - ${clockTime(shift.end / 60, s.settings?.time_format)}`, t(shift.trips === 1 ? '1 trip, {km} km' : '{n} trips, {km} km', { n: shift.trips, km: Math.round(shift.km) })].join(' | ')}</div>
              ${day?.goal && html`<div class="career-goal"><${Icon} name="badge" size=${17} />${t(GOALS[day.goal.id])}</div>`}`
          : html`<b class="home-title">${t('A day of rest')}</b>
              <p class="career-pitch">${t('{date}. The buses run without you today. If you miss them already, take a shift from the roster below.', { date: longDate(c.date) })}</p>`}
        <div class="home-actions">
          ${c.active
            ? html`<${Button} big kind="primary" icon="stop" label="End the day" disabled=${busy || running || waiting || !trips.length} onClick=${endDay} />
                <span class="career-duty">${running ? t('You are on duty. Your trips appear here when you leave the game.') : trips.length ? t('{n} of {all} trips driven', { n: trips.length, all: shift.trips }) : t('No trip finished yet.')}</span>
                ${!running && html`<${Button} icon="play" label="Drive on" disabled=${busy} onClick=${once(() => resume(c, shift))} />`}
                ${!running && !trips.length && html`<${Button} label="Put the shift back" disabled=${busy} onClick=${once(() => act('stand_down'))} />`}`
            : shift
              ? html`<${Button} big kind="primary" icon="play" label="Start the shift" disabled=${busy || waiting || !s.vehicles} onClick=${once(() => driveShift(c, shift, bus))} />
                  ${bus && html`<${Button} big icon="person" label="From the depot" title="Walk to your bus, get in and drive out of the gate into your shift" disabled=${busy || waiting || !s.vehicles} onClick=${once(() => driveShift(c, shift, bus, { from_depot: true }))} />`}
                  <${ShiftBus} c=${c} bus=${bus} setBus=${setBus} />
                  <${Button} label=${c.firm ? 'Leave today to the drivers' : 'Stay at home'} disabled=${busy || waiting} onClick=${endDay} />`
              : html`<${Button} big kind="primary" icon="right" label="Go on to tomorrow" disabled=${busy} onClick=${endDay} />`}
        </div>
      </div>
      <${PhotoCredit} class="home-credit" photo=${photo} />
    </header>
    ${incident && html`<${Incident} key=${incident.note.kind + c.date} incident=${incident} cast=${c.cast} />`}
    ${trips.length > 0 && html`<${Card} title="Driven today"><div class="stack" style="gap:10px">${trips.map((x) => html`<${DrivenTrip} key=${x.time} trip=${x} view=${view} onUnfair=${(on) => act('unfair', { time: x.time, on })} />`)}</div></${Card}>`}
    ${confirm}`;
}

// --- the week ---------------------------------------------------------------------------

function Week({ c }) {
  const s = useStore();
  const [open, setOpen] = useState(null);
  const day = c.week.find((d) => d.date === open);
  const format = s.settings?.time_format;
  const free = c.swaps === 0;
  return html`<${Card} title="Your roster" hint=${c.firm ? '' : free ? 'One swap this week is on the house' : 'More swaps cost the dispatcher\'s patience'}>
    <div class="career-week">
      ${c.week.map((d) => {
        const date = new Date(d.date + 'T12:00:00');
        const locked = d.done || d.date < c.date || !!c.active || d.date === c.answered || !d.others.length;
        return html`<button type="button" key=${d.date} class=${'week-day' + (d.date === c.date ? ' today' : '') + (d.done ? ' done' : '')} disabled=${locked} onClick=${() => setOpen(d.date)} title=${locked ? '' : t('Swap this day')}>
          <span class="week-name">${date.toLocaleDateString(language(), { weekday: 'long', day: 'numeric' })}</span>
          ${d.shift
            ? html`<${LineSign} line=${d.shift.line} /><span class="week-to"><span class="ellipsis">${d.shift.to}</span><small>${t(KINDS[d.shift.kind] || KINDS.day)}${d.overtime && ` | ${t('Overtime')}`}</small></span><span class="num">${clockTime(d.shift.start / 60, format)} - ${clockTime(d.shift.end / 60, format)}</span>`
            : html`<span></span><span class="week-to">${t('Rest')}</span><span></span>`}
          <b class="num week-mark">${d.mark != null ? Math.round(d.mark) : ''}</b>
          ${locked ? html`<span></span>` : html`<${Icon} name="edit" size=${15} />`}
        </button>`;
      })}
    </div>
    ${day && html`<${Dialog} title=${day.shift ? 'Swap this day' : 'Work on a day of rest'} onClose=${() => setOpen(null)}>
      <div class="stack" style="gap:8px">
        ${!day.shift && html`<p class="dim">${t('Overtime is paid a quarter more, and the dispatcher will thank you for it.')}</p>`}
        ${day.others.map((o, i) => html`<div class="list-item" role="button" tabindex="0" onKeyDown=${pressed} onClick=${async () => (await act('swap', { date: day.date, choice: i })) !== undefined && setOpen(null)}>
          <${LineSign} line=${o.line} />
          <div class="grow" style="min-width:0"><div class="title ellipsis">${o.from} - ${o.to}</div><div class="sub">${t(KINDS[o.kind] || KINDS.day)}, ${clockTime(o.start / 60, format)} - ${clockTime(o.end / 60, format)}</div></div>
          <${Icon} name="right" size=${18} />
        </div>`)}
      </div>
    </${Dialog}>`}
  </${Card}>`;
}

// --- beside it: the chapter, the people, the lines ------------------------------------

function Chapter({ view, onFound }) {
  const c = view.career;
  const [title, text] = CHAPTERS[c.chapter - 1];
  return html`<section class="home-card career-chapter">
    <span class="muted small">${t('Chapter {n}', { n: c.chapter })} / ${CHAPTERS.length}</span>
    <h2>${t(title)}</h2>
    <p class="dim">${t(text)}</p>
    ${view.progress.filter((p) => p.id !== 'found').map((p) => html`<div class="chapter-step"><div class="row"><span class="grow">${t(STEPS[p.id])}</span><b class="num">${p.need > 1 ? `${p.have} / ${p.need}` : p.have >= p.need ? html`<${Icon} name="check" size=${16} />` : '-'}</b></div><${Bar} value=${p.have} max=${p.need} /></div>`)}
    ${view.can_found && html`<${Button} kind="primary" icon="garage" label="Found your company" onClick=${onFound} />`}
    ${view.endings.filter((e) => e !== c.ending).map((e) => html`<${Ending} id=${e} />`)}
    ${c.ending && html`<${Tag} kind="accent">${t(ENDINGS[c.ending][0])}</${Tag}>`}
  </section>`;
}

function Ending({ id }) {
  const [ask, confirm] = useConfirm();
  const [title, text] = ENDINGS[id];
  return html`<${Button} kind="primary" icon="star" label=${title} onClick=${async () => (await ask({ title, text: [text, 'The career goes on afterwards, as freely as you like.'], yes: 'This is my ending' })) && act('finish', { ending: id })} />${confirm}`;
}

function Lines({ c }) {
  const known = knownLines(c);
  if (!known.length) return null;
  const home = c.lines.filter((l) => l.map === c.map).map((l) => [l.line, l.line]);
  return html`<section class="home-card">
    <h2>${t('Your name on the lines')}</h2>
    ${known.map(([line, r, k]) => html`<div class="line-fame" key=${k}><${LineSign} line=${line} /><${Bar} value=${r} /><span class="num">${r}</span></div>`)}
    ${c.chapter >= 3 && html`<${Field} label="Your own line"><${Select} raw value=${c.own_line} options=${home} placeholder="Choose a line" onChange=${(line) => act('line', { line })} /></${Field}>`}
  </section>`;
}

function Regulars({ c }) {
  const all = closeRegulars(c);
  if (!all.length) return null;
  return html`<section class="home-card">
    <h2>${t('Your regulars')}</h2>
    ${all.map((r) => html`<div class="regular"><span class="avatar">${initials(r.name)}</span><div class="grow" style="min-width:0"><b class="ellipsis">${r.name}</b><span class="ellipsis">${r.stop}</span></div><span class="hearts" title=${t('{n} trips together', { n: r.friend })}>${[1, 3, 6, 10].map((n) => html`<i class=${r.friend >= n ? 'on' : ''}></i>`)}</span></div>`)}
  </section>`;
}

function Mail({ c }) {
  const [n, setN] = useState(4);
  const unread = c.inbox.some((m) => !m.read);
  useEffect(() => {
    if (!unread) return;
    const id = setTimeout(() => act('read'), 4000);
    return () => clearTimeout(id);
  }, [unread]);
  return html`<${Card} title="Messages">
    <div class="stack" style="gap:14px">${c.inbox.slice(0, n).map((m) => html`<div key=${m.id} class=${'mail' + (m.read ? '' : ' new')}><${Says} note=${m.note} cast=${c.cast} /></div>`)}</div>
    ${c.inbox.length > n && html`<${Button} kind="ghost" label="Show older messages" onClick=${() => setN(n + 10)} />`}
  </${Card}>`;
}

// --- the evening's report ---------------------------------------------------------------

function ReportDialog({ report, view, onClose }) {
  const c = view.career;
  const total = report.entries.reduce((a, e) => a + e.amount, 0);
  const grade = report.mark != null && gradeOf(report.mark, view.good, view.great);
  return html`<${Dialog} title=${longDate(report.date)} onClose=${onClose} class="career-report" footer=${html`<${Button} kind="primary" label="Good night" onClick=${onClose} />`}>
    <div class="stack">
      ${report.chapter && html`<div class="chapter-up"><span>${t('Chapter {n}', { n: report.chapter })}</span><b>${t(CHAPTERS[report.chapter - 1][0])}</b><p>${t(CHAPTERS[report.chapter - 1][1])}</p></div>`}
      ${report.mark != null && html`<div class="report-top">
        <div class=${'report-mark ' + (report.mark >= view.great ? 'great' : report.mark >= view.good ? 'good' : '')}><b class="num">${Math.round(report.mark)}</b><span>${t(grade)}</span></div>
        <div class="report-gains">
          <div><b class="num">${cash(total)}</b><span>${t('Earned today')}</span></div>
          <div class="row wrap"><${Gain} icon="star" of="Reputation" value=${report.reputation} /><${Gain} icon="person" of="The dispatcher's trust" value=${report.trust} /></div>
          <div class=${'report-goal' + (report.goal_met ? ' met' : '')}><${Icon} name=${report.goal_met ? 'check' : 'badge'} size=${16} />${t(GOALS[report.goal.id])}</div>
        </div>
      </div>`}
      ${report.word && html`<${Says} note=${report.word} cast=${c.cast} />`}
      ${report.trips.length > 0 && html`<div class="stack" style="gap:10px">${report.trips.map((x) => html`<${DrivenTrip} trip=${x} view=${view} />`)}</div>`}
      ${report.entries.length > 0 && html`<${Entries} list=${report.entries} />`}
      ${report.fleet?.trips > 0 && html`<${Notice} icon="users">${t('Meanwhile your drivers made {n} trips: {earned} earned, {spent} spent.', { n: report.fleet.trips, earned: cash(report.fleet.earned), spent: cash(report.fleet.spent) })}</${Notice}>`}
      ${report.mark == null && !report.word && !report.fleet?.trips && html`<p class="dim">${t('A quiet day. Tomorrow the board has a line for you again.')}</p>`}
    </div>
  </${Dialog}>`;
}

export const Entries = ({ list }) => html`<div class="career-entries">${list.map((e) => html`<div><span>${t(ENTRIES[e.kind] || e.kind)}${e.about && html` <i>${e.about}</i>`}</span><b class=${'num ' + (e.amount < 0 ? 'down' : 'up')}>${cash(e.amount)}</b></div>`)}</div>`;

// --- the journal and the settings of the career ---------------------------------------

function Journal({ view }) {
  const c = view.career;
  const [ask, confirm] = useConfirm();
  const [map, setMap] = useState('');
  const n = c.stats;
  const stats = [[n.shifts, 'Shifts driven'], [n.trips, 'Trips'], [n.great_trips, 'First class trips'], [Math.round(n.metres / 1000), 'Kilometres'], [n.contracts_kept, 'Contracts kept'], [cash(n.earned), 'Earned in all']];
  return html`<div class="stack">
    <div class="home-stats career-stats">${stats.map(([v, label]) => html`<div class="home-stat"><div><b class="num">${v}</b><span>${t(label)}</span></div></div>`)}</div>
    <div class="career-two">
      <${Card} title="Your days">${c.reports.length
        ? html`<div class="stack" style="gap:2px">${c.reports.slice(0, 40).map((r) => html`<div class="list-item" role="button" tabindex="0" onKeyDown=${pressed} onClick=${() => set({ careerReport: r })}>${r.shift ? html`<${LineSign} line=${r.shift.line} />` : html`<${Icon} name="home" />`}<div class="grow">${longDate(r.date)}</div><b class="num">${r.mark != null ? Math.round(r.mark) : '-'}</b></div>`)}</div>`
        : html`<${Empty} icon="history" text="Your days are written down here." />`}</${Card}>
      <${Card} title="This career">
        <div class="stack">
          <${Field} label="Length of a shift" help="From the next roster on."><${Select} value=${LENGTHS.some(([v]) => Number(v) === c.minutes) ? String(c.minutes) : '30'} options=${LENGTHS} onChange=${(m) => act('minutes', { minutes: Number(m) })} /></${Field}>
          <${Field} label="Work on another map" help="What you learnt here stays with you."><div class="row"><${Select} raw value=${map} options=${(S.maps || []).filter((m) => m.file !== c.map).map((m) => [m.file, m.friendly || m.name])} placeholder="Choose a map" onChange=${setMap} /><${Button} label="Move there" disabled=${!map || !!c.active} onClick=${async () => (await act('move', { map })) !== undefined && setMap('')} /></div></${Field}>
          <div class="row wrap">
            <${Button} icon="history" label="Take the last day back" disabled=${!view.can_take_back} onClick=${async () => (await ask({ title: 'Take the last day back', text: longDate(c.reports[0].date), yes: 'Take the last day back' })) && act('take_back')} />
            <${Button} kind="danger" icon="trash" label="End this career" onClick=${async () => (await ask({ title: 'End this career', text: 'The page goes back to its beginning. The career file is kept beside the new one, as career-previous.json, and your buses stay in the depot.', yes: 'End this career', danger: true })) && act('abandon')} />
          </div>
        </div>
      </${Card}>
    </div>
    ${confirm}
  </div>`;
}

export function CareerPage() {
  const s = useStore();
  const [tab, setTab] = useState('today');
  const [founding, setFounding] = useState(false);
  const view = s.career;
  const running = s.poll.instances?.length || 0;
  useEffect(() => {
    loadCareer();
    if (!S.depot) loadDepot();
  }, [running]);
  const c = view?.career;
  useEffect(() => {
    if (!c?.active) return;
    const id = setInterval(loadCareer, 20000);
    return () => clearInterval(id);
  }, [!!c?.active]);
  const error = s.errors.career && html`<${Notice} kind="danger">${t(s.errors.career)}</${Notice}>`;
  if (view === undefined && !error) return html`<div class="splash"><${Spinner} /></div>`;
  if (!view) return html`<h1 class="sr-only">${t('Career')}</h1>${error}<${Begin} />`;
  countIn(view.prices);
  const tabs = [['today', 'Today'], ...(c.firm ? [['office', 'Office']] : []), ['journal', 'Journal']];
  const shown = tabs.some(([id]) => id === tab) ? tab : 'today';
  return html`<div class="career">
    <div class="career-head">
      <h1 class="sr-only">${t('Career')}</h1>
      <${Tabs} value=${shown} options=${tabs} onChange=${setTab} />
      <div class="grow"></div>
      <span class="career-fact" title=${t('Map')}><${Icon} name="map" size=${17} />${mapName(c.map)}</span>
      <span class="career-fact" title=${t("The dispatcher's trust")}><${Icon} name="person" size=${17} /><b class="num">${c.trust}</b></span>
      <span class=${'career-fact cash' + (c.money < 0 ? ' down' : '')} title=${t('Money')}><b class="num">${cash(c.money)}</b></span>
    </div>
    ${error}
    ${shown === 'today' && html`<${Today} view=${view} />
      <div class="home-grid">
        <div class="home-main"><${Week} c=${c} /><${Mail} c=${c} /></div>
        <aside class="home-side"><${Chapter} view=${view} onFound=${() => setFounding(true)} /><${Lines} c=${c} /><${Regulars} c=${c} /></aside>
      </div>`}
    ${shown === 'office' && html`<${Office} view=${view} />`}
    ${shown === 'journal' && html`<${Journal} view=${view} />`}
    ${founding && html`<${FoundCompany} onClose=${() => setFounding(false)} />`}
    ${s.careerReport && html`<${ReportDialog} report=${s.careerReport} view=${view} onClose=${() => set({ careerReport: null })} />`}
  </div>`;
}
