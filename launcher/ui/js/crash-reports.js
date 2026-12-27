import { html, useEffect, useRef, useState } from '../vendor/preact-htm.js';
import { S, toast, useStore } from './store.js';
import { t } from './i18n.js';
import { call } from './api.js';
import { Icon } from './icons.js';
import { Button, Dialog, Spinner, Toggle } from './ui.js';
import { saveSettings } from './data.js';

const PRIVACY_URL = 'https://openomsi.org/privacy/';
const LIMITS = 'The map and the bus are sent under the name of their folder: a person\'s name in it is sent too. Someone could also guess whose report it is from a rare graphics card with a rare map.';

function Preview() {
  const [seen, setSeen] = useState(null);
  useEffect(() => {
    call('crash_reports_preview').then(setSeen, (e) => toast(t(e.message), 'error'));
  }, []);
  if (!seen) return html`<${Spinner} />`;
  return html`<div class="stack" style="gap:8px">
    <p class="dim">${t(seen.example ? 'Nothing is waiting. After a crash, a report of this computer would look like this:' : 'These reports are waiting to be sent:')}</p>
    ${seen.reports.map((r) => html`<div class="log">${JSON.stringify(r, null, 2)}</div>`)}
  </div>`;
}

const privacy = () => call('open_url', { url: PRIVACY_URL }).catch((e) => toast(t(e.message), 'error'));

const Assurance = () => html`<b class="row" style="gap:8px"><${Icon} name="lock" />${t('Anonymous, encrypted, and only if you say yes.')}</b>`;

export function CrashReportsQuestion() {
  const s = useStore();
  const [open, setOpen] = useState(false);
  if (s.settings?.crash_reports !== 'ask' || !s.boot?.root || s.boot?.selftest || s.onboarding || s.autoSetup || s.crash || s.disconnected) return null;
  const answer = (crash_reports) => () => saveSettings({ crash_reports });
  return html`<${Dialog} modal title="Help fix crashes?" footer=${html`
    <${Button} label="No thanks" onClick=${answer('off')} />
    <${Button} kind="primary" label="Send reports" onClick=${answer('on')} />`}>
    <div class="stack" style="gap:12px">
      <${Assurance} />
      <p>${t('When a game ends on an error, openOMSI can send the project a short technical report. Reports of the last 30 days are included.')}</p>
      <p>${t('A report holds only: how and where the program failed, how long the game ran, the version of openOMSI, the system, the type of processor, the memory, the graphics card and its driver, the graphics preset, the map and the bus.')}</p>
      <p>${t(LIMITS)}</p>
      <p>${t('Never sent: your files, the log, the chat or an identifier. openOMSI never adds your name. Your internet address is not stored, and reports are deleted after 30 days. You can change this at any time in the settings.')}</p>
      <div class="row wrap">
        <${Button} small kind="ghost" label="See exactly what is sent" onClick=${() => setOpen(!open)} />
        <${Button} small kind="ghost" icon="external" label="Privacy" onClick=${privacy} />
      </div>
      ${open && html`<${Preview} />`}
    </div>
  </${Dialog}>`;
}

/** The same question on the last page of the first start: `value` stays 'ask' until one is pressed. */
export function CrashReportsChoice({ value, onChange }) {
  const [open, setOpen] = useState(false);
  const card = useRef(null);
  useEffect(() => card.current?.scrollIntoView({ block: 'nearest' }), []);
  const pick = (v, label, kind) => html`<button type="button" class=${'btn ' + kind} aria-pressed=${String(value === v)} onClick=${() => onChange(v)}>${value === v && html`<${Icon} name="check" />`}${t(label)}</button>`;
  return html`<div class="card crash-choice" ref=${card}><div class="card-body stack" style="gap:10px;text-align:start">
    <b>${t('Help fix crashes?')}</b>
    <${Assurance} />
    <p class="muted small">${t('If a game ends on an error, openOMSI can send the project a short technical report. Never your files, chat or an identifier. openOMSI never adds your name. Reports are deleted after 30 days, and you can change your answer in the settings.')}</p>
    <p class="muted small">${t('A report holds only: how and where the program failed, how long the game ran, the version of openOMSI, the system, the type of processor, the memory, the graphics card and its driver, the graphics preset, the map and the bus.')} ${t(LIMITS)}</p>
    <div class="row wrap">
      ${pick('on', 'Yes', value === 'off' ? '' : 'primary')}${pick('off', 'No', '')}
      <span class="grow"></span>
      <${Button} small kind="ghost" label="See exactly what is sent" onClick=${() => setOpen(!open)} />
      <${Button} small kind="ghost" icon="external" label="Privacy" onClick=${privacy} />
    </div>
    ${open && html`<${Preview} />`}
  </div></div>`;
}

export function CrashReportsRow() {
  const [open, setOpen] = useState(false);
  const close = () => setOpen(false);
  return html`<div class="setting-row">
    <div class="name row wrap">${t('Send crash reports')}<${Button} small kind="ghost" label="See exactly what is sent" onClick=${() => setOpen(true)} /></div>
    <${Toggle} checked=${S.settings.crash_reports === 'on'} onChange=${(on) => saveSettings({ crash_reports: on ? 'on' : 'off' })} />
    ${open && html`<${Dialog} title="Send crash reports" onClose=${close} footer=${html`<${Button} label="Close" onClick=${close} />`}><${Preview} /></${Dialog}>`}
  </div>`;
}
