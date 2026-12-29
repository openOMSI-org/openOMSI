import { html, useState, useEffect } from '../../vendor/preact-htm.js';
import { S, set, toast, useStore, remembered, remember } from '../store.js';
import { t } from '../i18n.js';
import { call } from '../api.js';
import { Button, Select } from '../ui.js';
import { settingRow } from './settings.js';

const TARGETS = [['0', 'Automatic'], ['60', '60 fps'], ['90', '90 fps'], ['120', '120 fps'], ['144', '144 fps']];

export function settingShown(key, v) {
  if (typeof v === 'boolean') return t(v ? 'On' : 'Off');
  // (the anti-aliasing is one row for two settings: what it shows with this value)
  if (key === 'msaa' || key === 'post_aa') {
    const aa = settingRow('msaa');
    const s = { graphics: 'enhanced', msaa: S.settings?.msaa, post_aa: S.settings?.post_aa === 'off' ? 'off' : 'fxaa', [key]: v };
    return t(aa.options(s).find(([o]) => o === aa.get(s))?.[1] ?? String(v));
  }
  const row = settingRow(key);
  const options = row && Array.isArray(row.options) ? row.options : [];
  const match = options.find(([o]) => String(o) === String(v) || (Number(o) === Number(v) && String(v).trim() !== ''));
  return match ? t(match[1]) : String(v);
}

export function settingName(key) {
  if (key === 'mouse_steering') return t('Steering with the mouse'); // no row on the settings page
  const row = settingRow(key === 'post_aa' ? 'msaa' : key);
  return row ? t(row.label) : key;
}

const WEATHER = { clear: 'Dry weather', rain: 'Rain', snow: 'Snow', fog: 'Fog' };

function situation(at) {
  return at ? `${t(WEATHER[at.weather] || 'Dry weather')}, ${t(at.night ? 'Night' : 'Day')}` : '';
}

function reason(why) {
  switch (why?.kind) {
    case 'measured':
      return t('measured: {before} → {after} fps', why);
    case 'slow':
      return t('{fps} fps ({situation})', { fps: why.fps, situation: situation(why.situation) });
    case 'msaa_failed':
      return t('{n}x MSAA failed on this PC', { n: why.msaa });
    case 'unstable':
      return t('the graphics card had errors on this PC');
    case 'short':
      return t('{fps} fps for {target} aimed at', why);
    case 'room':
      return t('room to spare: {fps} fps', why);
    case 'frame_cap':
      return t('no more frames than the screen shows');
    default:
      return '';
  }
}

const DISMISSED = 'optimise-suggestion-dismissed';

/** After two slow drives: an offer to optimise, never a change without the click. */
export function OptimiseSuggestion() {
  const [st, setSt] = useState(null);
  const [gone, setGone] = useState(false);
  useEffect(() => {
    call('optimise_status')
      .then(setSt)
      .catch(() => {});
  }, []);
  const sg = st?.suggest;
  if (!sg || gone || String(sg.session) === remembered(DISMISSED, '')) return null;
  const dismiss = () => {
    remember(DISMISSED, String(sg.session));
    setGone(true);
  };
  const arm = async () => {
    try {
      await call('optimise_arm', { target: 0 });
      toast(t('Waiting for your next drive'), 'ok');
    } catch (e) {
      toast(t(e.message), 'error');
    }
    setGone(true);
  };
  const where = sg.situation ? situation(sg.situation) : '';
  return html`<div class="optimise-suggestion">
    <span class="small">${t('The game ran slowly: {fps} fps ({situation}) for {target} aimed at. Optimise the graphics for your PC?', { fps: sg.fps, situation: where, target: sg.target })}</span>
    <${Button} small kind="primary" icon="sliders" label="Optimise on my next drive" onClick=${arm} />
    <${Button} small kind="ghost" label="Not now" onClick=${dismiss} />
  </div>`;
}

export function OptimiseBlock() {
  const s = useStore();
  const [status, setStatus] = useState(null);
  const [target, setTarget] = useState('0');
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let gone = false;
    const load = () =>
      call('optimise_status')
        .then((st) => {
          if (gone) return;
          setStatus(st);
          if (st?.armed != null) setTarget(String(st.armed));
        })
        .catch(() => !gone && setStatus({}));
    load();
    const every = setInterval(load, 5000);
    return () => {
      gone = true;
      clearInterval(every);
    };
  }, []);
  const gameRuns = (s.poll?.instances || []).some((i) => i.running !== false);
  const act = async (cmd, args) => {
    setBusy(true);
    try {
      setStatus(await call(cmd, args));
    } catch (e) {
      toast(t(e.message), 'error');
    }
    setBusy(false);
  };
  const restore = async () => {
    setBusy(true);
    try {
      set({ settings: await call('optimise_restore') });
      setStatus(await call('optimise_status'));
      toast(t('Your previous settings are back'), 'ok');
    } catch (e) {
      toast(t(e.message), 'error');
    }
    setBusy(false);
  };
  const st = status || {};
  const last = st.last;
  const armed = st.armed != null;
  return html`<div class="optimise-block">
    <div class="section-title">${t('Optimise for my PC')}</div>
    ${!armed && html`<${OptimiseSuggestion} />`}
    <p class="muted small" style="margin:0 0 4px">${t('During your next drive the game measures for about a minute and adjusts the graphics to reach the frame rate you aim at. Your settings are saved first.')}</p>
    <div class="setting-row">
      <div class="name">${t('Frame rate aimed at')}<span>${t('Automatic: the screen\'s refresh rate, at most 100 fps')}</span></div>
      <${Select} value=${target} options=${TARGETS.some(([v]) => v === target) ? TARGETS : [...TARGETS, [target, `${target} fps`]]} disabled=${busy || armed} onChange=${setTarget} />
    </div>
    <div class="setting-row full">
      ${armed
        ? html`<div class="grid-2">
            <span class="muted small" style="align-self:center">${t('Waiting for your next drive')}</span>
            <${Button} icon="x" label="Cancel" disabled=${busy} onClick=${() => act('optimise_cancel')} />
          </div>`
        : html`<div><${Button} kind="primary" icon="sliders" label="Optimise on my next drive" disabled=${busy || !status} onClick=${() => act('optimise_arm', { target: Number(target) })} /></div>`}
    </div>
    ${last &&
    html`<div class="optimise-result">
      <div class="small">${t('Last optimisation: {before} → {after} fps', { before: last.before_fps, after: last.after_fps })}</div>
      ${(last.changes || []).length
        ? html`<ul class="muted small">
            ${last.changes.map((c) => html`<li>${settingName(c.key)}: ${settingShown(c.key, c.from)} → ${settingShown(c.key, c.to)}${c.why ? html`<span class="muted"> · ${reason(c.why)}</span>` : ''}</li>`)}
          </ul>`
        : html`<div class="muted small">${t('Nothing needed changing')}</div>`}
      ${last.restart && html`<div class="muted small">${t('Takes effect when the game starts the next time')}</div>`}
    </div>`}
    ${st.backup &&
    html`<div class="setting-row full">
      <div><${Button} icon="history" label="Restore my previous settings" disabled=${busy || gameRuns} onClick=${restore} /></div>
    </div>`}
  </div>`;
}
