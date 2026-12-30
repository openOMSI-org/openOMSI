import { html, render } from '../ui/vendor/preact-htm.js';
import { hostLaunchStaysOnDrive } from './drive-mode-check.js';
import { checkSetvarPresets } from './setvar-presets-check.js';
import { Tours } from '../ui/js/pages/drive-duty.js';
import { BusPicker, favKey } from '../ui/js/pages/bus-picker.js';
import { MapPicker } from '../ui/js/pages/map-picker.js';
import { continueIsPrimary } from '../ui/js/pages/drive-classic.js';
import { openAutoSetup } from '../ui/js/pages/auto-setup.js';
import { dropRoot } from '../ui/js/pages/first-start.js';
import { S, set, remember } from '../ui/js/store.js';
import { applyTheme, choose, curTour, duty, resolveTour, transportRefusal, CHOICE_DEFAULTS, LAUNCHER_LAYOUTS } from '../ui/js/data.js';

const OPTIONS = {
  Map: () => one('.page-drive .map-row'),
  'Map note': () => labelled(/^Add a note$/) || one('.page-drive textarea'),
  Bus: () => labelled(/^Change bus$/) || one('.page-drive .bus-list'),
  Livery: () => labelled(/^Preview next livery$/) || one('.page-drive .livery .select'),
  'Fleet number': () => field(/^Fleet number$/),
  'Custom fleet number': () => one('.page-drive input[placeholder="Custom"]'),
  'Number plate': () => field(/^Number plate$/),
  'Depot file': () => field(/^Depot file$/),
  Dictionaries: () => one('.sv-expanded .ss-dict .ss-install'),
  Setvars: () => field(/^vis_wimpel_invisible$/) || one('.sv-expanded .ss-list button[title="vis_wimpel_invisible"]'),
  'Free drive': () => labelled(/^Free drive$/),
  Line: () => one('.page-drive .line-row'),
  Tour: () => one('.page-drive .tour-row'),
  'Trip to start with': () => one('.page-drive .roadbook .trip-row'),
  'Next departures': () => one('.page-drive .next-tours summary'),
  'Buses of the tour': () => text(/^Buses the timetable gives this tour:$/),
  'Start at': () => field(/^Start at$/),
  'Route map': () => one('.page-drive .routemap canvas'),
  'Every line on the map': () => text(/^Show every line on the map$/),
  IBIS: () => one('.page-drive .ibis-box'),
  'Start time': () => field(/^Start time$/),
  'Current time': () => labelled(/^Current time$/),
  Date: () => field(/^Date$/),
  Calendar: () => labelled(/^Choose a date$/),
  'Current date': () => labelled(/^Current date$/),
  Season: () => field(/^Season$/),
  'Natural weather': () => text(/^Natural weather$/),
  'Custom weather': () => text(/^Custom weather$/),
  'Weather cycle': () => text(/^Weather cycle$/),
  'Tomorrow.io': () => text(/^Tomorrow\.io$/),
  'Cars around': () => text(/^Cars around$/),
  Passengers: () => text(/^Passengers$/),
  'Timetable buses': () => text(/^Timetable buses$/),
  'Bus ready to go': () => text(/^Bus ready to go$/),
  'Start on foot': () => text(/^Start on foot$/),
  Start: () => labelled(/^(Start the duty|Start driving|Host and drive|Join and drive)$/),
  'Continue a save': () => labelled(/^Continue$/),
  'Command line': () => text(/^Show the command line$/),
};

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const frame = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
const settle = async (ms = 250) => {
  await frame();
  await sleep(ms);
  await frame();
};

function shown(el) {
  if (!el) return false;
  if (el.checkVisibility && !el.checkVisibility({ visibilityProperty: true, contentVisibilityAuto: true })) return false;
  if (el.closest('details:not([open])') && !el.closest('summary')) return false;
  const r = el.getBoundingClientRect();
  return r.width > 2 && r.height > 2;
}

const inView = (el) => {
  const r = el.getBoundingClientRect();
  return shown(el) && r.bottom > 0 && r.right > 0 && r.top < innerHeight && r.left < innerWidth;
};

const one = (sel) => [...document.querySelectorAll(sel)].find(shown);
const label = (el) => (el.getAttribute('title') || el.getAttribute('aria-label') || el.textContent || el.className || el.tagName).trim().replace(/\s+/g, ' ').slice(0, 40);
const labelled = (re) => [...document.querySelectorAll('button, [role=button], [role=tab], a, summary')].find((b) => shown(b) && re.test(label(b)));
const field = (re) => [...document.querySelectorAll('.field > label, .dc-field > span:first-child, .label')].find((l) => shown(l) && re.test(l.textContent.trim()));

function text(re) {
  const walk = document.createTreeWalker(document.querySelector('#app'), NodeFilter.SHOW_TEXT);
  for (let n = walk.nextNode(); n; n = walk.nextNode()) if (re.test(n.data.trim()) && shown(n.parentElement)) return n.parentElement;
  return null;
}

function onTop(el) {
  const r = el.getBoundingClientRect();
  const x = Math.min(Math.max(r.left + r.width / 2, 1), innerWidth - 1);
  const y = Math.min(Math.max(r.top + r.height / 2, 1), innerHeight - 1);
  const hit = document.elementFromPoint(x, y);
  if (hit?.closest('.toasts')) return true;
  return !!hit && (hit === el || el.contains(hit) || hit.contains(el));
}

function clipped(el) {
  const b = el.getBoundingClientRect();
  for (let p = el.parentElement; p && p !== document.body; p = p.parentElement) {
    const o = getComputedStyle(p).overflowY;
    if (o !== 'auto' && o !== 'scroll' && o !== 'hidden') continue;
    const a = p.getBoundingClientRect();
    if (b.top < a.top - 1 || b.bottom > a.bottom + 1) return true;
  }
  return false;
}

function scan(where) {
  const out = [];
  const page = document.querySelector('.page-drive');
  if (!page) return [`${where}: no Drive page`];
  if (page.scrollWidth > page.clientWidth + 1) out.push(`${where}: the page scrolls sideways (${page.scrollWidth} > ${page.clientWidth})`);
  for (const el of page.querySelectorAll('button, a, input, .select, [role=button], summary, textarea')) {
    if (!inView(el) || el.closest('.routemap') || clipped(el)) continue;
    if (!onTop(el)) {
      const r = el.getBoundingClientRect();
      const hit = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
      out.push(`${where}: "${label(el)}" is covered by ${hit?.className || hit?.tagName}`);
    }
    if (el.tagName === 'INPUT' && el.type !== 'checkbox' && el.type !== 'range' && el.scrollWidth > el.clientWidth + 1) out.push(`${where}: the field "${el.value}" is cut off`);
  }
  for (const col of page.querySelectorAll('.duty-col, .drive-panel-body > *')) {
    const n = col.nextElementSibling;
    if (n && shown(n) && shown(col) && col.getBoundingClientRect().bottom > n.getBoundingClientRect().top + 1) out.push(`${where}: ${col.className} runs under ${n.className}`);
  }
  return out;
}

function dialogOk(where, what) {
  const d = [...document.querySelectorAll('.dialog')].pop();
  if (!d) return [`${where}: ${what} did not open`];
  const r = d.getBoundingClientRect();
  const out = [];
  if (r.width < 260 || r.height < 120) out.push(`${where}: ${what} is too small (${Math.round(r.width)}x${Math.round(r.height)})`);
  if (r.left < -1 || r.top < -1 || r.right > innerWidth + 1 || r.bottom > innerHeight + 1) out.push(`${where}: ${what} is off the screen`);
  if (!onTop(d.querySelector('.dialog-head') || d)) out.push(`${where}: ${what} is under something else`);
  return out;
}

async function closeDialog(what) {
  const n = document.querySelectorAll('.dialog').length;
  const d = [...document.querySelectorAll('.dialog')].pop();
  const x = d && [...d.querySelectorAll('button')].find((b) => /^(Cancel|Close)$/.test(label(b)));
  if (x) x.click();
  else window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
  await settle();
  return document.querySelectorAll('.dialog').length >= n ? [`${what} would not close`] : [];
}

function reach(re, root = document.querySelector('.page-drive')) {
  const b = [...root.querySelectorAll('button, [role=button], .map-row')].find((x) => re.test(label(x)) && shown(x));
  b?.scrollIntoView({ block: 'nearest' });
  return b && inView(b) ? b : null;
}

async function weatherEditor(where, root) {
  const tile = [...root.querySelectorAll('.weather-tile')].find((x) => shown(x) && /Custom weather/.test(x.textContent));
  if (!tile) return [];
  const n = document.querySelectorAll('.dialog').length;
  tile.click();
  await settle(500);
  if (document.querySelectorAll('.dialog').length <= n) return [`${where}: the weather editor did not open`];
  return [...dialogOk(where, 'the weather editor'), ...(await closeDialog('the weather editor'))];
}

async function exercise(where) {
  const out = [];
  const before = { ...S.choice };
  let b = reach(/^Change bus$/);
  if (b) {
    b.click();
    await settle(500);
    out.push(...dialogOk(where, 'the bus picker'), ...(await closeDialog('the bus picker')));
  }
  b = reach(/^Vehicle settings & details$/);
  if (b && !b.classList.contains('disclose')) {
    b.click();
    await settle(400);
    out.push(...dialogOk(where, 'the vehicle settings'), ...(await closeDialog('the vehicle settings')));
  }
  b = document.querySelector('.page-drive .map-row.click');
  b?.scrollIntoView({ block: 'nearest' });
  if (b && inView(b)) {
    b.click();
    await settle(400);
    out.push(...dialogOk(where, 'the map picker'), ...(await closeDialog('the map picker')));
  }
  b = reach(/^Day & weather$/);
  if (b) {
    b.click();
    await settle(400);
    out.push(...dialogOk(where, 'the day dialog'));
    const top = () => [...document.querySelectorAll('.dialog')].pop();
    const cal = reach(/^Choose a date$/, top());
    if (cal) {
      cal.click();
      await settle(300);
      out.push(...dialogOk(where, 'the calendar'), ...(await closeDialog('the calendar')));
      cal.click();
      await settle(300);
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
      await settle();
      if (document.querySelectorAll('.dialog').length !== 1) out.push(`${where}: Escape in the calendar closed the day dialog too`);
    } else out.push(`${where}: the day dialog has no calendar`);
    out.push(...(await weatherEditor(where, top())), ...(await closeDialog('the day dialog')));
  }
  if (!document.querySelector('.dialog')) {
    const cal = reach(/^Choose a date$/);
    if (cal) {
      cal.click();
      await settle(300);
      out.push(...dialogOk(where, 'the calendar'), ...(await closeDialog('the calendar')));
    }
    out.push(...(await weatherEditor(where, document.querySelector('.page-drive'))));
  }
  const next = reach(/^Preview next livery$/);
  if (next && !next.disabled) {
    const p = S.choice.paint;
    next.click();
    await settle();
    if (S.choice.paint === p) out.push(`${where}: the livery arrow did nothing`);
  }
  const lines = [...document.querySelectorAll('.page-drive .line-row')].filter(shown);
  if (lines[1]) {
    lines[1].click();
    await settle(400);
    if (S.choice.line === before.line) out.push(`${where}: choosing a line did nothing`);
    lines[0].click();
    await settle(400);
  }
  const tours = [...document.querySelectorAll('.page-drive .tour-row')].filter(shown);
  if (tours[1]) {
    tours[1].click();
    await settle(300);
    if (S.choice.tour === before.tour) out.push(`${where}: choosing a tour did nothing`);
  }
  const trips = [...document.querySelectorAll('.page-drive .roadbook .trip-row')].filter((x) => inView(x) && onTop(x) && !clipped(x));
  if (trips[1]) {
    trips[1].click();
    await settle(300);
    if (!S.choice.start_trip) out.push(`${where}: choosing a trip did nothing`);
  }
  const nt = document.querySelector('.page-drive .next-tours');
  if (nt && shown(nt)) {
    nt.querySelector('summary').click();
    await settle();
    out.push(...scan(`${where} (next departures open)`));
    nt.open = false;
    await settle();
  }
  const cont = reach(/^Continue$/);
  if (cont) {
    cont.click();
    await settle();
    const m = document.querySelector('.menu.up');
    if (!m || !shown(m)) out.push(`${where}: the saves menu did not open`);
    else {
      if (m.getBoundingClientRect().top < 0) out.push(`${where}: the saves menu goes off the screen`);
      const del = m.querySelector('button[title="Delete"]');
      if (del) {
        del.click();
        await settle();
        out.push(...dialogOk(where, 'the delete question'), ...(await closeDialog('the delete question')));
      } else out.push(`${where}: a save cannot be deleted`);
      const ren = m.querySelector('button[title="Rename the save"]');
      if (ren && m.querySelectorAll('button[title="Rename the save"]').length === 1) {
        ren.click();
        await settle();
        out.push(...dialogOk(where, 'the rename dialog'), ...(await closeDialog('the rename dialog')));
      } else out.push(`${where}: the save slot alone should offer a rename`);
    }
    document.body.dispatchEvent(new MouseEvent('mousedown', { bubbles: true }));
    await settle();
  }
  const pip = document.querySelector('.cp-pip');
  if (pip) {
    pip.click();
    await settle(500);
    out.push(...scan(`${where} (picture swapped)`));
    document.querySelector('.cp-pip')?.click();
    await settle(400);
  }
  const free = reach(/^Free drive$/);
  if (free) {
    free.click();
    await settle(400);
    out.push(...scan(`${where} (free drive)`));
    reach(/^Timetable$/)?.click();
    await settle(400);
  }
  set({ choice: { ...S.choice, line: before.line, tour: before.tour, start_trip: before.start_trip, paint: before.paint, free: before.free } });
  await settle(300);
  return out;
}

async function options(where) {
  const found = new Set();
  const look = () => {
    for (const [name, find] of Object.entries(OPTIONS)) if (!found.has(name) && find()) found.add(name);
  };
  const steps = [...document.querySelectorAll('.page-drive .drive-step')];
  for (const step of steps.length ? steps : [null]) {
    step?.click();
    await settle(500);
    look();
    const setvars = one('.drive-bar .sv-open:not(:disabled)');
    if (setvars && !found.has('Setvars')) {
      setvars.click();
      await settle();
      look();
      one('.sv-expanded header .ss-dictionaries')?.click();
      await settle();
      look();
      one('.sv-expanded .ss-primary')?.click();
      await settle();
    }
    const nt = document.querySelector('.page-drive .next-tours');
    if (nt) {
      nt.open = true;
      await settle();
      look();
      nt.open = false;
    }
    const more = [...document.querySelectorAll('.page-drive .disclose')].filter(shown);
    for (const d of more) {
      d.click();
      await settle();
      look();
      d.click();
      await settle();
    }
    for (const re of [/^Day & weather$/, /^Vehicle settings & details$/]) {
      const b = [...document.querySelectorAll('.page-drive button')].find((x) => shown(x) && re.test(label(x)) && !x.classList.contains('disclose'));
      if (!b) continue;
      b.click();
      await settle(400);
      const dialog = [...document.querySelectorAll('.dialog')].pop();
      for (const d of dialog ? [...dialog.querySelectorAll('.disclose')] : []) {
        d.click();
        await settle();
        look();
        d.click();
        await settle();
      }
      look();
      await closeDialog('');
    }
  }
  return Object.keys(OPTIONS).filter((k) => !found.has(k)).map((k) => `${where}: "${k}" cannot be found`);
}

/** A bus does not run on a tram map; a map without modes takes everything. */
function transportModes() {
  const out = [];
  const bus = { transport: ['bus'] };
  const tram = { transport: ['tram'] };
  if (transportRefusal({}, bus) || transportRefusal({ transport: [] }, tram)) out.push('transport: a map without modes must take every vehicle');
  if (!transportRefusal({ transport: ['tram'] }, bus)) out.push('transport: a bus must not run on a tram map');
  if (transportRefusal({ transport: ['tram', 'bus'] }, bus) || transportRefusal({ transport: ['tram'] }, tram)) out.push('transport: a vehicle of the map\'s mode must run');
  return out;
}

/** A date the player typed stays when a duty is chosen, even outside the map's `[years]`. */
async function dateOutsideTheMapsYears() {
  const out = [];
  const maps = S.maps;
  const choice = { ...S.choice };
  const lines = S.lines;
  const map = maps?.find((m) => m.file === choice.map) || maps?.[0];
  if (!map) return ['date: no map to choose a date on'];
  set({ maps: maps.map((m) => (m.file === map.file ? { ...m, year_span: [1986, 2000] } : m)) });
  set({ choice: { ...choice, map: map.file, date: '1989-05-30', line: null, tour: null, start_trip: null } });
  choose({ date: '2025-06-01' });
  await settle(150);
  if (S.choice.date !== '2025-06-01') out.push(`date: typing 2025-06-01 gave ${S.choice.date}`);
  choose({ line: S.choice.line, tour: S.choice.tour, start_trip: null });
  await settle(150);
  if (S.choice.date !== '2025-06-01') out.push(`date: choosing a duty changed it to ${S.choice.date}`);
  set({ maps, choice, lines });
  return out;
}

/** Shared codes must select, highlight and launch the requested weekday variant. */
async function duplicateTourNumbers() {
  const out = [];
  const saved = { choice: S.choice, lines: S.lines, settings: S.settings };
  const base = S.lines.list?.find((l) => l.tours.length > 1);
  if (!base) return ['duplicate tours: fixture needs two tours'];
  const first = { ...base.tours[0], id: 'weekday-a', number: '1', runs: true };
  const second = { ...base.tours[1], id: 'weekday-b', number: '1', runs: false, next_run: '1989-05-31' };
  const line = { ...base, tours: [first, second] };
  const host = document.createElement('div');
  document.body.append(host);
  const originalFetch = window.fetch;
  window.fetch = (url, ...args) => String(url).endsWith('/lines.json')
    ? Promise.resolve(new Response(JSON.stringify([{ ...line, tours: line.tours.map((x) => ({ ...x, runs: S.choice.date === second.next_run ? x.id === second.id : x.id === first.id })) }])))
    : originalFetch(url, ...args);
  try {
    set({ choice: { ...S.choice, line: line.name, tour: first.id, time: 0, date: '1989-05-30', free: false, lan_mode: 'off', season: 'auto' }, lines: { ...S.lines, list: [line] }, settings: { ...S.settings, use_real_date: false } });
    render(html`<${Tours} line=${line} />`, host);
    await settle();
    host.querySelectorAll('.tour-row')[1].click();
    if (S.choice.date !== second.next_run) out.push('duplicate tours: selecting another day did not advance the date');
    await settle();
    if (S.choice.tour !== second.id || curTour()?.id !== second.id) out.push('duplicate tours: second variant cannot be selected');
    if ((await duty()).tour !== '1') out.push('duplicate tours: launch must use the displayed tour code');
    if (resolveTour(line, '1') !== first) out.push('duplicate tours: legacy selection did not prefer the active variant');
    await settle();
    const selected = [...host.querySelectorAll('.tour-row[aria-selected="true"]')];
    if (selected.length !== 1) out.push(`duplicate tours: expected one selected row, got ${selected.length}`);
    host.querySelectorAll('.tour-row')[0].click();
    if (S.choice.tour !== first.id || curTour()?.id !== first.id) out.push('duplicate tours: cannot switch back');
  } finally {
    render(null, host);
    host.remove();
    window.fetch = originalFetch;
    set(saved);
  }
  return out;
}

/** Reproduces the missing 3D preview of an uninstalled bus in a server picker.
 * Its old absolute-positioned placeholder covered all buttons and stole clicks. */
async function serverOnlyBusPicker() {
  const issues = [];
  const saved = { choice: S.choice, vehicles: S.vehicles, page: S.page };
  const host = document.createElement('div');
  document.body.append(host);
  const a = {
    file: 'Vehicles/CI Test/A.bus', name: 'Test A', type_name: 'Test A',
    manufacturer: 'Test', folder: 'Vehicles/CI Test', paints: [],
    transport: ['bus'], server_only: true, server_catalog: true,
    installed: false, missing_packs: [],
  };
  // Keep the test models in separate folders: the picker groups same-folder
  // buses into one family and otherwise displays their shortened variant names.
  const b = { ...a, file: 'Vehicles/CI Other/B.bus', folder: 'Vehicles/CI Other', name: 'Test B', type_name: 'Test B' };
  let closed = 0;
  const mount = async () => {
    render(html`<${BusPicker} onClose=${() => closed++} />`, host);
    await settle();
  };
  const rowFor = (name) => [...host.querySelectorAll('.picker .left .list .list-item')]
    .find((el) => el.querySelector('.title')?.textContent.trim() === name);
  const reachable = (el) => {
    if (!el) return false;
    const r = el.getBoundingClientRect();
    const hit = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
    return hit === el || el.contains(hit);
  };
  try {
    set({ choice: { ...S.choice, lan_mode: 'off', bus: a.file, paint: '' }, vehicles: [a, b], page: 'profile' });
    await mount();
    const emptyPreview = host.querySelector('.picker .detail > .stage-empty');
    if (!emptyPreview) issues.push('missing-server-bus picker: placeholder is absent');
    if (emptyPreview && getComputedStyle(emptyPreview).position === 'absolute')
      issues.push('missing-server-bus picker: placeholder covers the dialog');
    const confirm = host.querySelector('.dialog-foot .btn.primary');
    const search = host.querySelector('.picker .search input');
    const paints = host.querySelector('.picker .field .select');
    for (const [name, element] of [['confirm', confirm], ['search', search], ['paint', paints]]) {
      if (!reachable(element)) issues.push(`missing-server-bus picker: ${name} cannot receive clicks`);
    }
    const selected = rowFor('Test B');
    if (!selected || !reachable(selected)) {
      issues.push('missing-server-bus picker: second bus cannot be selected');
    } else {
      selected.click();
      await settle();
      host.querySelector('.dialog-foot .btn.primary')?.click();
      await settle();
      if (S.choice.bus !== b.file || closed !== 1)
        issues.push('missing-server-bus picker: Choose this bus did not commit selection and close');
    }
    render(null, host);
    await settle(50);
    set({ choice: { ...S.choice, bus: a.file, paint: '' } });
    await mount();
    const second = rowFor('Test B');
    if (!second) issues.push('missing-server-bus picker: double-click row absent');
    else {
      second.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
      await settle();
      if (S.choice.bus !== b.file)
        issues.push('missing-server-bus picker: double-click used the previous selection');
    }
  } catch (e) {
    issues.push(`missing-server-bus picker: ${e.message}`);
  } finally {
    render(null, host);
    host.remove();
    set(saved);
  }
  return issues;
}

/** A map's star must save into the same favourites list a bus's star uses, and the Starred
 * filter must then show that map alone without changing the choice when it is starred. */
async function mapPickerFavourites() {
  const issues = [];
  const saved = { maps: S.maps, favourites: S.favourites, choice: S.choice };
  const host = document.createElement('div');
  document.body.append(host);
  const a = { file: 'maps/CI Test A', name: 'Test A', friendly: 'Test A', entry_points: [{}], transport: ['bus'], installed: false };
  const b = { ...a, file: 'maps/CI Test B', name: 'Test B', friendly: 'Test B' };
  let closed = 0;
  try {
    set({ maps: [a, b], favourites: [], choice: { ...S.choice, map: a.file, entry: 0, start_trip: null } });
    render(html`<${MapPicker} onClose=${() => closed++} />`, host);
    await settle();
    const tileOf = (name) => [...host.querySelectorAll('.tiles .tile-wrap')].findIndex((w) => w.querySelector('.cap b')?.textContent.trim() === name);
    const star = host.querySelectorAll('.tiles .tile-wrap')[tileOf('Test B')]?.querySelector('.tile-star');
    if (!star) issues.push('map picker: a map tile has no star');
    else {
      star.click();
      await settle();
      if (!S.favourites.includes(favKey(b.file))) issues.push('map picker: starring a map did not save it');
      if (tileOf('Test B') !== 0) issues.push('map picker: the starred map did not move first');
      if (!host.querySelectorAll('.tiles .tile-wrap')[tileOf('Test B')]?.querySelector('.tile-star.on'))
        issues.push('map picker: the starred map is not marked on its tile');
    }
    const starred = [...host.querySelectorAll('.segmented button')].find((el) => el.textContent.trim() === 'Starred');
    if (!starred) issues.push('map picker: no Starred filter');
    else {
      starred.click();
      await settle();
      const tiles = [...host.querySelectorAll('.tiles .tile-wrap .cap b')].map((el) => el.textContent.trim());
      if (tiles.length !== 1 || tiles[0] !== 'Test B') issues.push(`map picker: Starred shows ${tiles.join(', ') || 'no maps'}`);
      const tile = host.querySelector('.tiles .tile-wrap .tile');
      if (!tile) issues.push('map picker: the starred map cannot be chosen');
      else {
        tile.click();
        await settle();
        if (S.choice.map !== b.file || closed !== 1) issues.push('map picker: choosing the starred map did not close the picker');
      }
    }
  } catch (e) {
    issues.push(`map picker: ${e.message}`);
  } finally {
    render(null, host);
    host.remove();
    set(saved);
  }
  return issues;
}

/** Render the phone's Drive page and check the primary action for each saved-situation state. */
async function mobileContinuePrimary() {
  const issues = [];
  const { MobileApp } = await import('../ui/js/mobile/mobile.js');
  const saved = { choice: S.choice, situations: S.situations, page: S.page, poll: S.poll, maps: S.maps, vehicles: S.vehicles, driveBeforeJoin: S.driveBeforeJoin };
  const root = document.createElement('div');
  document.body.append(root);
  const phone = document.documentElement.classList.contains('phone');
  document.documentElement.classList.add('phone');
  root.style.height = '600px';
  const slot = { name: 'Quicksave', file: 'q', saved: 1, slot: true, editable: true };
  const last = { name: 'Last situation', file: 'laststn.osn', saved: 2, slot: false, editable: true };
  const cases = [
    { name: 'no saves', situations: [], primary: 'Start', rows: [] },
    { name: 'slot-only save', situations: [slot], primary: 'Start', rows: ['Quicksave'] },
    { name: 'Last situation', situations: [slot, last], primary: 'Continue', rows: ['Quicksave', 'Last situation'] },
    { name: 'joined server', joined: true, situations: [last], primary: 'Join and drive', rows: [] },
  ];
  try {
    for (const c of cases) {
      set({
        page: 'drive',
        choice: { ...CHOICE_DEFAULTS, lan_mode: c.joined ? 'join' : 'off', lan_addr: c.joined ? 'example.test' : '', lan_server: c.joined ? { asked: true } : null, map: 'maps/Test/global.cfg', bus: 'vehicles/Test.bus', paint: '' },
        situations: c.situations,
        poll: { instances: [], jobs: [] },
        maps: [], vehicles: [],
      });
      render(html`<${MobileApp} />`, root);
      await settle(80);
      const buttons = [...root.querySelectorAll('.m-go .m-start')];
      const action = (re) => buttons.find((b) => re.test(b.textContent.replace(/\s+/g, ' ').trim()));
      const cont = action(/^Continue$/);
      const start = action(/^(Join and drive|Host and drive|Start driving|Start the duty)$/);
      if (!start) issues.push(`mobile ${c.name}: no Start action is rendered`);
      if (c.joined) {
        if (cont) issues.push('mobile joined server: Continue must not be offered');
      } else {
        // Continue only exists when there is a saved situation to resume.
        if (c.situations.length > 0 && !cont) issues.push(`mobile ${c.name}: no Continue action is rendered`);
        if (c.primary === 'Continue' && !start) issues.push('mobile Last situation: Start must stay available with Continue');
      }
      const primary = buttons.find((b) => !b.classList.contains('secondary'));
      const wanted = c.primary === 'Continue' ? cont : start;
      if (!primary || primary !== wanted) issues.push(`mobile ${c.name}: ${c.primary} must be the primary action`);
      if (c.name === 'no saves' && cont) issues.push('mobile no saves: Continue must not be offered');
      const rows = [...root.querySelectorAll('.m-list .m-row-label')].map((x) => x.textContent.trim().split('\n')[0]);
      for (const name of c.rows) if (!rows.includes(name)) issues.push(`mobile ${c.name}: save row ${name} is missing`);
      render(null, root);
      await settle(30);
    }
  } catch (e) {
    issues.push(`mobile primary action check: ${e.message}`);
  } finally {
    render(null, root);
    root.remove();
    document.documentElement.classList.toggle('phone', phone);
    root.style.height = '';
    set(saved);
  }
  return issues;
}

async function autoSetup() {
  const out = [];
  const before = S.settings;
  const press = async (name) => {
    const button = [...document.querySelectorAll('.dialog button')].find((b) => label(b) === name);
    if (!button || button.disabled) return out.push(`no "${name}" to press`);
    button.click();
    await settle(200);
  };
  openAutoSetup();
  await settle(500);
  if (document.querySelectorAll('.auto-level').length !== 3) out.push('a look without its level');
  if (/\d fps/.test(document.querySelector('.dialog').textContent)) out.push('a look promises a frame rate');
  document.querySelectorAll('.auto-choice')[2]?.click();
  for (const step of ['Next', 'Next', 'Next']) await press(step);
  if (document.querySelector('.auto-result b')?.textContent !== 'High') out.push('the summary is not of the look picked');
  if (/\d fps/.test(document.querySelector('.dialog').textContent)) out.push('the summary promises a frame rate');
  await press('Use these settings');
  if (S.settings.min_fps !== 45 || document.querySelector('.dialog')) out.push('the settings were not taken');
  set({ settings: before, autoSetup: false });
  return out;
}

/** The first start on a computer: without OMSI 2 nothing goes on, with it every step to the first drive. */
async function firstStart() {
  const out = [];
  const saved = { boot: S.boot, settings: S.settings, page: S.page };
  const button = (name) => [...document.querySelectorAll('.fs button')].find((b) => label(b) === name);
  const fits = (what) => {
    const foot = document.querySelector('.fs-foot')?.getBoundingClientRect();
    const body = document.querySelector('.fs-body');
    if (!foot || foot.bottom > innerHeight + 1 || foot.right > innerWidth + 1) out.push(`${what}: the buttons are off the screen`);
    if (body && body.scrollWidth > body.clientWidth + 1) out.push(`${what}: scrolls sideways`);
  };
  try {
    set({ onboarding: true, boot: { ...S.boot, root: null }, settings: { ...S.settings, crash_reports: 'ask' } });
    await settle(400);
    if (!button('Next')?.disabled) out.push('goes on without OMSI 2');
    if (document.querySelectorAll('.fs-way').length !== 3) out.push('not three ways to OMSI 2');
    fits('no OMSI 2');
    set({ boot: saved.boot });
    await settle(400);
    for (const step of ['OMSI 2', 'graphics', 'controls', 'driving']) {
      fits(step);
      const taken = dropRoot('/dropped');
      if (!!taken !== (step === 'OMSI 2')) out.push(`${step}: a dropped folder is ${taken ? '' : 'not '}taken`);
      await taken;
      const next = button('Next');
      if (!next || next.disabled) return [...out, `${step}: no way on`];
      next.click();
      await settle(200);
    }
    fits('start');
    if (!button('Start driving')?.disabled) out.push('goes on without an answer about crash reports');
    button('No')?.click();
    await settle(200);
    if (button('Start driving')?.disabled !== false) out.push('the first drive cannot start');
    button('See the launcher first')?.click();
    for (let i = 0; i < 50 && S.onboarding; i++) await settle(100);
    await settle(100);
    if (S.onboarding || document.querySelector('.fs') || S.page !== 'home') out.push('does not end on the Home page');
    if (S.settings.min_fps !== 45) out.push('the settings were not taken');
  } finally {
    set({ ...saved, onboarding: false, rootLook: null, toasts: [] });
    await settle(200);
  }
  return out;
}

export async function run({ themes = ['dark', 'light'], layouts = LAUNCHER_LAYOUTS.map(([id]) => id), check = ['options', 'use'] } = {}) {
  const report = {};
  const clock = S.settings?.time_format;
  try {
    for (const theme of themes) for (const time_format of theme === themes[0] ? ['24h', '12h'] : ['24h']) for (const layout of layouts) {
      localStorage.setItem('theme', theme);
      remember('launcher_layout', layout);
      applyTheme();
      set({ page: 'profile' });
      await settle(100);
      set({ page: 'drive' });
      await settle(100);
      set({ settings: { ...S.settings, time_format } });
      await settle(800);
      const where = `${innerWidth}x${innerHeight} ${theme}${time_format === '12h' ? ' 12-hour' : ''} ${layout}`;
      const out = [];
      if (check.includes('options') && theme === themes[0] && time_format === '24h') out.push(...(await options(where)));
      if (check.includes('use')) {
        const steps = [...document.querySelectorAll('.page-drive .drive-step')];
        for (const step of steps.length ? steps : [null]) {
          step?.click();
          await settle(500);
          const w = step ? `${where} (${label(step).replace(/^\d/, '')})` : where;
          out.push(...scan(w), ...(await exercise(w)));
        }
      }
      report[where] = [...new Set(out)];
    }
  } finally {
    set({ settings: { ...S.settings, time_format: clock } });
  }
  report['duplicate tour numbers'] = await duplicateTourNumbers();
  report['set up my game'] = await autoSetup();
  report['first start'] = await firstStart();
  report['duty date'] = await dateOutsideTheMapsYears();
  report['transport modes'] = transportModes();
  const primaryCases = [
    [[], false],
    [[{ name: 'Quicksave', file: 'q', saved: 1, slot: false, editable: true }], false],
    [[{ name: 'Last situation', file: 'laststn.osn', saved: 2, slot: false, editable: true }], true],
    [[{ name: 'Quicksave', file: 'q', saved: 1, slot: false, editable: true }, { name: 'Last situation', file: 'laststn.osn', saved: 2, slot: false, editable: true }], true],
  ];
  report['continue is primary for an active duty'] = primaryCases
    .filter(([list, want]) => continueIsPrimary(list) !== want)
    .map(([list]) => `unexpected primary state for ${list.map((x) => x.name).join(', ') || 'no saves'}`);
  report['mobile continue and start'] = await mobileContinuePrimary();
  // (the launcher's window is at least 960 wide, and phones have a picker of their own)
  if (innerWidth >= 960) report['server-only bus picker'] = await serverOnlyBusPicker();
  report['map picker favourites'] = await mapPickerFavourites();
  try { await checkSetvarPresets(); report['Setvar presets by livery'] = []; }
  catch (e) { report['Setvar presets by livery'] = [e.message]; }
  try { await hostLaunchStaysOnDrive(); report['host launch stays on Drive'] = []; }
  catch (e) { report['host launch stays on Drive'] = [e.message]; }
  return report;
}
