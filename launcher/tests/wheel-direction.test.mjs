import assert from 'node:assert/strict';
import test from 'node:test';
import { newDevice, untestedWheel } from '../ui/js/pages/controller-model.js';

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
