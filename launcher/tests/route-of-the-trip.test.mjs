import { test } from 'node:test';
import assert from 'node:assert/strict';

globalThis.window = globalThis.window || {};
globalThis.requestAnimationFrame = globalThis.requestAnimationFrame || (() => 0);
const { routeIsOld } = await import('../ui/js/routemap.js');

test('another trip\'s route does not carry the new trip\'s stops', () => {
  assert.equal(routeIsOld({ trip: 'a', route: [], stops: [] }, 'b'), true);
  assert.equal(routeIsOld(null, 'b'), true);
  assert.equal(routeIsOld({ trip: 'b', route: [], stops: [] }, 'b'), false);
  assert.equal(routeIsOld({ route: [], stops: [] }, ''), false, 'no trip is chosen');
});
