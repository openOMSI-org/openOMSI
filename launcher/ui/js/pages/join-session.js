import { html, useState, useEffect, useRef } from '../../vendor/preact-htm.js';
import { useStore } from '../store.js';
import { t } from '../i18n.js';
import { call } from '../api.js';
import { Button, Dialog, Input, Notice, Spinner } from '../ui.js';
import { selectSession } from './session-selection.js';

const PREFIX = 'OPENOMSI-';
// (a short code is typed without its prefix, which stands before the field)
const typed = (text) => text.replace(/^\s*OPENOMSI-([A-Z0-9]{0,6})\s*$/i, (_, code) => code.toUpperCase());
const isShort = (text) => /^\s*[A-Z0-9]{0,6}\s*$/i.test(text);
const whole = (text) => (isShort(text) && text.trim() ? PREFIX + text.trim().toUpperCase() : text.trim());

// (what `omsi_net::short_code::resolve` answers: the code itself is of no use)
const NO_CODE = [
  "No game has this code now. Check it, or wait until the host's game shows a new one.",
  'Too many wrong codes. Try again in ten minutes.',
  'The code could not be looked up. Check your internet connection and try again.',
];

export function JoinSessionDialog({ onClose }) {
  const s = useStore();
  const [code, setCode] = useState(s.choice.lan_mode === 'join' && /^(OPEN)?OMSI-/i.test(s.choice.lan_addr) ? typed(s.choice.lan_addr) : '');
  const [result, setResult] = useState(null);
  const request = useRef(0);
  useEffect(() => () => { request.current++; }, []);
  const edit = (text) => { request.current++; setCode(typed(text)); setResult(null); };
  const current = result?.code === whole(code) ? result : null;
  const select = (address, host) => {
    request.current++;
    selectSession({ lan_addr: address, lan_ws_fallback: null }, host);
    onClose();
  };
  const confirm = async () => {
    const asked = whole(code);
    if (!asked || current?.busy) return;
    const id = ++request.current;
    if (!/^(OMSI-|OPENOMSI-([A-Z0-9]{4}|[A-Z0-9]{6})$)/i.test(asked)) return setResult({ code: asked, error: t('Type the characters of the short code, or paste the complete code.') });
    setResult({ code: asked, busy: true });
    try {
      const check = await call('check_join', { text: asked });
      if (id !== request.current) return;
      if (!check.ok) return setResult({ code: asked, error: check.text });
      setResult({ code: asked, busy: true, validated: true });
      try {
        const host = await call('server_query', { address: asked });
        if (id !== request.current) return;
        if (host.max_players > 0 && host.players >= host.max_players) return setResult({ code: asked, full: true });
        select(asked, host);
      } catch (e) {
        if (id !== request.current) return;
        if (NO_CODE.includes(e.message)) return setResult({ code: asked, error: t(e.message) });
        // A valid UDP session can work even if its status gateway is unavailable.
        setResult({ code: asked, validated: true, unavailable: e.message });
      }
    } catch (e) {
      if (id === request.current) setResult({ code: asked, error: e.message });
    }
  };
  return html`<${Dialog} modal title="Join friends" onClose=${onClose} class="connection-dialog">
    <div class="stack">
      <p class="muted small">${t('Confirm the session first, then choose your bus on the Drive page. The game has not connected yet.')}</p>
      <div class="field"><label for="multiplayer-code">${t('Session code')}</label>
        <div class="row multiplayer-code-row">
          ${isShort(code) && html`<span class="code-prefix" aria-hidden="true">${PREFIX}</span>`}
          <${Input} id="multiplayer-code" value=${code} placeholder="K7M4P2" onInput=${edit} aria-invalid=${!!current?.error}
            aria-describedby="multiplayer-code-help multiplayer-code-status" onKeyDown=${(e) => { if (e.key === 'Enter') { e.preventDefault(); confirm(); } }} />
          <${Button} kind="primary" label="Confirm session" icon="search" disabled=${!code.trim() || current?.busy} onClick=${confirm} />
        </div>
        <span class="help" id="multiplayer-code-help">${t('Type the characters of the short code, or paste the complete code.')}</span>
      </div>
      <div id="multiplayer-code-status" role="status" aria-live="polite">
        ${current?.busy && html`<div class="row muted small"><${Spinner} />${t('Checking the session...')}</div>`}
        ${current?.error && html`<${Notice} kind="danger"><b>${t('Could not validate the code')}</b><div class="muted small selectable">${current.error}</div></${Notice}>`}
        ${current?.full && html`<${Notice} kind="warn">${t('The session is full. Ask your friend to make room, then confirm again.')}</${Notice}>`}
        ${current?.unavailable && html`<${Notice} kind="warn"><b>${t('Could not read the session details')}</b><div class="muted small">${t('Ask your friend to keep the game running and send the latest code. Retry, or continue without session details.')}</div><details class="multiplayer-error-details"><summary>${t('Technical details')}</summary><div class="small selectable">${current.unavailable}</div></details></${Notice}>`}
      </div>
      ${current?.validated && !current.full && html`<div><${Button} label="Choose a bus without session details" onClick=${() => select(current.code, null)} /></div>`}
      <${Notice} icon="users"><p class="muted small">${t("Sessions and servers are run by players, not by openOMSI. The host receives your driver name, network address, chat and voice, and may keep logs.")}</p></${Notice}>
      <details class="multiplayer-help-panel"><summary>${t('First time here?')}</summary><p class="muted small">${t('Ask your friend to start a hosted duty and copy the session code.')}</p></details>
    </div>
  </${Dialog}>`;
}
