import assert from 'node:assert/strict';
import test from 'node:test';
import {
  ALL_DAYS, WEEKDAYS, hasDay, toggleDay, toTime, fromTime, daysSummary, pngBytes, fitLogo, coverCrop,
  logoUrl, numberOptions, otherNumbers, newLine,
} from '../ui/js/company-model.js';

const names = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];

test('days are bits from Monday', () => {
  assert.equal(hasDay(WEEKDAYS, 0), true);
  assert.equal(hasDay(WEEKDAYS, 4), true);
  assert.equal(hasDay(WEEKDAYS, 5), false);
  assert.equal(toggleDay(WEEKDAYS, 5), 63);
  assert.equal(toggleDay(63, 5), WEEKDAYS);
  assert.equal(toggleDay(0, 6), 64);
  assert.equal(toggleDay(ALL_DAYS, 6), 63);
});

test('times go both ways and refuse nonsense', () => {
  assert.equal(toTime(360), '06:00');
  assert.equal(toTime(1439), '23:59');
  assert.equal(toTime(5000), '23:59');
  assert.equal(toTime(-3), '00:00');
  assert.equal(toTime('x'), '00:00');
  assert.equal(fromTime('06:30'), 390);
  assert.equal(fromTime('6:30'), 390);
  assert.equal(fromTime('24:00'), null);
  assert.equal(fromTime('12:60'), null);
  assert.equal(fromTime(''), null);
  assert.equal(fromTime('noon'), null);
});

test('the week is summed up', () => {
  assert.equal(daysSummary(WEEKDAYS, names), 'Mon-Fri');
  assert.equal(daysSummary(ALL_DAYS, names), names.join(', '));
  assert.equal(daysSummary(96, names), 'Sat, Sun');
  assert.equal(daysSummary(0, names), '');
});

test('png size is read from the base64 text', () => {
  assert.equal(pngBytes('Zm9vYmFy'), 6);
  assert.equal(pngBytes('Zm9vYg=='), 4);
  assert.equal(pngBytes('Zm9vYmE='), 5);
});

test('the logo is tried at smaller sides until it fits', () => {
  const tried = [];
  const big = 'A'.repeat(60000);
  const small = 'A'.repeat(100);
  const got = fitLogo((side) => (tried.push(side), side > 96 ? big : small));
  assert.equal(got, small);
  assert.deepEqual(tried, [128, 96]);
  assert.equal(fitLogo(() => big), null);
  assert.equal(fitLogo(() => ''), null);
});

test('a picture is cropped to its centre square', () => {
  assert.deepEqual(coverCrop(400, 200), { sx: 100, sy: 0, side: 200 });
  assert.deepEqual(coverCrop(100, 300), { sx: 0, sy: 100, side: 100 });
  assert.deepEqual(coverCrop(50, 50), { sx: 0, sy: 0, side: 50 });
});

test('a logo is a data address, or nothing', () => {
  assert.equal(logoUrl('abc'), 'data:image/png;base64,abc');
  assert.equal(logoUrl(null), '');
});

test('numbers a bus offers leave out the ones taken', () => {
  const v = { numbers: [['101', 'A'], ['102', 'B'], ['103', 'C']] };
  assert.deepEqual(numberOptions(v, ['102']), [['101', '101'], ['103', '103']]);
  assert.deepEqual(numberOptions(v, ['102'.toUpperCase()]), [['101', '101'], ['103', '103']]);
  assert.deepEqual(numberOptions({}), []);
  assert.deepEqual(numberOptions(undefined), []);
  const fleet = [{ id: 'a', number: '1' }, { id: 'b', number: '' }, { id: 'c', number: '3' }];
  assert.deepEqual(otherNumbers(fleet, 'a'), ['3']);
});

test('a new line runs on weekdays from six to ten', () => {
  const l = newLine('maps/G');
  assert.equal(l.map, 'maps/G');
  assert.equal(l.days, WEEKDAYS);
  assert.equal(toTime(l.start), '06:00');
  assert.equal(toTime(l.end), '22:00');
});

import { isOwn, hostingLabel, joinLine, joinDone, memberName, people, shiftText, stayed, visitsByKey, myPart } from '../ui/js/company-model.js';

test('a company joined with an invitation is not the player\'s own', () => {
  assert.equal(isOwn({ membership: null }), true);
  assert.equal(isOwn({}), true);
  assert.equal(isOwn({ membership: { member: 'x' } }), false);
});

test('an open company says how it is doing', () => {
  assert.equal(hostingLabel(undefined).kind, '');
  assert.equal(hostingLabel({ phase: 'online' }).kind, 'ok');
  assert.equal(hostingLabel({ phase: 'starting' }).text, 'Opening...');
  const w = hostingLabel({ phase: 'offline', error: 'The tunnel could not be started' });
  assert.equal(w.kind, 'warn');
  assert.equal(w.reason, 'The tunnel could not be started');
});

test('a join request says where it is', () => {
  assert.equal(joinLine({ phase: 'finding' }).text, 'Looking for the company...');
  assert.equal(joinLine({ phase: 'asking' }).text, 'Connecting to the company...');
  assert.deepEqual(joinLine({ phase: 'asking', company: 'Bus Co' }).vars, { company: 'Bus Co' });
  assert.equal(joinLine({ phase: 'waiting', company: 'Bus Co' }).text, 'Waiting for {company} to accept you...');
  assert.equal(joinLine({ phase: 'joined', company: 'Bus Co' }).text, 'You are in {company}.');
  assert.equal(joinLine({ phase: 'denied' }).text, 'The owner turned you down.');
  const f = joinLine({ phase: 'failed', message: 'No company is open with this code: the owner must open it first' });
  assert.equal(f.raw, true);
  assert.match(f.text, /No company is open/);
  assert.equal(joinLine(null).text, '');
  for (const p of ['joined', 'denied', 'failed']) assert.equal(joinDone({ phase: p }), true);
  for (const p of ['finding', 'asking', 'waiting']) assert.equal(joinDone({ phase: p }), false);
  assert.equal(joinDone(null), false);
});

test('a member name is the profile name cut to the limit', () => {
  assert.equal(memberName('  Ana  '), 'Ana');
  assert.equal(memberName('x'.repeat(50)).length, 32);
  assert.equal(memberName(null), '');
});

test('the people of a company list the owner first', () => {
  const list = people({ owner: 'k0', members: [{ key: 'k1', id: 'i1', name: 'Bob' }] });
  assert.deepEqual(list.map((p) => [p.owner, p.name]), [[true, ''], [false, 'Bob']]);
  assert.equal(people({}).length, 1);
});

test('a shift is told in words and a stay in hours', () => {
  const names = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];
  assert.equal(shiftText({ days: 31, start: 360, end: 840 }, names), 'Mon-Fri 06:00-14:00');
  assert.equal(shiftText({ days: 0, start: 0, end: 0 }, names), '');
  assert.equal(shiftText(null, names), '');
  assert.equal(stayed(0), '0 min');
  assert.equal(stayed(20), '1 min');
  assert.equal(stayed(660), '11 min');
  assert.equal(stayed(4 * 3600 + 20 * 60), '4 h 20 min');
  assert.equal(stayed(3600), '1 h 00 min');
  assert.equal(stayed(-5), '0 min');
});

test('what the host saw is looked up by key and a member finds their own part', () => {
  const by = visitsByKey([{ key: 'k1', sessions: 2, seconds: 60, last: 5 }]);
  assert.equal(by.k1.sessions, 2);
  assert.deepEqual(visitsByKey(null), {});
  const c = {
    membership: { member: 'k1' },
    lines: [{ id: 'l1', line: '42' }],
    fleet: [{ id: 'f1', bus: 'a.bus' }],
    members: [{ key: 'k1', assignment: { line: 'l1', bus: 'f1', days: 1, start: 0, end: 60 } }, { key: 'k2', assignment: { line: '', bus: '' } }],
  };
  const mine = myPart(c);
  assert.equal(mine.line.line, '42');
  assert.equal(mine.bus.bus, 'a.bus');
  assert.equal(mine.shift.days, 1);
  const none = myPart({ ...c, membership: { member: 'k2' } });
  assert.deepEqual([none.line, none.bus, none.shift], [null, null, null]);
  assert.deepEqual(myPart({ lines: [], fleet: [] }), { line: null, bus: null, shift: null });
});
