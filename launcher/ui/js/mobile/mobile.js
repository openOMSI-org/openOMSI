import { CabinTemperatureOption } from '../pages/drive-day.js';
// The launcher on a phone: a layout of its own for a landscape phone and a finger, on the
// same data and commands as the desktop launcher. A rail of icons on the left; Drive is the
// bus turning on the left half with the Start button over it, and the duty as a list of rows
// on the right, each opening a full-screen sheet to choose from.

import { html, useState, useEffect } from '../../vendor/preact-htm.js';
import { S, useStore, set } from '../store.js';
import { t, clockTime, longDate } from '../i18n.js';
import { Icon } from '../icons.js';
import { Spinner, Toggle, Slider, useConfirm } from '../ui.js';
import { BusPreview } from '../preview.js';
import { LineBadge, RouteMap } from '../routemap.js';
import { tourId, choose, curMap, curBus, curLine, curTour, pickedTrip, realTime, realDate, start, weatherName, weatherOfItsOwn, askJoined, noServerBus, mapName, serverBuses, busFile, transportRefusal, serverFleetSelection } from '../data.js';
import { hms, mapPicture, tripAt, depotRun, pickTrip, lineMatches, findTours, chooseLine, chooseTour, setSeason, localNow, SEASONS, PHASES, TripEnds, tripTime, weatherFacts, entryName } from '../pages/drive.js';
import { LineTabs } from '../pages/drive-duty.js';
import { RandomDuty } from '../pages/random-duty.js';
import { RosterButton } from '../pages/roster.js';
import { dutyColor } from '../pages/network-view.js';
import { lineChoice, isChosen } from '../pages/tour-lists.js';
import { Setvars } from '../pages/bus-list.js';
import { MultiplayerPage } from '../pages/multiplayer.js';
import { DriveMode } from '../pages/drive-mode.js';
import { FriendsPage } from '../pages/friends.js';
import { ProfilePage } from '../pages/profile.js';
import { ModsPage } from '../pages/mods.js';
import { ModSetOffer } from '../pages/mod-sets.js';
import { TroubleshootPage, problems } from '../pages/troubleshoot.js';
import { SettingsPage } from '../pages/settings.js';
import { ControlsPage } from '../pages/controls.js';
import { continueIsPrimary } from '../pages/drive-classic.js';
import { GamesPage } from '../pages/games.js';
import { TutorialsPage } from '../pages/tutorials.js';
import { SetupPage } from '../pages/setup.js';
import { AutoSetupOffer } from '../pages/auto-setup.js';
import { AddonsPage } from '../pages/addons.js';
import { PluginsPage } from '../pages/plugins.js';
import { DepotPage } from '../pages/depot.js';
import { CareerPage } from '../pages/career.js';
import { CompaniesPage } from '../pages/companies.js';
import { TimetablePage } from '../pages/timetable.js';

const TABS = [
  ['drive', 'Drive', 'bus'],
  ['multiplayer', 'Servers', 'globe'],
  ['profile', 'Profile', 'user'],
  ['mods', 'Mods', 'puzzle'],
  ['settings', 'Settings', 'sliders'],
  ['more', 'More', 'help'],
];

const MORE = ['friends', 'games', 'tutorials', 'setup', 'addons', 'plugins', 'troubleshoot', 'depot', 'career', 'companies', 'timetable'];
// the timetable editor's three columns fit a tablet, not a phone
const wide = () => innerWidth >= 1000;

export function MobileApp() {
  const s = useStore();
  // (the keys and the game controllers open from Settings, #2308: they fell back to Drive)
  const page = TABS.some((x) => x[0] === s.page) || s.page === 'controls' || MORE.includes(s.page) ? s.page : 'drive';
  const Body = { drive: MobileDrive, multiplayer: MultiplayerPage, profile: ProfilePage, mods: ModsPage, troubleshoot: TroubleshootPage, settings: SettingsPage, more: More, games: GamesPage, tutorials: TutorialsPage, setup: SetupPage, controls: ControlsPage, addons: AddonsPage, plugins: PluginsPage, depot: DepotPage, friends: FriendsPage, career: CareerPage, companies: CompaniesPage, timetable: TimetablePage }[page];
  const running = s.poll.instances?.length || 0;
  return html`<div class="m-shell">
    <nav class="m-rail">
      ${TABS.map(([id, label, icon]) => html`<button class=${'m-tab' + (page === id || (id === 'more' && MORE.includes(page)) || (id === 'settings' && page === 'controls') ? ' on' : '')} onClick=${() => set({ page: id })}>
        <${Icon} name=${icon} size=${22} /><span>${t(label)}</span>${id === 'more' && running > 0 && html`<i class="m-dot"></i>`}
      </button>`)}
    </nav>
    <main class=${'m-main' + (page === 'drive' || page === 'timetable' ? ' m-flush' : page === 'career' ? ' page-career' : '')}>${html`<${Body} />`}</main>
  </div>`;
}

function More() {
  const s = useStore();
  const running = s.poll.instances?.length || 0;
  const item = (id, label, icon, note) => html`<button class="m-row" onClick=${() => set({ page: id })}>
    <span class="m-row-icon"><${Icon} name=${icon} /></span><span class="m-row-label">${t(label)}</span>${note && html`<span class="m-row-value">${note}</span>`}<${Icon} name="right" />
  </button>`;
  return html`<div class="m-page">
    <h1 class="m-title">${t('More')}</h1>
    <div class="m-group">
      ${item('career', 'Career', 'badge')}
      ${item('friends', 'Friends', 'users', s.friends?.list?.asks.length ? String(s.friends.list.asks.length) : null)}
      ${item('depot', 'Depot', 'garage')}
      ${item('companies', 'Companies', 'building', s.companyNotices?.length ? String(s.companyNotices.length) : null)}
      ${item('games', 'Running games', 'gamepad', running ? String(running) : null)}
      ${item('troubleshoot', 'Troubleshooting', 'alert', problems(s).length ? String(problems(s).length) : null)}
      ${item('tutorials', 'Tutorials', 'book')}
      ${item('setup', 'Setup', 'folder')}
      ${item('addons', 'Add-ons', 'box')}
      ${wide() && item('timetable', 'Timetable', 'clock')}
      ${item('plugins', 'Plugins', 'power')}
    </div>
    <p class="m-foot">openOMSI ${s.boot?.version || ''}</p>
  </div>`;
}

// --- Drive ---------------------------------------------------------------------------------

function MobileDrive() {
  const s = useStore();
  const [ask, consent] = useConfirm();
  const [sheet, setSheet] = useState(null);
  const [busy, setBusy] = useState(false);
  const c = s.choice;
  useEffect(() => {
    askJoined();
  }, [c?.lan_mode, c?.lan_addr]);
  if (!c) return null;
  const joined = c.lan_mode === 'join';
  const resumeFirst = !joined && continueIsPrimary(s.situations);
  const lastSituation = resumeFirst ? s.situations.find((x) => x.name === 'Last situation') : null;
  const srv = c.lan_server || {};
  const m = curMap();
  const v = curBus();
  const line = curLine();
  const tour = curTour();
  const trips = tour?.trips || [];
  const picked = pickedTrip();
  const trip = c.free ? null : picked != null ? trips.find((x) => x.index === picked) : trips[tripAt(tour || { trips: [] }, c.time * 60)];
  const ready = m && v && (c.free || (line && tour)) && !noServerBus() && !transportRefusal(m, v);
  const mapLabel = joined && c.lan_map ? mapName(c.lan_map.replace(/\\/g, '/')) : m ? m.friendly || m.name : '-';
  const go = async (extra) => {
    setBusy(true);
    try {
      if (c.lan_mode === 'join') await askJoined({ refresh: true });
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
  const row = (id, icon, label, value, sub, locked) => html`<button class="m-row" disabled=${locked} onClick=${() => !locked && setSheet(id)}>
    <span class="m-row-icon"><${Icon} name=${icon} /></span>
    <span class="m-row-label">${t(label)}${sub && html`<small>${sub}</small>`}</span>
    <span class="m-row-value">${value}</span>${!locked && html`<${Icon} name="right" />`}
  </button>`;
  return html`<div class="m-drive">
    ${consent}
    <section class="m-stage">
      ${v ? html`<${BusPreview} class="m-preview" look=${{ bus: v.file, paint: c.paint, setvars: c.setvars, map: c.map, weather: c.weather, time: c.time, date: c.date }} />` : html`<div class="viewer m-preview"><div class="state"><${Spinner} /></div></div>`}
      <div class="m-chips">
        <button class="m-chip" disabled=${joined} onClick=${() => setSheet('map')}><${Icon} name="map" size=${16} />${mapLabel}</button>
        <button class="m-chip" disabled=${joined} onClick=${() => setSheet('time')}><${Icon} name="clock" size=${16} />${joined ? srv.time || '-' : clockTime(c.time, S.settings?.time_format)}</button>
      </div>
      <div class="m-go">
        ${trip && !depotRun(trip) ? html`<div class="sign"><span class="no">${trip.line}</span><span class="to">${trip.terminus}</span></div>` : c.free && html`<div class="sign"><span class="no"><${Icon} name="route" /></span><span class="to">${t('Free drive')}</span></div>`}
        ${!joined && s.situations?.length > 0 && html`<button class=${'m-start' + (resumeFirst ? '' : ' secondary')} disabled=${busy} onClick=${() => go({ situation: (lastSituation || s.situations[0]).file })}>
            <${Icon} name="history" size=${24} />${busy ? t('Starting…') : t('Continue')}
          </button>`}
        <button class=${'m-start' + (resumeFirst ? ' secondary' : '')} disabled=${!ready || busy} onClick=${() => go()}>
          <${Icon} name="play" size=${24} />${busy ? t('Starting…') : joined ? t('Join and drive') : c.lan_mode === 'host' ? t('Host and drive') : c.free ? t('Start driving') : t('Start the duty')}
        </button>
      </div>
    </section>
    <section class="m-list">
      <${AutoSetupOffer} />
      <${DriveMode} />
      <${ModSetOffer} />
      ${joined && noServerBus() && html`<p class="muted small">${t('The server offers none of the vehicles installed here')}</p>`}
      <div class="m-group">
        ${row('map', 'map', 'Map', mapLabel, joined ? t('Set by {server}', { server: srv.name || c.lan_addr }) : null, joined)}
        ${row('bus', 'bus', 'Bus', v ? v.name : s.vehicles || !s.boot?.root ? '-' : html`<${Spinner} />`)}
        ${v && row('number', 'ticket', 'Fleet number', c.number || t('Automatic'))}
        ${v && row('paint', 'sun', 'Paint', c.paint || v.default_paint || t('Standard'))}
        ${v && row('plate', 'badge', 'Number plate', c.plate || t('Automatic'))}
        ${v?.variables?.length > 0 && row('setvars', 'sliders', 'Setvars', Object.entries(c.setvars || {}).map((x) => x.join('=')).join(', ') || t('Automatic'))}
      </div>
      <div class="m-seg">
        <button class=${!c.free ? 'on' : ''} onClick=${() => choose({ free: false })}>${t('Timetable')}</button>
        <button class=${c.free ? 'on' : ''} onClick=${() => choose({ free: true })}>${t('Free drive')}</button>
      </div>
      ${!c.free && html`<div class="m-group m-pad row wrap"><${RandomDuty} />${!joined && html`<${RosterButton} />`}</div>`}
      <div class="m-group">
        ${!c.free && row('line', 'route', 'Line', line ? line.name : s.lines.loading ? html`<${Spinner} />` : '-')}
        ${!c.free && row('tour', 'calendar', 'Tour', tour ? `${tour.number} - ${tour.days}` : '-')}
        ${!c.free && row('trip', 'history', 'First trip', trip ? `${hms(trip.departure)} ${trip.from}` : '-')}
        ${row('entry', 'person', 'Start at', c.entry < 0 ? t('Automatic') : (m?.entry_points[c.entry] ? entryName(m.entry_points[c.entry]) : '-'))}
      </div>
      <div class="m-group">
        ${row('time', 'clock', 'Time and date', joined ? srv.time || '-' : `${clockTime(c.time, S.settings?.time_format)} - ${c.date}`, joined ? t("(the server's clock)") : rt(c), joined)}
        ${row('weather', 'cloud', 'Weather', joined ? srv.weather || t("the map's (the server's)") : weatherName(c.weather, s.weather), null, joined)}
      </div>
      <div class="m-group m-pad">
        <${Slider} label="Cars around" value=${c.traffic} min=${0} max=${120} step=${1} onChange=${(traffic) => choose({ traffic })} format=${(x) => (x ? String(Math.round(x)) : t('None'))} />
        <${Toggle} checked=${c.passengers} onChange=${(passengers) => choose({ passengers })} label="Passengers" />
        <${Toggle} checked=${c.schedule} onChange=${(schedule) => choose({ schedule })} label="Timetable buses" />
        <${Toggle} checked=${c.autostart} onChange=${(autostart) => choose({ autostart })} label="Bus ready to go" />
        <${CabinTemperatureOption} />
        <${Toggle} checked=${c.on_foot} onChange=${(on_foot) => choose({ on_foot })} label="Start on foot" />
      </div>
      ${!joined && s.situations?.length > 0 && html`<div class="m-group">
        ${s.situations.slice(0, 3).map((x) => html`<button class="m-row" onClick=${() => !busy && go({ situation: x.file })}>
          <span class="m-row-icon"><${Icon} name="history" /></span><span class="m-row-label">${t(x.name)}</span><${Icon} name="play" />
        </button>`)}
      </div>`}
    </section>
    ${sheet && html`<${Sheet} which=${sheet} close=${() => setSheet(null)} />`}
  </div>`;
}

const rt = (c) => (realTime() || realDate() ? t('Follows the computer\'s clock (Settings)') : null);

// --- the sheets ----------------------------------------------------------------------------

/** A full-screen sheet: a title bar with Back, and what to choose from. */
function Sheet({ which, close }) {
  const titles = { map: 'Choose a map', bus: 'Choose a bus', paint: 'Paint', number: 'Fleet number', line: 'Line', tour: 'Tour', trip: 'Trips of the tour', entry: 'Start at', time: 'Time and date', weather: 'Weather', plate: 'Number plate', setvars: 'Setvars' };
  const Body = { map: MapSheet, bus: BusSheet, paint: PaintSheet, number: NumberSheet, line: LineSheet, tour: TourSheet, trip: TripSheet, entry: EntrySheet, time: TimeSheet, weather: WeatherSheet, plate: PlateSheet, setvars: SetvarsSheet }[which];
  useEffect(() => {
    // the phone's Back closes the sheet
    const k = (e) => (e.key === 'Escape' || e.key === 'GoBack' || e.key === 'BrowserBack') && close();
    window.addEventListener('keydown', k);
    // (the chosen one in view: the trip of a tour of seventy is far down the list)
    setTimeout(() => document.querySelector('.m-sheet .m-pick.on')?.scrollIntoView({ block: 'center' }), 0);
    return () => window.removeEventListener('keydown', k);
  }, []);
  return html`<div class="m-sheet">
    <header><button class="m-back" onClick=${close}><${Icon} name="left" size=${24} /></button><h2>${t(titles[which])}</h2></header>
    <div class="m-sheet-body"><${Body} close=${close} /></div>
  </div>`;
}

const pick = (on, onClick, children, extra = '') => html`<button class=${'m-pick' + (on ? ' on' : '') + extra} onClick=${onClick}>${children}${on && html`<span class="m-check"><${Icon} name="check" /></span>`}</button>`;

function MapSheet({ close }) {
  const s = useStore();
  return html`<div class="m-tiles">
    ${(s.maps || []).map((m) => html`<button class=${'m-tile' + (m.file === s.choice.map ? ' on' : '')} onClick=${() => (choose({ map: m.file, entry: -1, start_trip: null }), close())}>
      <span class="m-tile-pic" style=${`background-image:url("${mapPicture(m.file)}")`}></span>
      <b>${m.friendly || m.name}</b><small>${t('{n} entry points', { n: m.entry_points.length })}</small>
    </button>`)}
  </div>`;
}

function BusSheet({ close }) {
  const s = useStore();
  const [q, setQ] = useState('');
  const allowed = serverBuses(s.choice);
  const list = (s.vehicles || []).filter((v) => !allowed || allowed.has(busFile(v.file))).filter((v) => !q || `${v.name} ${v.manufacturer}`.toLowerCase().includes(q.toLowerCase())).sort((a, b) => (a.manufacturer || '').localeCompare(b.manufacturer || '') || a.name.localeCompare(b.name));
  return html`<div>
    <input class="m-search" value=${q} placeholder=${t('Search buses')} onInput=${(e) => setQ(e.currentTarget.value)} />
    ${list.map((v) => pick(v.file === s.choice.bus, () => (choose({ bus: v.file, paint: '', number: '', hof_manual: false }), close()), html`<span class="m-pick-text"><b>${v.name}</b><small>${[v.manufacturer, v.paints.length ? t('{n} paints', { n: v.paints.length + 1 }) : null].filter(Boolean).join(' - ')}</small></span>`))}
  </div>`;
}

function PaintSheet({ close }) {
  const s = useStore();
  const v = curBus();
  if (!v) return null;
  return html`<div>${[['', v.default_paint ? `${t('Standard')} (${v.default_paint})` : t('Standard')], ...v.paints.map((p) => [p, p])].map(([p, label]) => pick(s.choice.paint === p, () => (choose({ paint: p }), close()), html`<span class="m-pick-text"><b>${label}</b></span>`))}</div>`;
}

function LineSheet({ close }) {
  const s = useStore();
  const [q, setQ] = useState('');
  const [hover, setHover] = useState(-1);
  const choice = lineChoice();
  const lines = choice.lines.filter((l) => lineMatches(l, q.trim().toLowerCase()));
  const take = (l) => (l !== choice.line && chooseLine(l), close());
  return html`<div class="m-split"><div class="m-split-list">
    ${choice.tabs && html`<${LineTabs} tab=${choice.tab} />`}
    <input class="m-search" value=${q} placeholder=${t('Filter lines...')} onInput=${(e) => setQ(e.currentTarget.value)} />
    ${lines.length === 0 && html`<p class="muted small" style="padding:8px">${t('No line matches.')}</p>`}
    ${lines.map((l) => pick(l === choice.line, () => take(l), html`<${LineBadge} line=${l} place=${choice.lines.indexOf(l)} /><span class="m-pick-text"><b>${l.termini.join(' - ')}</b><small>${t('{n} tours', { n: l.tours.length })}</small></span>`))}
    </div>
    <div class="m-split-map"><${RouteMap} map=${s.choice.map} date=${s.choice.date} trip="" height=${0} network=${{ lines: s.lines.list && choice.lines, hover, onHover: setHover, onLine: take }} /></div>
  </div>`;
}

function TourSheet({ close }) {
  const s = useStore();
  const [q, setQ] = useState('');
  const [showEnded, setShowEnded] = useState(false);
  const { line } = lineChoice();
  if (!line) return null;
  const tq = q.trim().toLowerCase();
  const { shown, endedCount } = findTours(line, s.choice.time * 60, tq, showEnded, s.choice.tour);
  return html`<div>
    <input class="m-search" value=${q} placeholder=${t('Filter tours: number, route, stop...')} onInput=${(e) => setQ(e.currentTarget.value)} />
    ${endedCount > 0 && html`<div style="padding:4px 4px 10px"><${Toggle} checked=${showEnded} onChange=${setShowEnded} label=${t('Show ended tours ({n})', { n: endedCount })} /></div>`}
    ${shown.length === 0 && html`<p class="muted small" style="padding:8px">${t(tq ? 'No tour has a trip still to come that matches.' : 'No tour left at this time: show the ended tours, or start earlier.')}</p>`}
    ${shown.map(({ tour: x, ended, at, via }) => {
      const trip = x.trips[at];
      const found = tq && trip && !x.number.toLowerCase().includes(tq);
      const start = found || (trip && line.shows && at !== tripAt(x, s.choice.time * 60));
      const what = trip && (found || line.shows) ? html`${hms(trip.departure)} <${TripEnds} trip=${trip} />${via ? ` (${t('via {stop}', { stop: via })})` : ''}` : `${x.days} - ${t('{n} trips', { n: x.trips.length })}${x.trips.length ? ` - ${hms(x.first)}-${hms(x.last)}` : ''}`;
      return pick(isChosen(x, line), () => (chooseTour(x, start ? trip : null, line), close()), html`<span class="m-pick-text"><b>${t('Tour')} ${x.number}</b><small>${what}${!x.runs ? ` - ${t('not on this day')}` : ended ? ` - ${t('ended')}` : ''}</small></span>`, x.runs && !ended ? '' : ' dim');
    })}
  </div>`;
}

function TripSheet({ close }) {
  const s = useStore();
  const c = s.choice;
  const tour = curTour();
  if (!tour) return null;
  const picked = pickedTrip();
  const cur = picked != null ? tour.trips.findIndex((x) => x.index === picked) : tripAt(tour, c.time * 60);
  const trip = tour.trips[cur];
  return html`<div class="m-split">
    <div class="m-split-list">
      ${tour.trips.map((x, i) => pick(i === cur, () => pickTrip(x), html`<span class="m-time">${hms(x.departure)}<small>${hms(x.arrival)}</small><small>${tripTime(x)}</small></span>${depotRun(x) ? html`<span class="muted">${t('Depot run')}</span>` : x.line && html`<span class="line-badge">${x.line}</span>`}<span class="m-pick-text"><${TripEnds} trip=${x} stack /></span>`))}
    </div>
    <div class="m-split-map">
      ${trip && html`<${RouteMap} map=${c.map} date=${c.date} trip=${trip.name} color=${dutyColor()} entry=${c.entry} height=${0} stops=${trip.stops.map((x) => ({ time: hms(x.dep || x.arr), name: x.name, passed: x.passed }))} onEntry=${(entry) => choose({ entry })} />`}
    </div>
  </div>`;
}

function EntrySheet({ close }) {
  const s = useStore();
  const c = s.choice;
  const m = curMap();
  if (!m) return null;
  return html`<div class="m-split">
    <div class="m-split-list">
      ${pick(c.entry < 0, () => (choose({ entry: -1 }), close()), html`<span class="m-pick-text"><b>${t('Automatic')}</b><small>${t(c.free ? "Automatic (the map's first)" : 'Automatic (nearest to the first stop)')}</small></span>`)}
      ${m.entry_points.map((e, i) => pick(c.entry === i, () => (choose({ entry: i }), close()), html`<span class="m-pick-text"><b>${entryName(e)}</b></span>`))}
    </div>
    <div class="m-split-map"><${RouteMap} map=${c.map} date=${c.date} trip="" entry=${c.entry} height=${0} onEntry=${(entry) => choose({ entry })} /></div>
  </div>`;
}

function TimeSheet() {
  const s = useStore();
  const c = s.choice;
  const step = (min) => choose({ time: (c.time + min + 1440) % 1440 });
  const day = (d) => {
    const x = new Date(c.date + 'T12:00:00Z');
    x.setUTCDate(x.getUTCDate() + d);
    choose({ date: x.toISOString().slice(0, 10), season: 'auto', own_date: null });
  };
  return html`<div class="m-time-sheet">
    <div class="m-dial">
      <button onClick=${() => step(-60)} disabled=${realTime()}>-1 h</button><button onClick=${() => step(-5)} disabled=${realTime()}>-5</button>
      <b class="num">${clockTime(c.time, S.settings?.time_format)}</b>
      <button onClick=${() => step(5)} disabled=${realTime()}>+5</button><button onClick=${() => step(60)} disabled=${realTime()}>+1 h</button>
      <button title=${t('Current time')} onClick=${() => choose({ time: localNow().time })} disabled=${realTime()}><${Icon} name="clock" /></button>
    </div>
    <div class="m-dial">
      <button onClick=${() => day(-7)} disabled=${realDate()}>-7</button><button onClick=${() => day(-1)} disabled=${realDate()}>-1</button>
      <b>${longDate(c.date)}</b>
      <button onClick=${() => day(1)} disabled=${realDate()}>+1</button><button onClick=${() => day(7)} disabled=${realDate()}>+7</button>
      <button title=${t('Current date')} onClick=${() => choose({ date: localNow().date, season: 'auto', own_date: null })} disabled=${realDate()}><${Icon} name="calendar" /></button>
    </div>
    <div class="m-seg">${SEASONS.map(([v, l]) => html`<button class=${c.season === v ? 'on' : ''} onClick=${() => setSeason(v, c.phase)}>${t(l)}</button>`)}</div>
    ${c.season !== 'auto' && html`<div class="m-seg">${PHASES.map(([v, l]) => html`<button class=${c.phase === v ? 'on' : ''} onClick=${() => setSeason(c.season, v)}>${t(l)}</button>`)}</div>`}
  </div>`;
}

function PlateSheet() {
  const c = useStore().choice;
  return html`<input class="m-search" value=${c.plate || ''} placeholder=${t('Automatic')} onInput=${(e) => choose({ plate: e.currentTarget.value })} />`;
}

function SetvarsSheet() {
  return html`<${Setvars} variables=${curBus()?.variables || []} />`;
}

/** The bus's fleet number (its prefix): typed, or one of the numbers the bus itself lists. Set
 * before the session starts it reaches every vehicle, even one that cannot change it any more
 * once it stands on the map (#4056). */
function NumberSheet({ close }) {
  const s = useStore();
  const v = curBus();
  const numbers = v?.numbers || [];
  const number = s.choice.number || '';
  return html`<div>
    <input class="m-search" value=${number} placeholder=${t('Automatic')} onInput=${(e) => choose({ number: e.currentTarget.value })} />
    ${numbers.map(([n, p]) => pick(number === n, () => (choose({ number: n }), close()), html`<span class="m-pick-text"><b>${n}</b>${p && html`<small>${p}</small>`}</span>`))}
  </div>`;
}

function WeatherSheet({ close }) {
  const s = useStore();
  return html`<div>
    ${pick(!s.choice.weather, () => (choose({ weather: '' }), close()), html`<span class="m-pick-text"><b>${t('Natural weather')}</b><small>${t('Develops by itself through the day and the season')}</small></span>`)}
    ${weatherOfItsOwn(s.choice.weather) && pick(true, close, html`<span class="m-pick-text"><b>${weatherName(s.choice.weather)}</b></span>`)}
    ${(s.weather || []).map((w) => pick(s.choice.weather === w.file, () => (choose({ weather: w.file }), close()), html`<span class="m-pick-text"><b>${w.name}</b><small>${weatherFacts(w)}</small></span>`))}
  </div>`;
}
