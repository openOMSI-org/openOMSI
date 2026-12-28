// A force feedback wheel whose direction nobody has tested yet: the launcher proposes the test.
// It never starts it by itself, since the test moves the wheel.

import { html, useEffect, useState } from '../../vendor/preact-htm.js';
import { S, set, useStore, remembered, remember } from '../store.js';
import { t } from '../i18n.js';
import { call, onPhone } from '../api.js';
import { Button } from '../ui.js';
import { findDevice, namesMatch } from './device-match.js';
import { untestedWheel } from './controller-model.js';

const LATER = 'wheel-direction-later';
const split = (list) => (list || '').split('|').filter(Boolean);

export const directionText = (name) => t('{name}: check once which way its force feedback pushes. The wrong way round, the wheel pulls away from the centre instead of returning to it.', { name });

// (looking opens every controller, so once per launcher; the Controls page always looks)
let looked = null;
async function look() {
  for (let tries = 0; tries < 3; tries++) {
    const { connected } = await call('controllers_state', { off: split(S.settings?.ctrl_off) });
    if (connected?.length) return connected;
    await new Promise((r) => setTimeout(r, 400));
  }
  return [];
}
const connectedOnce = () =>
  (looked ||= look()
    .catch(() => [])
    .finally(() => S.page !== 'controls' && call('controllers_release').catch(() => {})));

/** Home: a wheel is connected and its direction was never tested. */
export function WheelDirectionOffer() {
  const s = useStore();
  const [name, setName] = useState(null);
  useEffect(() => {
    if (onPhone || !s.boot?.root || s.boot.selftest || S.poll?.instances?.length) return;
    let alive = true;
    Promise.all([connectedOnce(), call('controllers_load')])
      .then(([live, { devices, error }]) => {
        const skip = [...split(remembered(LATER, '')), ...split(S.settings?.ctrl_off)];
        const wheel = !error && live.find((c) => untestedWheel(findDevice(devices, c.name, c.guid), c, S.settings) && !skip.some((n) => namesMatch(n, c.name)));
        if (alive && wheel) setName(wheel.name);
      })
      .catch(() => {});
    return () => (alive = false);
  }, [s.boot?.root]);
  if (!name) return null;
  const later = () => {
    remember(LATER, [...split(remembered(LATER, '')), name].join('|'));
    setName(null);
  };
  return html`<div class="optimise-suggestion">
    <span class="small">${directionText(name)}</span>
    <${Button} small kind="primary" icon="gamepad" label="Test the direction" onClick=${() => set({ page: 'controls', controlsTab: 'pads', padShown: name })} />
    <${Button} small kind="ghost" label="Not now" onClick=${later} />
  </div>`;
}
