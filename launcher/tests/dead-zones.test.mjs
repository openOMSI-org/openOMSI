import assert from 'node:assert/strict';
import { test } from 'node:test';
import { zoneOf, withZone } from '../ui/js/pages/dead-zones.js';

test('one axis is changed and the rest kept', () => {
  const next = withZone('gas=0.1; brake=0.08;leftover=zzz', 'throttle', 0.2);
  assert.equal(next, 'brake=0.08;leftover=zzz;throttle=0.2');
  assert.equal(zoneOf(next, 'throttle'), 0.2);
  assert.equal(zoneOf(next, 'steer'), null);
  assert.equal(withZone(next, 'throttle', null), 'brake=0.08;leftover=zzz');
});
