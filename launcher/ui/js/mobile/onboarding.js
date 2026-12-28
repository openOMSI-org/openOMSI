// The phone's first start without OMSI 2: what openOMSI needs and how to copy it onto the
// phone, as the iPhone's onboarding (apple/Shared/Views/Onboarding.swift).

import { html, useState, useEffect, useRef } from '../../vendor/preact-htm.js';
import { S, set, remember, toast } from '../store.js';
import { t, bytes } from '../i18n.js';
import { call } from '../api.js';
import { Icon } from '../icons.js';
import { Button, Notice } from '../ui.js';
import { loadContent, saveSettings } from '../data.js';
import { CrashReportsChoice } from '../crash-reports.js';
import { SteamCard } from '../pages/steam.js';

// OMSI 2 without add-ons is 4.4 GB on the disk
const COPY_SIZE = 4.5e9;

export function Onboarding() {
  const [step, setStep] = useState(0);
  const finish = (page) => {
    remember('onboarded', '1');
    set({ onboarding: false, ...(page && { page }) });
  };
  return html`<div class="onboarding">
    <div class="ob-dots">${[0, 1, 2].map((i) => html`<i class=${i === step ? 'on' : ''}></i>`)}</div>
    <div class="ob-col">
      ${step === 0 ? html`<${Welcome} next=${() => setStep(1)} choose=${() => finish('setup')} />`
        : step === 1 ? html`<${Copy} back=${() => setStep(0)} later=${() => finish('setup')} found=${() => setStep(2)} />`
        : html`<${Ready} go=${() => finish('drive')} />`}
    </div>
  </div>`;
}

function Welcome({ next, choose }) {
  return html`<div class="stack ob-center">
    <img class="ob-logo" src="app-logo.png" alt="openOMSI" />
    <h1>${t('Welcome to openOMSI')}</h1>
    <p class="ob-lead">${t('Drive the buses of OMSI 2 wherever you are: its maps, its buses and its lines, at your fingertips.')}</p>
    <${Notice}>${t('openOMSI plays the content of your own copy of OMSI 2 (Steam or another copy): the game itself is not included.')}</${Notice}>
    <${Button} kind="primary" big wide icon="right" label="Get started" onClick=${next} />
    <${Button} kind="ghost" wide label="I already have it: choose the folder" onClick=${choose} />
  </div>`;
}

function Copy({ back, later, found }) {
  const [missing, setMissing] = useState([]);
  const [way, setWay] = useState('');
  const [free, setFree] = useState(S.boot?.free_bytes);
  const live = useRef(true);
  const busy = useRef(false);
  const target = S.boot?.content_dir && `${S.boot.content_dir}/OMSI 2`;
  const shown = (target || 'openOMSI/OMSI 2').replace(/^\/storage\/emulated\/\d+\//, '');
  // the store build keeps OMSI 2 in Android/data, which only the Files app may write to (FilesProvider)
  const inData = /(^|\/)Android\/data\//.test(shown);
  const folder = shown.replace(/\/OMSI 2$/, '');
  // saves only a folder that is there, one search at a time, nothing once the step is left
  const look = async () => {
    if (!target || document.hidden || busy.current || !live.current) return;
    busy.current = true;
    try {
      const there = await call('list_dir', { path: target }).then(() => true, () => false);
      if (!live.current) return;
      if (!there) return setMissing([]);
      const r = await call('config_save', { root: target, game: S.config?.game || '' }).catch(() => null);
      if (!r || !live.current) return;
      if (!r.saved) return setMissing(r.missing || []);
      setMissing([]);
      if (!r.root) return;
      set({ config: r.config, boot: { ...S.boot, root: r.root, root_error: r.root_error, game: r.game } });
      loadContent();
      found();
    } finally {
      busy.current = false;
    }
  };
  // back from the settings or the Files app: look again, and at the space too
  const returned = () => {
    look();
    if (!document.hidden) call('bootstrap').then((b) => live.current && setFree(b.free_bytes)).catch(() => {});
  };
  useEffect(() => {
    live.current = true;
    look();
    const timer = setInterval(look, 3000);
    document.addEventListener('visibilitychange', returned);
    return () => {
      live.current = false;
      clearInterval(timer);
      document.removeEventListener('visibilitychange', returned);
    };
  }, []);
  // (a copy under way has taken its part of the space already)
  const lacking = free > 0 && !missing.length ? COPY_SIZE - free : 0;
  return html`<div class="stack">
    <div>
      <h1>${t('Copy OMSI 2 onto this device')}</h1>
      <p class="ob-lead">${t('openOMSI needs the whole OMSI 2 folder of your computer: the one with Omsi.exe, maps and Vehicles in it.')}</p>
      <p class="ob-lead">${t('The copy takes about {size}, more with add-ons.', { size: bytes(COPY_SIZE) })}</p>
    </div>
    <${Notice}>${t('On Steam: right-click OMSI 2, then Manage, then Browse local files.')}</${Notice}>
    <dl class="facts card ob-facts">
      <dt>${t('OMSI 2 folder')}</dt><dd class="selectable">${shown}</dd>
      ${free > 0 && html`<dt>${t('Free space')}</dt><dd>${bytes(free)}</dd>`}
    </dl>
    ${lacking > 0 && html`<${Notice} kind="danger">${t('Not enough free space for OMSI 2. Free up at least {size} more before you copy it.', { size: bytes(lacking) })}</${Notice}>`}
    <div class="ob-label">${t('How to copy it')}</div>
    <p class="ob-lead">${t('Choose the way that suits you. Each one tells what it asks of you.')}</p>
    ${ways(folder, inData).map((w) => html`<${Way} key=${w.id} ...${w} open=${way === w.id} toggle=${() => setWay(way === w.id ? '' : w.id)} />`)}
    ${missing.length > 0
      ? html`<${Notice} kind="warn"><div>${t('OMSI 2 is there but not complete yet: is the copy still running?')}</div><div class="muted small">${missing.join(', ')}</div></${Notice}>`
      : html`<div class="row muted"><span class="spinner"></span><span class="grow">${t('Looking for OMSI 2: it is found by itself once the copy is done.')}</span></div>`}
    <div class="row wrap">
      <${Button} kind="ghost" icon="left" label="Back" onClick=${back} />
      <span class="grow"></span>
      <${Button} kind="ghost" label="Check again" onClick=${look} />
      <${Button} kind="ghost" label="Not now" onClick=${later} />
    </div>
  </div>`;
}

function ways(folder, inData) {
  const list = [
    {
      id: 'usb',
      icon: 'link',
      title: 'From a computer, with a USB cable',
      means: 'The surest way. You need the computer and a cable that carries data.',
      steps: [
        'Connect the phone to the computer with a USB cable and choose File transfer on the phone.',
        "On the computer, open the phone's internal storage.",
        inData ? ['Drag the OMSI 2 folder into {path}.', { path: folder }] : 'Drag the OMSI 2 folder onto openOMSI.',
      ],
    },
    {
      id: 'steam',
      icon: 'download',
      title: 'Download from Steam',
      means: 'No computer needed. Only if you bought OMSI 2 on Steam; the download is several gigabytes, and your mods are not in it.',
      body: html`<${SteamCard} />`,
    },
  ];
  if (!inData) {
    list.splice(1, 0, {
      id: 'drive',
      icon: 'folder',
      title: 'From a USB drive',
      means: 'No cable to the computer needed, only a drive or card that fits the phone.',
      steps: [
        'Copy the OMSI 2 folder onto a USB drive or an SD card, then plug it into the phone.',
        'With a file manager, copy it into openOMSI in the internal storage.',
      ],
    });
    return list;
  }
  list.unshift({
    id: 'files',
    icon: 'folder',
    title: 'On this phone, with the Files app',
    means: 'No computer needed: for an OMSI 2 folder that is already on the phone, an SD card or a USB drive. The copy can take long, and needs the space twice until you delete the first folder.',
    steps: [
      'Press the button below: the Files app of Android opens.',
      'In its side menu, choose the place where your OMSI 2 folder is.',
      'Hold a finger on the OMSI 2 folder, then choose Copy to… in the menu at the top right.',
      'In the side menu, choose openOMSI, then press Copy. Files of the same name are replaced.',
    ],
    body: html`<${Button} kind="primary" wide icon="folder" label="Open the Files app" onClick=${openFiles} />`,
  });
  list.push({
    id: 'media',
    icon: 'folder',
    title: 'With another file manager, into Android/media',
    means: 'If the Files app does not work on your phone. Android may refuse the game some textures there: buses or houses can stay white.',
    steps: [
      ['With a file manager, copy the OMSI 2 folder into {path}.', { path: folder.replace(/Android\/data\/([^/]+)\/files$/, 'Android/media/$1') }],
      'Close openOMSI completely and start it again: it looks there only when it starts.',
    ],
  });
  return list;
}

const openFiles = () => call('open_files').catch(() => toast(t('The Files app cannot be opened on this phone. Choose another way.'), 'error'));

function Way({ icon, title, means, steps, body, open, toggle }) {
  return html`<div class=${`card ob-way ${open ? 'on' : ''}`}>
    <button type="button" class="ob-way-head" aria-expanded=${open} onClick=${toggle}>
      <span class="ob-way-icon"><${Icon} name=${icon} /></span>
      <span class="grow"><b>${t(title)}</b><span class="muted small">${t(means)}</span></span>
      <${Icon} name="down" />
    </button>
    ${open && html`<div class="stack ob-way-body">
      ${steps && html`<ol>${steps.map((s) => html`<li>${Array.isArray(s) ? t(...s) : t(s)}</li>`)}</ol>`}
      ${body}
    </div>`}
  </div>`;
}

function Ready({ go }) {
  const [reports, setReports] = useState(S.settings.crash_reports);
  return html`<div class="stack ob-center">
    <span class="ob-done"><${Icon} name="check" size=${40} /></span>
    <h1>${t('All set!')}</h1>
    <p class="ob-lead">${t('OMSI 2 is in place.')}</p>
    <${CrashReportsChoice} value=${reports} onChange=${setReports} />
    <${Button} kind="primary" big wide icon="right" label="Let's go" disabled=${reports === 'ask'} onClick=${async () => (await saveSettings({ crash_reports: reports })) && go()} />
  </div>`;
}
