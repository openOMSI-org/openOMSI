// The launcher's frame: the menu on the left, the page beside it, messages in the corner.

import { html, render, useState, useEffect } from '../vendor/preact-htm.js';
import { useStore, set, S, remembered, remember } from './store.js';
import { t, plainText } from './i18n.js';
import { Icon } from './icons.js';
import { Spinner } from './ui.js';
import { boot, installMod, jobRunning, fitWindow, launcherLayout } from './data.js';
import { DrivePage } from './pages/drive.js';
import { DepotPage } from './pages/depot.js';
import { CareerPage } from './pages/career.js';
import { CompaniesPage } from './pages/companies.js';
import { MultiplayerPage } from './pages/multiplayer.js';
import { FriendsPage, watchFriends } from './pages/friends.js';
import { watchCompanies } from './pages/shared-news.js';
import { ProfilePage } from './pages/profile.js';
import { ModsPage } from './pages/mods.js';
import { PluginsPage } from './pages/plugins.js';
import { TroubleshootPage, problems } from './pages/troubleshoot.js';
import { SettingsPage } from './pages/settings.js';
import { ControlsPage } from './pages/controls.js';
import { GamesPage } from './pages/games.js';
import { TutorialsPage } from './pages/tutorials.js';
import { AddonsPage } from './pages/addons.js';
import { TimetablePage } from './pages/timetable.js';
import { SetupPage } from './pages/setup.js';
import { FirstStart, dropRoot } from './pages/first-start.js';
import { MobileApp } from './mobile/mobile.js';
import { Onboarding } from './mobile/onboarding.js';
import { AutoSetupDialog } from './pages/auto-setup.js';
import { GameEndDialogs, watchGameEnds } from './crash.js';
import { CrashReportsQuestion } from './crash-reports.js';
import { SessionMods } from './session-mods.js';
import { StoreUpdateDialog, UpdateDialog, startUpdates } from './updates.js';
import { ChangelogDialog } from './changelog.js';
import { SmartNews, offerSmart } from './smart-news.js';
import { HomePage } from './pages/home.js';
import { Backdrop, restPhotos } from './backdrop.js';
import { WindowButtons } from './window-buttons.js';
import { onPhone, onDrop, inTauri, call } from './api.js';

// (the phone app, or `?phone` for a look at it in a browser)
const PHONE = onPhone || new URLSearchParams(location.search).has('phone');
if (PHONE) document.documentElement.classList.add('phone');

// The menu's entries; the pages of one share it as tabs.
const SECTIONS = [
  ['Home', 'home', [['home', 'Home', HomePage]]],
  ['Drive', 'bus', [['drive', 'Drive', DrivePage]]],
  ['Career', 'badge', [['career', 'Career', CareerPage]]],
  ['Depot', 'garage', [['depot', 'Depot', DepotPage], ['companies', 'Companies', CompaniesPage]]],
  ['Multiplayer', 'globe', [['multiplayer', 'Servers', MultiplayerPage], ['friends', 'Friends', FriendsPage]]],
  ['Running games', 'gamepad', [['games', 'Running games', GamesPage]]],
  ['Content', 'puzzle', [['mods', 'Mods', ModsPage], ['plugins', 'Plugins', PluginsPage], ['addons', 'Add-ons', AddonsPage], ['timetable', 'Timetable', TimetablePage]]],
  ['Settings', 'sliders', [['settings', 'Settings', SettingsPage], ['controls', 'Controls', ControlsPage], ['setup', 'Setup', SetupPage]]],
  ['Help', 'book', [['tutorials', 'Tutorials', TutorialsPage], ['troubleshoot', 'Troubleshooting', TroubleshootPage]]],
];

const PAGES = [...SECTIONS.flatMap(([, , pages]) => pages), ['profile', 'Profile', ProfilePage]];

const hasPage = (pages, id) => pages.some((x) => x[0] === id);

function pageCount(s, id) {
  if (id === 'games') return s.poll.instances?.length || 0;
  if (id === 'friends') return s.friends?.list?.asks.length || 0;
  if (id === 'companies') return s.companyNotices?.length || 0;
  if (id === 'mods') return s.poll.jobs?.filter(jobRunning).length || 0;
  return id === 'troubleshoot' ? problems(s).length : 0;
}

function Sidebar() {
  const s = useStore();
  const p = s.profile;
  const played = s.poll.instances?.length > 0 || s.poll.ended?.length > 0;
  const sections = SECTIONS.filter(([, , pages]) => pages[0][0] !== 'games' || played || s.page === 'games');
  const name = s.config?.profile || '';
  const [icons, setIcons] = useState(() => remembered('sidebar', window.innerWidth < 1380 ? 'icons' : 'full') === 'icons');
  const flip = () => {
    setIcons(!icons);
    remember('sidebar', icons ? 'full' : 'icons');
  };
  return html`<nav class=${'sidebar' + (icons ? ' icons' : '')}>
    <div class="brand"><img src="logo.svg" alt="" /><img class="wordmark" src="wordmark.svg" alt="openOMSI" /><div><b>open<em>OMSI</em></b><small>${t('Launcher')} ${s.boot?.version || ''}</small></div></div>
    ${sections.map(([label, icon, pages]) => {
      const count = pages.reduce((n, [id]) => n + pageCount(s, id), 0);
      const on = hasPage(pages, s.page);
      return html`<button key=${label} class=${'nav-item' + (on ? ' active' : '')} aria-current=${on ? 'page' : undefined} onClick=${() => set({ page: pages[0][0] })} title=${t(label)}>
        <${Icon} name=${icon} /><span class="label">${t(label)}</span>${count > 0 && html`<span class="count">${count}</span>`}
      </button>`;
    })}
    <div class="nav-fill"></div>
    <button class="nav-item sidebar-toggle" onClick=${flip} title=${t(icons ? 'Expand the menu' : 'Collapse the menu')} aria-expanded=${!icons}>
      <${Icon} name=${icons ? 'right' : 'left'} /><span class="label">${t('Collapse the menu')}</span>
    </button>
    <button class=${'driver-chip' + (s.page === 'profile' ? ' active' : '')} onClick=${() => set({ page: 'profile' })} title=${t('Profile')}>
      <span class="avatar">${(name[0] || '?').toUpperCase()}</span>
      <span class="who"><b>${name || t('No driver')}</b><span>${p ? t('Level {n}', { n: p.level }) : t('Choose a driver')}</span></span>
      ${s.friends && html`<span class=${'steam' + (s.friends.signed_in ? ' on' : '')} title=${s.friends.signed_in ? 'Steam' : t('Sign in through Steam')}><${Icon} name="steam" /></span>`}
    </button>
  </nav>`;
}

function SectionTabs() {
  const s = useStore();
  const [label, , pages] = SECTIONS.find((x) => hasPage(x[2], s.page)) || ['', '', []];
  if (pages.length < 2) return null;
  return html`<nav class="segmented section-tabs" aria-label=${t(label)}>
    ${pages.map(([id, name]) => {
      const count = pageCount(s, id);
      return html`<button key=${id} class=${s.page === id ? 'on' : ''} aria-current=${s.page === id ? 'page' : undefined} onClick=${() => set({ page: id })}>${t(name)}${count > 0 && html`<span class="count">${count}</span>`}</button>`;
    })}
  </nav>`;
}

function Toasts() {
  const s = useStore();
  return html`<div class="toasts">${s.toasts.map((x) => html`<div class=${'toast ' + x.kind}><${Icon} name=${x.kind === 'error' ? 'alert' : x.kind === 'ok' ? 'check' : 'info'} /><div class="selectable">${x.text}</div></div>`)}</div>`;
}

function useFocused() {
  const [focused, setFocused] = useState(() => document.hasFocus());
  useEffect(() => {
    const on = () => setFocused(true);
    const off = () => setFocused(false);
    addEventListener('focus', on);
    addEventListener('blur', off);
    return () => {
      removeEventListener('focus', on);
      removeEventListener('blur', off);
    };
  }, []);
  return focused;
}

function App() {
  const s = useStore();
  const focused = useFocused();
  useEffect(() => {
    if (inTauri && (s.ready || s.errors.boot)) call('assistant_window', { on: s.ready && !!s.onboarding }).catch(() => {});
  }, [s.ready, s.onboarding, s.errors.boot]);
  if (!s.ready) {
    return html`<${WindowButtons} /><div class="splash">${s.errors.boot ? html`<div class="notice danger" style="max-width:520px">${s.errors.boot}</div>` : html`<${Spinner} />`}</div>`;
  }
  if (PHONE) return html`${s.onboarding ? html`<${Onboarding} />` : html`<${MobileApp} />`}<${SmartNews} /><${AutoSetupDialog} /><${GameEndDialogs} /><${CrashReportsQuestion} /><${SessionMods} /><${UpdateDialog} /><${StoreUpdateDialog} /><${Toasts} />`;
  if (s.onboarding) return html`<${FirstStart} /><${Toasts} />`;
  const page = PAGES.find((x) => x[0] === s.page) || PAGES[0];
  const Page = page[2];
  const resting = !s.boot?.selftest && s.settings?.launcher_rest !== false && s.poll.instances?.length > 0 && !focused;
  restPhotos(resting);
  return html`<${WindowButtons} /><div class="shell">
    <${Sidebar} />
    <main class="main">
      <${Backdrop} hidden=${resting || page[0] === 'home' || page[0] === 'career' || (page[0] === 'drive' && launcherLayout() === 'v2')} />
      ${!resting && html`<${SectionTabs} />`}
      <div class=${'page page-' + page[0]} key=${s.page} hidden=${resting}><${Page} /></div>
      ${resting && html`<div class="splash resting"><${Icon} name="bus" size=${40} /><p>${t('The launcher rests while you drive, so that the game has the graphics card to itself. It is back as soon as the game ends.')}</p></div>`}
    </main>
    <${SmartNews} />
    <${AutoSetupDialog} />
    <${GameEndDialogs} />
    <${CrashReportsQuestion} />
    <${SessionMods} />
    <${UpdateDialog} />
    <${ChangelogDialog} />
    <${Toasts} />
  </div>`;
}

plainText(document.body);
fitWindow();
let fitting = 0;
addEventListener('resize', () => {
  clearTimeout(fitting);
  fitting = setTimeout(fitWindow, 100);
});
render(html`<${App} />`, document.getElementById('app'));
// (the launcher's watch for a window that stays empty waits for this first frame, #2713)
if (inTauri) requestAnimationFrame(() => call('page_ready').catch(() => {}));
watchGameEnds();
onDrop(
  (paths) => {
    if (S.onboarding) return dropRoot(paths[0]);
    if (!S.ready || S.page === 'setup') return;
    set({ page: 'mods' });
    paths.forEach(installMod);
  },
  (over) => over !== S.dropOver && set({ dropOver: over }),
);
boot()
  .then(() => (S.boot?.selftest ? import('./selftest.js').then((m) => m.selftest()) : (startUpdates(), watchFriends(), watchCompanies(), offerSmart())))
  .catch((e) => set({ errors: { ...S.errors, boot: String(e.message || e) } }));

// (the page follows the system's light or dark look when asked to)
matchMedia('(prefers-color-scheme: light)').addEventListener('change', () => import('./data.js').then((d) => d.applyTheme()));
