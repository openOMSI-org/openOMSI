import assert from 'node:assert/strict';
import test from 'node:test';
import { folderOf, newCode, offeredDuties, ranking, roleChoices, weeksOf } from '../ui/js/shared-company-model.js';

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

test('a week ranks those who drove in it, and equal ones share a place', () => {
  const w = (from, trips, mark) => ({ from, trips, metres: trips * 1000, mark, pay: 0, bonus: 0 });
  const members = [
    { id: 'a', name: 'Ann', weeks: [w('2027-01-04', 3, 70)] },
    { id: 'b', name: 'Bob', weeks: [w('2027-01-04', 5, 60), w('2026-12-28', 1, 90)] },
    { id: 'c', name: 'Cem', weeks: [w('2027-01-04', 3, 90)] },
    { id: 'd', name: 'Dan' },
  ];
  assert.deepEqual(ranking(members, '2027-01-04').map((r) => [r.place, r.name]), [[1, 'Bob'], [2, 'Ann'], [2, 'Cem']]);
  assert.equal(ranking(members, '2027-01-04', 'mark')[0].name, 'Cem');
  assert.deepEqual(weeksOf(members, '2027-01-13'), ['2027-01-11', '2027-01-04', '2026-12-28']);
});

test('a shift is offered to the others, not to its driver', () => {
  const d = (id, member, offered, state = 'reserved') => ({ id, member, offered, state, date: '2027-01-01', shift: { start: 0 } });
  const board = [d('1', 'a', true), d('2', 'b', true), d('3', 'b', false), d('4', 'b', true, 'missed')];
  assert.deepEqual(offeredDuties(board, 'a').map((x) => x.id), ['2']);
  assert.equal(folderOf('Vehicles\\MAN_NL_NG\\MAN_EN92.bus'), 'MAN_NL_NG');
});
