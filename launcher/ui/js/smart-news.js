// Tells once, when the launcher opens, that there is an optional AI. It changes no setting.

import { html } from '../vendor/preact-htm.js';
import { S, remember, remembered, set, useStore } from './store.js';
import { t } from './i18n.js';
import { call } from './api.js';
import { Icon } from './icons.js';
import { Button, Dialog } from './ui.js';
import { canTell } from './pages/smart-model.js';

const SEEN = 'smart-news';

export async function offerSmart() {
  if (remembered(SEEN, '') || S.onboarding || !S.boot?.root || S.boot.platform === 'ios') return;
  const state = await call('llm_state').catch(() => null);
  if (state && !state.config.enabled) set({ smartNews: { local: !!state.local } });
}

const Point = ({ icon, title, text }) => html`<div class="row">
  <span class="home-icon"><${Icon} name=${icon} /></span>
  <div class="grow"><b>${t(title)}</b><div class="dim small">${t(text)}</div></div>
</div>`;

export function SmartNews() {
  const s = useStore();
  if (!canTell(s)) return null;
  const close = (patch) => {
    remember(SEEN, '1');
    set({ smartNews: null, ...patch });
  };
  const open = () => {
    remember('settings-tab', 'smart');
    close({ page: 'settings' });
  };
  return html`<${Dialog} title="New on board: artificial intelligence" class="smart-news" onClose=${() => close()} footer=${html`
      <${Button} label="Not now" onClick=${() => close()} />
      <${Button} kind="primary" icon="bolt" label="Take a look" onClick=${open} />`}>
    <div class="stack">
      <div class="smart-talk" aria-hidden="true">
        <p>${t('Excuse me, will we be at the station soon?')}</p>
        <p class="driver">${t('Yes, in two minutes!')}</p>
      </div>
      <${Point} icon="users" title="Smart passengers" text="They talk about their lives, worry when something goes wrong and walk up to you with a question. Answer in your own words." />
      <${Point} icon="traffic" title="Smart AI vehicles" text="Drivers around your bus can take advice from the model. The simulation always has the last word." />
      <p class="muted small">${t('It is off until you switch it on, and nothing is downloaded before you agree.')} ${t(s.smartNews.local
        ? 'A model on your own computer is free and private, but it costs some frames per second.'
        : 'Here it needs an online service, which may charge you for each request.')}</p>
    </div>
  </${Dialog}>`;
}
