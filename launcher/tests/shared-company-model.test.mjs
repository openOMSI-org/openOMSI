import assert from 'node:assert/strict';
import test from 'node:test';
import { newCode, roleChoices } from '../ui/js/shared-company-model.js';

test('an invitation has 16 letters the service takes, a new one each time', () => {
  const codes = new Set(Array.from({ length: 500 }, () => newCode()));
  assert.equal(codes.size, 500);
  for (const code of codes) assert.match(code, /^[a-z2-9]{16}$/);
});

test('letters are drawn evenly: what would favour some is drawn again', () => {
  let turn = 0;
  assert.equal(newCode((b) => b.fill(turn++ ? 0 : 255)), 'a'.repeat(16));
});

test('only a director gives roles', () => {
  assert.equal(roleChoices('director').length, 5);
  assert.deepEqual(roleChoices('dispatcher'), []);
});
