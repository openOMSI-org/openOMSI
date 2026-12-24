import assert from 'node:assert/strict';
import test from 'node:test';
import { matching } from '../ui/js/pick-list.js';

test("typing in a button's list finds the installed buses' own triggers", () => {
  const items = [['', 'Nothing'], ['IBIS_setmode_ziel', 'IBIS mode destination display']];
  const found = [['cp_dim', 'Display dim'], ['cp_door', 'Porte arri\u00e8re']];
  assert.deepEqual(matching(items, found, 'display').map(([v]) => v), ['IBIS_setmode_ziel', 'cp_dim']);
  assert.deepEqual(matching(items, found, 'arriere').map(([v]) => v), ['cp_door']);
  assert.deepEqual(matching(items, undefined, 'dim'), []);
});
