// The first start on a computer: OMSI 2 found, the game set up, the first drive one click away.

import { html, useState, useEffect } from '../../vendor/preact-htm.js';
import { S, set, toast, remember, useStore } from '../store.js';
import { t } from '../i18n.js';
import { call, ownWindow, inTauri } from '../api.js';
import { Icon } from '../icons.js';
import { Button, Notice, Select, Spinner } from '../ui.js';
import { cached, curBus, loadContent, mapName, saveSettings, start } from '../data.js';
import { PhotoCredit } from '../backdrop.js';
import { AutoSetupQuestion, STEPS, autoSetupOffered, useAutoSetup } from './auto-setup.js';
import { withoutMaker } from './bus-list.js';
import { SteamCard } from './steam.js';
import { CrashReportsChoice } from '../crash-reports.js';

const STORE = 'https://store.steampowered.com/app/252530/';
const QUESTIONS = STEPS.filter(([id]) => id !== 'end');
const BANNER = { credit: 'Neokill' };
const STOPS = ['OMSI 2', 'Graphics', 'Controls', 'Driving', 'Start'];

let looks = Promise.resolve();
let picking = false;
let finding = false;

/** The OMSI 2 folder at `path`; without one, the usual places are searched again. */
export function takeRoot(path = '') {
  if (!path && S.rootLook?.busy) return looks;
  return (looks = looks.then(() => look(path)));
}

/** A folder dropped on the window: only the first page looks for OMSI 2. */
export const dropRoot = (path) => (finding && path ? takeRoot(path) : null);

async function look(path) {
  set({ rootLook: { busy: true } });
  let missing = null;
  try {
    const r = await call('config_save', { root: path, game: S.config?.game || '' });
    if (!r.saved) missing = r.missing;
    else {
      set({ config: r.config, boot: { ...S.boot, root: r.root, root_error: r.root_error, game: r.game } });
      if (r.root) {
        set({ maps: null, vehicles: null });
        loadContent();
      }
    }
  } catch (e) {
    toast(t(e.message), 'error');
  }
  set({ rootLook: { missing } });
}

function Route({ step }) {
  return html`<ol class="fs-route">${STOPS.map((name, i) => html`<li class=${i < step ? 'done' : i === step ? 'on' : ''} aria-current=${i === step ? 'step' : undefined}>
    <i>${i < step ? html`<${Icon} name="check" size=${14} />` : i === step ? html`<${Icon} name="bus" size=${16} />` : ''}</i><span>${name === 'OMSI 2' ? name : t(name)}</span>
  </li>`)}</ol>`;
}

function Way({ icon, title, help, onClick, open, children }) {
  return html`<div class=${'fs-way' + (open ? ' on' : '')}>
    <button type="button" class="auto-choice" aria-expanded=${children ? !!open : undefined} onClick=${onClick}>
      <${Icon} name=${icon} size=${26} /><span class="grow"><b>${t(title)}</b><span>${t(help)}</span></span>
    </button>
    ${open && children}
  </div>`;
}

function Content() {
  const s = useStore();
  const p = s.vehiclesProgress;
  const tile = (icon, list, label) => html`<div class="home-stat"><span class="home-icon"><${Icon} name=${icon} /></span>
    <div><b>${list ? list.length : html`<${Spinner} />`}</b><span>${t(label)}</span></div></div>`;
  return html`<div class="fs-found">
    <div class="auto-computer"><${Icon} name="check" size=${20} /><b>${t('OMSI 2 was found.')}</b></div>
    <div class="muted small selectable">${s.boot.root}</div>
    <div class="fs-tiles">${tile('map', s.maps, 'Maps')}${tile('bus', s.vehicles, 'Buses')}</div>
    ${!s.vehicles && p?.total > 0 && html`<div class="progress"><div style=${`width:${((p.done * 100) / p.total).toFixed(1)}%`}></div></div>`}
  </div>`;
}

function FindOmsi() {
  const s = useStore();
  const [steam, setSteam] = useState(false);
  const look = s.rootLook || {};
  const browse = async () => {
    picking = true;
    const p = await call('pick_folder', { title: t('Choose the OMSI 2 folder') }).catch(() => null);
    if (p) await takeRoot(p);
    // (the window's focus comes back with the closed dialog: no search of its own for that)
    setTimeout(() => (picking = false), 500);
  };
  useEffect(() => {
    finding = true;
    return () => (finding = false);
  }, []);
  // back from Steam or the file manager: it may be installed now
  useEffect(() => {
    if (s.boot.root) return;
    const back = () => picking || takeRoot();
    addEventListener('focus', back);
    return () => removeEventListener('focus', back);
  }, [!s.boot.root]);
  const problem = look.missing?.length > 0 && html`<${Notice} kind="danger"><div>${t('This is not a complete OMSI 2 installation.')}</div><div class="muted small">${look.missing.slice(0, 6).join(', ')}</div></${Notice}>`;
  if (s.boot.root) {
    return html`<${Content} />${problem}
      <div><${Button} small kind="ghost" icon="folder" label="Choose another folder" disabled=${look.busy} onClick=${browse} /></div>`;
  }
  return html`<p class="ob-lead">${t('openOMSI plays the content of your own copy of OMSI 2 (Steam or another copy): the game itself is not included.')}</p>
    ${problem}
    <${Way} icon="folder" title="I already have it: choose the folder" help="Or drop the folder onto this window." onClick=${browse} />
    <${Way} icon="steam" title="Download from Steam" help="Your own copy, from your Steam account" open=${steam} onClick=${() => setSteam(!steam)}><${SteamCard} /></${Way}>
    <${Way} icon="external" title="I do not have OMSI 2 yet" help="It is sold on Steam. Install it, then come back here: it is found by itself." onClick=${() => call('open_url', { url: STORE }).catch((e) => toast(t(e.message), 'error'))} />
    <div class="row muted small">${look.busy && html`<${Spinner} />`}<${Button} small kind="ghost" icon="search" label="Check again" disabled=${look.busy} onClick=${() => takeRoot()} /></div>`;
}

function Ready({ setup, reports, setReports }) {
  const s = useStore();
  const bus = curBus();
  const chip = (icon, text) => html`<span class="home-chip fs-chip"><${Icon} name=${icon} size=${16} />${text}</span>`;
  return html`${s.vehicles && s.maps
      ? bus && html`<div class="home-chips">${chip('map', mapName(s.choice.map))}${chip('bus', withoutMaker(bus.name, bus.manufacturer))}</div>`
      : html`<div class="row muted small"><${Spinner} />${t('Reading the buses…')}</div>`}
    <${AutoSetupQuestion} now="end" setup=${setup} />
    <${CrashReportsChoice} value=${reports} onChange=${setReports} />`;
}

export function FirstStart() {
  const s = useStore();
  const [step, setStep] = useState(0);
  const setup = useAutoSetup();
  const [reports, setReports] = useState(s.settings.crash_reports);
  const last = step === STOPS.length - 1;
  const lesson = Array.isArray(s.cache.tutorials) ? s.cache.tutorials[0] : null;
  useEffect(() => {
    if (s.boot.root) cached('tutorials', 'tutorials');
  }, [s.boot.root]);
  const leave = () => {
    remember('onboarded', '1');
    // (without OMSI 2 the settings are still to be chosen, once it is there)
    if (S.boot.root) autoSetupOffered();
    set({ onboarding: false, rootLook: null, page: S.boot.root ? 'home' : 'setup' });
  };
  const go = async (drive) => {
    if (!(await saveSettings({ crash_reports: reports })) || !(await setup.apply())) return;
    leave();
    if (drive) start(drive);
  };
  const title = step === 0 ? 'Welcome to openOMSI' : last ? 'All set!' : QUESTIONS[step - 1][1];
  const ready = !setup.busy && setup.plans && reports !== 'ask';
  const canDrive = ready && s.maps?.length > 0 && s.vehicles?.length > 0 && !!curBus();
  return html`<div class=${'fs' + (inTauri ? ' fs-window' : '')}>
    <main class="fs-card">
      ${inTauri && html`<button type="button" class="fs-close" title=${t('Close')} aria-label=${t('Close')} onClick=${() => ownWindow().close()}><${Icon} name="x" size=${18} /></button>`}
      <div class="fs-banner" data-tauri-drag-region="deep"><img src="first-start.jpg" alt="" /><${PhotoCredit} class="home-credit" photo=${BANNER} /></div>
      <header class="fs-head" data-tauri-drag-region="deep">
        <img class="fs-logo" src="logo.svg" alt="" />
        <${Route} step=${step} />
        <div class="fs-language"><${Select} raw value=${s.settings.language} options=${(s.boot.languages || []).map((l) => [l.code, l.name])} onChange=${(language) => saveSettings({ language })} /></div>
      </header>
      <div class="fs-body" key=${step}>
        <h1>${t(title)}</h1>
        ${step === 0 ? html`<${FindOmsi} />` : last ? html`<${Ready} setup=${setup} reports=${reports} setReports=${setReports} />` : html`<${AutoSetupQuestion} now=${QUESTIONS[step - 1][0]} setup=${setup} />`}
      </div>
      <footer class="fs-foot">
        ${step > 0 && html`<${Button} icon="left" label="Back" disabled=${setup.busy} onClick=${() => setStep(step - 1)} />`}
        ${step === 0 && html`<${Button} kind="ghost" label="Not now" onClick=${leave} />`}
        <span class="grow"></span>
        ${last
          ? html`<${Button} kind="ghost" label="See the launcher first" disabled=${!ready} onClick=${() => go()} />
              ${lesson && html`<${Button} big icon="book" label="Start the tutorial" disabled=${!ready} onClick=${() => go({ tutorial: lesson.number })} />`}
              <${Button} big kind="primary" icon="play" label="Start driving" disabled=${!canDrive} onClick=${() => go({ line: null, tour: null, trip: null, whole_tour: false })} />`
          : html`<${Button} big kind="primary" label="Next" disabled=${step === 0 ? !s.boot.root : !setup.plans} onClick=${() => setStep(step + 1)} />`}
      </footer>
    </main>
  </div>`;
}
