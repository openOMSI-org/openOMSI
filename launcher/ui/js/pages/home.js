// Home: the first page. The chosen map's picture (backdrop.js) over the duty as it stands, with
// Continue and Start; under it what is installed, the way to the other pages and what is new.
// Every text here is one the launcher had already (page names and descriptions, "What's new",
// "Quality preset", "Show all"), so it needs no new translation.

import { html, useEffect, useState } from '../../vendor/preact-htm.js';
import { useStore, set } from '../store.js';
import { t, clockTime, longDate } from '../i18n.js';
import { Icon } from '../icons.js';
import { Button } from '../ui.js';
import { call } from '../api.js';
import { curBus, curLine, curTour, mapName, weatherName, loadLines } from '../data.js';
import { usePhoto, MapCover, PhotoLayer, PhotoCredit } from '../backdrop.js';
import { mapPicture } from './drive.js';
import { headlines } from '../markdown.js';
import { createReleaseCache } from '../home-news.js';
import { openChangelog } from '../changelog.js';
import { withoutMaker } from './bus-list.js';
import { StartBar } from './drive-classic.js';
import { PresetRow } from './settings.js';
import { AutoSetupOffer, openAutoSetup } from './auto-setup.js';
import { WheelDirectionOffer } from './wheel-direction.js';
import { NextShift } from './roster.js';

const SHORTCUTS = [
  ['depot', 'Depot', 'garage', 'Your own buses: each keeps its number plate, its kilometres and the state you left it in.'],
  ['multiplayer', 'Servers', 'globe', 'Manage server addresses and lists. Select a server, then choose your bus on Drive.'],
  ['mods', 'Mods', 'puzzle', 'A bus, a map, scenery, a whole OMSI folder - as a folder or a .zip, .7z or .rar. The original OMSI 2 folder is never written to.'],
  ['plugins', 'Plugins', 'power', "Lua and OMSI plugins in the game's plugins folders. One switched off here is left out of the next game; its files and settings stay."],
  ['controls', 'Controls', 'keyboard', 'Your wheel, pedals, gamepad or button box: set them up, give their buttons what they do and check that they answer.'],
  ['tutorials', 'Tutorials', 'book', "OMSI 2's lessons: driving the bus, the stops, the ticket printer and the timetable."],
];

// (the release list is asked of GitHub: once a session is enough for the Home page)
const releases = createReleaseCache(() => call('versions'));
function useNews() {
  const [list, setList] = useState(releases.read);
  useEffect(() => releases.subscribe(setList), []);
  const r = list?.find((x) => x.current) || list?.[0];
  return r ? { version: r.version, items: headlines(r.notes) } : null;
}

function Chip({ icon, children }) {
  return html`<span class="home-chip"><${Icon} name=${icon} size=${16} /><span class="ellipsis">${children}</span></span>`;
}

function Hero() {
  const s = useStore();
  const c = s.choice;
  const v = curBus();
  const line = curLine();
  const tour = curTour();
  const joined = c.lan_mode === 'join';
  const file = ((joined && c.lan_map) || c.map || '').replace(/\\/g, '/');
  const map = file && mapName(file);
  const photo = usePhoto(!file);
  const service = c.free ? t('Free drive') : [line && `${t('Line')} ${line.name}`, tour && `${t('Tour')} ${tour.number}`].filter(Boolean).join(' | ');
  const when = joined ? `${c.lan_server?.time || ''} ${t("(the server's clock)")}` : `${clockTime(c.time, s.settings?.time_format)}, ${longDate(c.date)}`;
  const weather = joined ? c.lan_server?.weather || t("the map's (the server's)") : weatherName(c.weather, s.weather);
  return html`<header class=${'home-hero' + (photo ? ' has-photo' : '')}>
    ${file ? html`<${MapCover} src=${mapPicture(file)} />` : html`<${PhotoLayer} photo=${photo} />`}
    <div class="home-hero-body">
      ${s.config?.profile && html`<span class="home-eyebrow ellipsis">${s.config.profile}</span>`}
      <b class="home-title ellipsis">${map || 'openOMSI'}</b>
      <div class="home-chips">
        ${v && html`<${Chip} icon="bus">${withoutMaker(v.name, v.manufacturer)}</${Chip}>`}
        ${service && html`<${Chip} icon="route">${service}</${Chip}>`}
        <${Chip} icon="clock">${when}</${Chip}>
        ${weather && html`<${Chip} icon="cloud">${weather}</${Chip}>`}
      </div>
      <div class="home-actions">
        <${Button} big icon="route" label="Drive" onClick=${() => set({ page: 'drive' })} />
        <${StartBar} step="duty" go=${() => {}} actionsOnly />
      </div>
    </div>
    <${PhotoCredit} class="home-credit" photo=${photo} />
  </header>`;
}

export function HomePage() {
  const s = useStore();
  const c = s.choice;
  useEffect(() => {
    loadLines();
  }, [c?.map, c?.date]);
  const news = useNews();
  if (!c) return null;
  const stats = [
    ['map', s.maps?.length, 'Maps'],
    ['bus', s.vehicles?.length, 'Buses'],
    ['route', s.lines?.list?.length, 'Lines'],
  ];
  return html`<h1 class="sr-only">${t('Home')}</h1>
    <${Hero} />
    <${AutoSetupOffer} />
    <${WheelDirectionOffer} />
    <${NextShift} />
    <div class="home-grid">
      <div class="home-main">
        <div class="home-stats">
          ${stats.map(([icon, n, label]) => html`<div class="home-stat"><span class="home-icon"><${Icon} name=${icon} /></span><div><b>${n ?? '-'}</b><span>${t(label)}</span></div></div>`)}
        </div>
        <div class="home-links">
          ${SHORTCUTS.map(([page, title, icon, text]) => html`<button type="button" class="home-link" onClick=${() => set({ page })}>
            <span class="home-icon"><${Icon} name=${icon} /></span>
            <span class="home-link-text"><b>${t(title)}</b><span>${t(text)}</span></span>
            <${Icon} name="right" size=${18} />
          </button>`)}
        </div>
      </div>
      <aside class="home-side">
        <section class="home-card">
          <h2><${Icon} name="star" size=${18} />${t("What's new")}${news?.version ? html` <span class="muted">${news.version}</span>` : ''}</h2>
          ${news?.items?.length > 0 && html`<ul class="home-news">${news.items.map((x) => html`<li>${x}</li>`)}</ul>`}
          <${Button} kind="ghost" icon="history" label="Show all" onClick=${openChangelog} />
        </section>
        <section class="home-card">
          <h2><${Icon} name="sliders" size=${18} />${t('Graphics')}</h2>
          <${PresetRow} />
          <${Button} kind="ghost" icon="star" label="Set up my game" onClick=${openAutoSetup} />
          <${Button} kind="ghost" icon="sliders" label="More" onClick=${() => set({ page: 'settings' })} />
        </section>
      </aside>
    </div>`;
}
