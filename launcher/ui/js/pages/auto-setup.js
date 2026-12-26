// "Set up my game": the computer measured, two or three questions, every setting chosen.

import { html, useState, useEffect } from '../../vendor/preact-htm.js';
import { S, set, toast, useStore, remembered, remember } from '../store.js';
import { t } from '../i18n.js';
import { call, onPhone } from '../api.js';
import { Icon } from '../icons.js';
import { Button, Dialog, Notice, Spinner } from '../ui.js';
import { settingName, settingShown } from './optimise.js';

const OFFERED = 'auto-setup-offered';

const LOOKS = [
  ['beautiful', 'star', 'Beautiful', 'The best picture this device can draw at a steady pace'],
  ['balanced', 'balance', 'Balanced', 'A good picture that stays fluid'],
  ['smooth', 'play', 'Smooth', 'Fluid driving first, with a lighter picture'],
];
const DRIVES = [
  ['keyboard', 'keyboard', 'Keyboard', ''],
  ['mouse', 'mouse', 'Mouse', 'The mouse steers, accelerates and brakes'],
  ['gamepad', 'gamepad', 'Gamepad', ''],
  ['wheel', 'wheel', 'Steering wheel', 'Its axes are set up under Controls'],
];
const STYLES = [
  ['relaxed', 'user', 'Relaxed', 'Gears by themselves, exact change, no wear and no damage'],
  ['omsi', 'bus', 'As in OMSI 2', 'You give change and passengers complain; no wear'],
  ['realistic', 'repair', 'Realistic', 'Wear, refuelling, passengers who read your destination sign'],
];
const KEEP = [null, 'check', 'Keep my settings', ''];
export const STEPS = [
  ['look', 'What matters most to you?'],
  ...(onPhone ? [] : [['drive', 'What do you drive with?']]),
  ['style', 'How do you like to drive?'],
  ['end', 'Your settings'],
];

const screenNow = () => {
  const ratio = window.devicePixelRatio || 1;
  return { width: Math.round(screen.width * ratio), height: Math.round(screen.height * ratio) };
};

function Choices({ list, value, onPick, note }) {
  return html`<div class="auto-choices" role="radiogroup">
    ${list.map(([id, icon, name, help]) => html`<button key=${id} type="button" role="radio" aria-checked=${id === value} class=${'auto-choice' + (id === value ? ' on' : '')} onClick=${() => onPick(id)}>
      <${Icon} name=${icon} size=${26} />
      <span class="grow"><b>${t(name)}</b>${help && html`<span>${t(help)}</span>`}</span>
      ${note?.(id)}
    </button>`)}
  </div>`;
}

const gigabytes = (mb) => `${Math.ceil(mb / 1024)} GB`;

function ComputerLine({ found }) {
  if (!found) return null;
  const s = found.screen;
  const parts = [
    found.gpu,
    found.ram_mb && `${gigabytes(found.ram_mb)} RAM`,
    s?.width && `${s.width} × ${s.height}${s.refresh ? ` · ${Math.round(s.refresh)} Hz` : ''}`,
  ].filter(Boolean);
  return html`<div class="muted small auto-computer"><${Icon} name="check" size=${16} />${parts.join(' · ')}</div>`;
}

function Summary({ plan, look }) {
  // the minimum frame rate would read as a promise
  const changes = plan.changes.filter((c) => c.key !== 'min_fps');
  return html`<div class="stack">
    <div class="auto-result">
      <b>${t(plan.preset)}</b>
      <span>${t(LOOKS.find(([id]) => id === look)[3])}</span>
    </div>
    <p class="muted small">${t('Your next drive measures the real frame rate for about a minute and corrects the graphics if needed. You can go back to your current settings at any time.')}</p>
    ${changes.length
      ? html`<details><summary>${t('{n} settings change', { n: changes.length })}</summary>
          <ul class="muted small auto-changes">${changes.map((c) => html`<li key=${c.key}>${settingName(c.key)}: ${c.from == null ? '' : `${settingShown(c.key, c.from)} → `}${settingShown(c.key, c.to)}</li>`)}</ul>
        </details>`
      : html`<div class="muted small">${t('Nothing needed changing')}</div>`}
  </div>`;
}

/** The answers so far, the computer measured and what each look would set. */
export function useAutoSetup() {
  const [found, setFound] = useState(undefined);
  const [plans, setPlans] = useState(null);
  const [wishes, setWishes] = useState({ look: 'balanced', drive: null, style: null });
  const [fresh, setFresh] = useState(false);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let gone = false;
    call('auto_setup_probe', { screen: screenNow() })
      .catch(() => call('auto_setup_status'))
      .catch(() => ({}))
      .then((st) => {
        if (gone) return;
        if (st.wishes) setWishes(st.wishes);
        else if (st.new_player) {
          // (nothing of their own to keep yet)
          setFresh(true);
          setWishes((w) => ({ ...w, drive: w.drive ?? (onPhone ? null : 'keyboard'), style: w.style ?? 'omsi' }));
        }
        setFound(st.computer || null);
      });
    return () => {
      gone = true;
    };
  }, []);
  useEffect(() => {
    if (found === undefined) return;
    let gone = false;
    call('auto_setup_plans', { wishes })
      .then((p) => !gone && setPlans(p))
      .catch((e) => !gone && toast(t(e.message), 'error'));
    return () => {
      gone = true;
    };
  }, [found, wishes.drive, wishes.style]);
  const pick = (key) => (v) => setWishes({ ...wishes, [key]: v });
  const apply = async () => {
    setBusy(true);
    try {
      set({ settings: await call('auto_setup_apply', { wishes }) });
      return true;
    } catch (e) {
      toast(t(e.message), 'error');
      setBusy(false);
      return false;
    }
  };
  return { found, plans, wishes, fresh, busy, pick, apply };
}

export function AutoSetupQuestion({ now, setup: { found, plans, wishes, fresh, pick } }) {
  const keep = fresh ? [] : [KEEP];
  const level = (id) => plans?.[id] && html`<b class="auto-level">${t(plans[id].preset)}</b>`;
  if (now === 'drive') return html`<${Choices} list=${[...DRIVES, ...keep]} value=${wishes.drive} onPick=${pick('drive')} />`;
  if (now === 'style') return html`<${Choices} list=${[...STYLES, ...keep]} value=${wishes.style} onPick=${pick('style')} />`;
  if (now === 'end') return plans && html`<${Summary} plan=${plans[wishes.look]} look=${wishes.look} />`;
  return html`${found === undefined
      ? html`<div class="muted small auto-computer"><${Spinner} />${t('Measuring this device…')}</div>`
      : found
        ? html`<${ComputerLine} found=${found} />`
        : html`<${Notice}>${t('This device could not be measured: the settings start low and your next drive adjusts them.')}</${Notice}>`}
    <${Choices} list=${LOOKS} value=${wishes.look} onPick=${pick('look')} note=${level} />`;
}

export function AutoSetup({ onClose }) {
  const [step, setStep] = useState(0);
  const setup = useAutoSetup();
  const { plans, busy } = setup;
  const [now, question] = STEPS[step];
  const last = now === 'end';
  const apply = async () => {
    if (!(await setup.apply())) return;
    toast(t('Your game is set up. Have a good drive!'), 'ok');
    onClose();
  };
  return html`<${Dialog} modal class="auto-setup" title=${t('Set up my game')} onClose=${busy ? undefined : onClose} footer=${html`
      ${step > 0 && html`<${Button} label="Back" disabled=${busy} onClick=${() => setStep(step - 1)} />`}
      <${Button} kind="primary" label=${last ? 'Use these settings' : 'Next'} disabled=${busy || !plans} onClick=${last ? apply : () => setStep(step + 1)} />`}>
    <div class="stack">
      <div class="steps">${STEPS.map((_, i) => html`<span class=${i < step ? 'done' : i === step ? 'on' : ''}></span>`)}</div>
      <h3>${t(question)}</h3>
      <${AutoSetupQuestion} now=${now} setup=${setup} />
    </div>
  </${Dialog}>`;
}

/** The dialog does not open by itself any more. */
export const autoSetupOffered = () => remember(OFFERED, '1');

export const openAutoSetup = () => {
  autoSetupOffered();
  set({ autoSetup: true });
};

export function AutoSetupDialog() {
  const s = useStore();
  return s.autoSetup ? html`<${AutoSetup} onClose=${() => set({ autoSetup: false })} />` : null;
}

/** Opened by itself for a new player; one who has driven already gets an offer, once. */
export function AutoSetupOffer() {
  const s = useStore();
  const [gone, setGone] = useState(() => !!remembered(OFFERED, ''));
  const [asked, setAsked] = useState(false);
  useEffect(() => {
    if (gone || !s.boot?.root || s.boot.selftest) return;
    call('auto_setup_status')
      .then((st) => (st.done || st.new_player ? setGone(true) : setAsked(true), st.new_player && !st.done && openAutoSetup()))
      .catch(() => {});
  }, [s.boot?.root]);
  if (gone || !asked || s.autoSetup || remembered(OFFERED, '')) return null;
  const dismiss = () => {
    autoSetupOffered();
    setGone(true);
  };
  return html`<div class="optimise-suggestion">
    <span class="small">${t('Let the game choose its settings for this device: beautiful, smooth, or a bit of both.')}</span>
    <${Button} small kind="primary" icon="sliders" label="Set up my game" onClick=${() => { setGone(true); openAutoSetup(); }} />
    <${Button} small kind="ghost" label="Not now" onClick=${dismiss} />
  </div>`;
}

export function AutoSetupBlock() {
  const s = useStore();
  const [st, setSt] = useState(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (s.autoSetup) return;
    call('auto_setup_status').then(setSt).catch(() => setSt({}));
  }, [s.autoSetup]);
  const undo = async () => {
    setBusy(true);
    try {
      set({ settings: await call('auto_setup_undo') });
      setSt(await call('auto_setup_status'));
      toast(t('Your previous settings are back'), 'ok');
    } catch (e) {
      toast(t(e.message), 'error');
    }
    setBusy(false);
  };
  const running = (S.poll?.instances || []).some((i) => i.running !== false);
  const look = LOOKS.find(([id]) => id === st?.wishes?.look);
  return html`<div class="auto-block">
    <div class="grow"><b>${t('Set up my game')}</b>
      <span class="muted small">${look && st.done ? `${t(look[2])} · ${t(st.preset)}` : t('A few questions, and every setting fits this device and the way you drive.')}</span></div>
    ${st?.done && html`<${Button} small icon="history" label="Restore my previous settings" disabled=${busy || running} onClick=${undo} />`}
    <${Button} small kind="primary" icon="sliders" label=${st?.done ? 'Change' : 'Start'} disabled=${busy || running} onClick=${openAutoSetup} />
  </div>`;
}
