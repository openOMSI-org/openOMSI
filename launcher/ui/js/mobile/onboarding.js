// The phone's first start without OMSI 2: what openOMSI needs and how to copy it onto the
// phone, as the iPhone's onboarding (apple/Shared/Views/Onboarding.swift).

import { html, useState, useEffect, useRef } from '../../vendor/preact-htm.js';
import { S, set, remember } from '../store.js';
import { t, bytes } from '../i18n.js';
import { call } from '../api.js';
import { Icon } from '../icons.js';
import { Button, Notice } from '../ui.js';
import { loadContent } from '../data.js';
import { SteamCard } from '../pages/steam.js';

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
  const live = useRef(true);
  const busy = useRef(false);
  const target = S.boot?.content_dir && `${S.boot.content_dir}/OMSI 2`;
  const shown = (target || 'openOMSI/OMSI 2').replace(/^\/storage\/emulated\/\d+\//, '');
  // the store build keeps OMSI 2 in Android/data, which a phone's file manager cannot write to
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
  useEffect(() => {
    live.current = true;
    look();
    const timer = setInterval(look, 3000);
    document.addEventListener('visibilitychange', look);
    return () => {
      live.current = false;
      clearInterval(timer);
      document.removeEventListener('visibilitychange', look);
    };
  }, []);
  const free = S.boot?.free_bytes;
  return html`<div class="stack">
    <div>
      <h1>${t('Copy OMSI 2 onto this device')}</h1>
      <p class="ob-lead">${t('openOMSI needs the whole OMSI 2 folder of your computer: the one with Omsi.exe, maps and Vehicles in it.')}</p>
    </div>
    <${Notice}>${t('On Steam: right-click OMSI 2, then Manage, then Browse local files.')}</${Notice}>
    <dl class="facts card ob-facts">
      <dt>${t('OMSI 2 folder')}</dt><dd class="selectable">${shown}</dd>
      ${free > 0 && html`<dt>${t('Free space')}</dt><dd>${bytes(free)}</dd>`}
    </dl>
    <div class="ob-label">${t('How to copy it')}</div>
    <${Way} icon="link" title="From a computer, with a USB cable" steps=${[
      'Connect the phone to the computer with a USB cable and choose File transfer on the phone.',
      "On the computer, open the phone's internal storage.",
      inData ? ['Drag the OMSI 2 folder into {path}.', { path: folder }] : 'Drag the OMSI 2 folder onto openOMSI.',
    ]} />
    <${Way} icon="folder" title="From a USB drive" steps=${[
      'Copy the OMSI 2 folder onto a USB drive or an SD card, then plug it into the phone.',
      inData
        ? ['A file manager on the phone cannot write into {path}: copy it from a computer over the USB cable instead.', { path: folder }]
        : 'With a file manager, copy it into openOMSI in the internal storage.',
    ]} />
    <${SteamCard} />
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

function Way({ icon, title, steps }) {
  return html`<div class="card ob-way">
    <div class="row"><span class="ob-way-icon"><${Icon} name=${icon} /></span><b>${t(title)}</b></div>
    <ol>${steps.map((s) => html`<li>${Array.isArray(s) ? t(...s) : t(s)}</li>`)}</ol>
  </div>`;
}

function Ready({ go }) {
  return html`<div class="stack ob-center">
    <span class="ob-done"><${Icon} name="check" size=${40} /></span>
    <h1>${t('All set!')}</h1>
    <p class="ob-lead">${t('OMSI 2 is in place.')}</p>
    <${Button} kind="primary" big wide icon="right" label="Let's go" onClick=${go} />
  </div>`;
}
