import { html, useState, useEffect } from '../vendor/preact-htm.js';
import { inTauri, ownWindow } from './api.js';
import { t } from './i18n.js';

// (a Mac keeps the system's own buttons)
const framed = inTauri && !/Mac/.test(navigator.platform);
if (framed) document.documentElement.classList.add('framed');

const Glyph = ({ d }) => html`<svg viewBox="0 0 10 10" width="10" height="10" fill="none" stroke="currentColor" aria-hidden="true"><path d=${d} /></svg>`;

export function WindowButtons() {
  const [filled, setFilled] = useState(false);
  useEffect(() => {
    if (!framed) return;
    const look = () => ownWindow().isMaximized().then(setFilled).catch(() => {});
    look();
    addEventListener('resize', look);
    return () => removeEventListener('resize', look);
  }, []);
  if (!framed) return null;
  const button = (name, label, d, act) => html`<button type="button" class=${name} title=${label} aria-label=${label} onClick=${() => act().catch(() => {})}><${Glyph} d=${d} /></button>`;
  return html`<div class="window-drag" data-tauri-drag-region></div><div class="window-buttons">
    ${button('minimise', t('Minimise window'), 'M0 5.5h10', () => ownWindow().minimize())}
    ${button('maximise', t('Maximise or restore window'), filled ? 'M.5 2.5h7v7h-7zM2.5 2.5v-2h7v7h-2' : 'M.5 .5h9v9h-9z', () => ownWindow().toggleMaximize())}
    ${button('close', t('Close'), 'M0 0l10 10M10 0L0 10', () => ownWindow().close())}
  </div>`;
}
