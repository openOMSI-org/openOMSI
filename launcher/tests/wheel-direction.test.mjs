import assert from 'node:assert/strict';
import test from 'node:test';
import { newDevice, untestedWheel } from '../ui/js/pages/controller-model.js';
import { deviceKey } from '../ui/js/pages/device-match.js';
import { wheelToTest } from '../ui/js/pages/wheel-to-test.js';

const live = { name: 'Moza R5', ff: true, gamepad: false };
const steering = () => {
  const d = newDevice(live.name);
  d.axes[0] = [0, false, 0];
  return d;
};

test('a force feedback wheel is proposed the direction test until a direction is saved', () => {
  assert.equal(untestedWheel(undefined, live, {}), true);
  assert.equal(untestedWheel(steering(), live, {}), true);
  for (const ff_invert of [true, false]) assert.equal(untestedWheel({ ...steering(), ff_invert }, live, {}), false);
});

test('nothing is proposed without a wheel to test', () => {
  assert.equal(untestedWheel(steering(), undefined, {}), false);
  assert.equal(untestedWheel(steering(), { ...live, ff: false }, {}), false);
  assert.equal(untestedWheel(steering(), { ...live, gamepad: true }, {}), false);
  assert.equal(untestedWheel(newDevice('Pedals'), live, {}), false);
  assert.equal(untestedWheel(steering(), live, { ff_enabled: false }), false);
});

test('of two wheels with the same name, the offer is about one of them', () => {
  const a = { ...live, guid: '{AAAA-0001}' };
  const b = { ...live, guid: '{BBBB-0002}' };
  const saved = (w, more) => ({ ...steering(), guid: w.guid, ...more });
  const both = [saved(a), saved(b)];
  const key = (w) => deviceKey(w.name, w.guid);

  // the first one has its direction: the offer opens the second one's page
  assert.equal(wheelToTest([a, b], [saved(a, { ff_invert: true }), saved(b)], {}, []).key, key(b));
  // "Not now" for one leaves the other's offer
  assert.equal(wheelToTest([a, b], both, {}, []).key, key(a));
  assert.equal(wheelToTest([a, b], both, {}, [key(a)]).key, key(b));
  assert.equal(wheelToTest([a, b], both, {}, [key(a), key(b)]), null);
  // neither is set up yet
  assert.equal(wheelToTest([a, b], [], {}, [key(a)]).key, key(b));
  assert.equal(wheelToTest([a, b], both, { ctrl_off: live.name }, []), null);
});
