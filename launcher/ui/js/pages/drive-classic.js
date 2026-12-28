import { html, useState, useEffect, useRef } from '../../vendor/preact-htm.js';
import { useStore, set, remembered, remember, toast } from '../store.js';
import { t, clockTime, longDate, language } from '../i18n.js';
import { Icon } from '../icons.js';
import { Button, Notice, useConfirm } from '../ui.js';
import { choose, curMap, curBus, curLine, curTour, pickedTrip, start, loadSituations, weatherName, mapName, noServerBus, askJoined, transportRefusal, serverFleetSelection, canPreviewBus } from '../data.js';
import { call } from '../api.js';
import { BusPreview } from '../preview.js';
import { BusList, BusOptions, SetvarButton, SetvarField, withoutMaker } from './bus-list.js';
import { DayStep } from './drive-day.js';
import { DutyStep, DutyStage } from './drive-duty.js';
import { depotRun, tripAt, hms, entryName } from './drive.js';
import { NameDialog } from './depot.js';

const STEPS = [['bus', 'Bus'], ['day', 'Day & weather'], ['duty', 'Map & duty']];

/** The game left `laststn.osn` on this map: a duty is still in progress and starting a new one
 * would lose it unless the player saved. Offer Continue first in that case (#3180). */
export const continueIsPrimary = (situations) => (situations || []).some((x) => x.name === 'Last situation');

export function ClassicDrive() {
  const s = useStore();
  const c = s.choice;
  const [step, setStep] = useState(() => (STEPS.some(([id]) => id === remembered('drive-step', 'bus')) ? remembered('drive-step', 'bus') : 'bus'));
  useEffect(() => {
    askJoined();
  }, [c?.lan_mode, c?.lan_addr]);
  if (!c) return null;
  const go = (id) => {
    setStep(id);
    remember('drive-step', id);
  };
  return html`<div class="classic-drive">
    <h1 class="sr-only">${t('Drive')}</h1>
    <section class="drive-panel">
      <nav class="drive-steps" role="tablist">
        ${STEPS.map(([id, label], i) => html`<button type="button" role="tab" aria-selected=${step === id} class=${'drive-step' + (step === id ? ' on' : '')} onClick=${() => go(id)}>
          <span class="n">${i + 1}</span><span class="ellipsis">${t(label)}</span>
        </button>`)}
      </nav>
      ${s.errors.maps && html`<div class="drive-note"><${Notice} kind="danger">${s.errors.maps}</${Notice}></div>`}
      <div class=${'drive-panel-body step-' + step} key=${step}>
        ${step === 'bus' ? html`<${BusList} /><${BusOptions} />` : step === 'day' ? html`<${DayStep} />` : html`<${DutyStep} />`}
      </div>
    </section>
    <div class="drive-stage">${step === 'duty' ? html`<${DutyStage} />` : html`<${BusStage} />`}</div>
    <${StartBar} step=${step} go=${go} />
  </div>`;
}

export function BusStage() {
  const s = useStore();
  const c = s.choice;
  const v = curBus();
  if (!v) return html`<div class="stage-empty"><${Icon} name="bus" size=${40} /></div>`;
  return html`<div class="bus-stage">
    ${!canPreviewBus(v, c.paint) ? html`<div class="stage-empty"><${Icon} name="bus" size=${40} /><span>${t('Server bus: preview is available after verified download')}</span></div>` : html`<${BusPreview} class="stage" variables=${v.variables} editor=${SetvarField} look=${{ bus: v.file, paint: c.paint, setvars: c.setvars, map: c.map, weather: c.weather, time: c.time, date: c.date }} />`}
    <div class="stage-caption">
      <b>${withoutMaker(v.name, v.manufacturer)}</b>
      <span>${[v.manufacturer, c.paint || v.default_paint].filter(Boolean).join(' | ')}</span>
    </div>
  </div>`;
}

/** The start bar of Drive: the duty in short, Continue and Start. `actionsOnly` leaves out the
 * summary (the Home page shows its own over the photo). */
export function StartBar({ step, go, actionsOnly }) {
  const s = useStore();
  const c = s.choice;
  const m = curMap();
  const v = curBus();
  const line = curLine();
  const tour = curTour();
  const [busy, setBusy] = useState(false);
  const [ask, dialog] = useConfirm();
  // a start while a game runs asks for a second click within 6 s (its window may be behind
  // this one), as the game's own launcher did
  const [armed, setArmed] = useState(0);
  useEffect(() => {
    if (!armed) return;
    const id = setTimeout(() => setArmed(0), 6000);
    return () => clearTimeout(id);
  }, [armed]);
  const trip = tour && !c.free ? (pickedTrip() != null ? tour.trips.find((x) => x.index === pickedTrip()) : tour.trips[tripAt(tour, c.time * 60)]) : null;
  const joined = c.lan_mode === 'join';
  const resumeFirst = !joined && continueIsPrimary(s.situations);
  const refusal = transportRefusal(m, v);
  const ready = m && v && (c.free || (line && tour)) && !noServerBus() && !refusal;
  const running = s.poll.instances?.length || 0;
  const another = running > 0 && armed > 0;
  const next = STEPS.findIndex(([id]) => id === step) + 1;
  const launch = async (extra) => {
    if (running > 0 && !armed) {
      setArmed(Date.now());
      toast(t('A game is running already (its window may be behind this one - see Running games). Click again to start another one anyway.'), 'error');
      return;
    }
    setArmed(0);
    setBusy(true);
    try {
      if (c.lan_mode === 'join') {
        // A previously saved server response may lack the new fleet metadata.
        // Re-query before deciding whether an authenticated download is needed.
        await askJoined({ refresh: true });
      }
      if (serverFleetSelection()) {
        const approved = await ask({
          title: t('Download server vehicle'),
          text: t('The selected bus or repaint may need files from this server. Matching local files are reused; other files are checked and cached for this session without replacing your installed mods. Continue?'),
          yes: t('Download and join'),
        });
        if (!approved) return;
        extra = { ...extra, __fleetApproved: true };
      }
      await start(extra);
    } finally { setBusy(false); }
  };
  const entry = m && c.entry >= 0 ? m.entry_points[c.entry] : null;
  const where = joined && c.lan_map ? mapName(c.lan_map.replace(/\\/g, '/')) : m ? m.friendly || m.name : '';
  const when = joined ? `${c.lan_server?.time || ''} ${t("(the server's clock)")}` : `${clockTime(c.time, s.settings?.time_format)}, ${longDate(c.date)}`;
  // (and the trip the duty begins with: when it runs and how long it is, as the game's own launcher said)
  const service = c.free ? t('Free drive') : [line && `${t('Line')} ${line.name}`, tour && `${t('Tour')} ${tour.number}`, trip && `${hms(trip.departure)} - ${hms(trip.arrival)}`, trip?.km > 0 && `${trip.km.toFixed(1)} km`].filter(Boolean).join(' | ');
  const place = entry && t('starting at {place}', { place: entryName(entry) });
  // (whole in the tooltip: a narrow bar cuts the lines off)
  const title = `${v ? withoutMaker(v.name, v.manufacturer) : t('No bus is installed.')}${service ? ` | ${service}` : ''}`;
  const sub = [when, joined ? c.lan_server?.weather || t("the map's (the server's)") : weatherName(c.weather, s.weather), where, place].filter(Boolean).join(' | ');
  const actions = html`<div class="bar-actions">
      ${running > 0 && html`<a class="small" onClick=${() => set({ page: 'games' })}>${t('{n} game(s) running', { n: running })}</a>`}
      <${Continue} go=${launch} busy=${busy} primary=${resumeFirst} />
      ${!actionsOnly && next < STEPS.length && html`<${Button} big onClick=${() => go(STEPS[next][0])}>${t('Next:')} ${t(STEPS[next][1])}<${Icon} name="right" /></${Button}>`}
      <${Button} kind=${resumeFirst ? '' : 'primary'} big icon="play" disabled=${!ready || busy} onClick=${() => launch()}>
        ${busy ? t('Starting…') : another ? t('Start another game') : joined ? t('Join and drive') : c.lan_mode === 'host' ? t('Host and drive') : c.free ? t('Start driving') : t('Start the duty')}
      </${Button}>
    </div>`;
  if (actionsOnly) return html`${actions}${dialog}`;
  return html`<div class="drive-bar">
    ${trip && !depotRun(trip)
      ? html`<div class="sign"><span class="no">${trip.line}</span><span class="to">${trip.terminus}</span></div>`
      : html`<div class="sign icon"><${Icon} name=${c.free ? 'route' : 'bus'} /></div>`}
    <div class="what">
      <b class="ellipsis" title=${title}>${title}</b>
      <span class="ellipsis" title=${sub}>${sub}</span>
      ${refusal && html`<span class="ellipsis" style="color:var(--warn)" title=${refusal}>${refusal}</span>`}
      ${v?.missing_packs?.length > 0 && html`<span class="ellipsis" style="color:var(--warn)" title=${v.missing_packs.join(', ')}>${t('Parts of this bus come from packs that are not installed: {packs}', { packs: v.missing_packs.join(', ') })}</span>`}
    </div>
    <${SetvarButton} />
    ${actions}
  </div>${dialog}`;
}

function Continue({ go, busy, primary }) {
  const s = useStore();
  const [open, setOpen] = useState(false);
  const [ask, dialog] = useConfirm();
  const [naming, setNaming] = useState(null);
  const box = useRef();
  useEffect(() => {
    loadSituations();
  }, []);
  useEffect(() => {
    if (!open) return;
    const out = (e) => !box.current?.contains(e.target) && setOpen(false);
    document.addEventListener('mousedown', out);
    return () => document.removeEventListener('mousedown', out);
  }, [open]);
  if (!s.situations?.length || s.choice.lan_mode === 'join') return null;
  const remove = async (e, x) => {
    e.stopPropagation();
    if (!(await ask({ title: 'Delete the save', text: t('Delete "{name}"? It cannot be brought back.', { name: t(x.name) }), yes: 'Delete', danger: true }))) return;
    try {
      await call('delete_situation', { map: s.choice.map, file: x.file });
    } catch (err) {
      toast(t(err.message), 'error');
    }
    loadSituations();
  };
  const rename = async (to) => {
    const x = naming;
    setNaming(null);
    try {
      if (!(await call('rename_situation', { map: s.choice.map, file: x.file, name: to }))) toast(t('Nothing found'), 'error');
    } catch (err) {
      toast(t(err.message), 'error');
    }
    loadSituations();
  };
  return html`<div class="menu-box" ref=${box}>
    <${Button} big kind=${primary ? 'primary' : ''} icon="history" label="Continue" onClick=${() => setOpen(!open)} />
    ${open && html`<div class="menu up">
      ${s.situations.map((x) => html`<div class="menu-item" role="button" tabindex="0" aria-disabled=${busy} onClick=${() => !busy && (setOpen(false), go({ situation: x.file }))} onKeyDown=${(e) => e.target === e.currentTarget && (e.key === 'Enter' || e.key === ' ') && !busy && (e.preventDefault(), setOpen(false), go({ situation: x.file }))}>
        <${Icon} name="play" size=${16} />
        <span class="grow"><b class="ellipsis">${t(x.name)}</b><span class="muted small">${new Date(x.saved * 1000).toLocaleString(language())}</span></span>
        ${x.slot && x.editable && html`<${Button} kind="ghost" small icon="edit" title="Rename the save" disabled=${busy} onClick=${(e) => (e.stopPropagation(), setNaming(x))} />`}
        ${x.editable && html`<${Button} kind="ghost" small icon="trash" title="Delete" onClick=${(e) => remove(e, x)} />`}
      </div>`)}
    </div>`}
    ${dialog}
    ${naming && html`<${NameDialog} title="Rename the save" label="Name" placeholder="" value=${naming.name} onSave=${rename} onClose=${() => setNaming(null)} />`}
  </div>`;
}
