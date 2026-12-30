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
