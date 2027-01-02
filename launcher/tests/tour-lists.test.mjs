// Lines by what the buses show, on a map whose own "lines" are kinds of day (#4335).
import assert from 'node:assert/strict';
import test from 'node:test';

globalThis.window = globalThis.window || {};
globalThis.requestAnimationFrame = globalThis.requestAnimationFrame || (() => 0);
const { S } = await import('../ui/js/store.js');
const { CHOICE_DEFAULTS } = await import('../ui/js/data.js');
const { depotRun, shownLines, listsDiffer, findTours, lineChoice, mapLine, isChosen } = await import('../ui/js/pages/tour-lists.js');

const trip = (index, line, hour, from, terminus, km) => ({ index, line, name: `${line} ${from}`, from, terminus, km, departure: hour * 3600, arrival: hour * 3600 + 1800 });
const early = { id: 'a', number: '1', runs: true, trips: [trip(1, '', 5, 'Depot', 'Station', 3), trip(2, '10', 6, 'Station', 'Harbour', 8), trip(3, '2', 8, 'Harbour', 'Hill', 5)] };
const late = { id: 'a', number: '1', runs: true, trips: [trip(1, '10', 9, 'Station', 'School', 4)] };
const days = [{ name: 'Mon-Fri', user_allowed: true, termini: [], tours: [early] }, { name: 'Holidays', user_allowed: true, termini: [], tours: [late] }];

test('the lines are those the trips show, with the tours that run them', () => {
  const shown = shownLines(days);
  assert.deepEqual(shown.map((l) => l.name), ['2', '10']);
  assert.deepEqual(shown[1].termini, ['Station', 'Harbour']);
  assert.deepEqual(shown[1].tours, [early, late]);
  assert.equal(shown[1].of.get(late), 'Holidays');
  assert.equal(listsDiffer(days, shown), true);
  assert.equal(listsDiffer([{ name: '10' }, { name: '2' }], shown), false);
});

test('a tour is listed with its next trip on the line, and ended with its last', () => {
  const ten = shownLines(days)[1];
  const at = (hour, ended) => findTours(ten, hour * 3600, '', ended).shown.map((x) => [x.tour, x.at, x.ended]);
  assert.deepEqual(at(5, false), [[early, 1, false], [late, 0, false]]);
  // at seven the tour still has its trip on line 2, but none on line 10
  assert.deepEqual(at(7, false), [[late, 0, false]]);
  assert.deepEqual(at(7, true), [[late, 0, false], [early, 1, true]]);
});

test('a tour is not found by a station its trip drives past', () => {
  const stops = [{ name: 'Depot', passed: true }, { name: 'Market' }];
  const line = { tours: [{ number: '1', trips: [{ name: 'a', line: '10', departure: 0, stops }] }] };
  assert.equal(findTours(line, 0, 'depot', true).shown.length, 0);
  assert.equal(findTours(line, 0, 'market', true).shown[0].via, 'Market');
});

test('the chosen line and tour, where two tours share an id', () => {
  S.choice = { ...CHOICE_DEFAULTS, line: 'Mon-Fri', tour: 'a', time: 7 * 60 };
  S.lines = { key: '', list: days, loading: false, error: null };
  S.lineTab = 'map';
  assert.equal(lineChoice().line, days[0]);
  S.lineTab = 'shown';
  // the duty's next trip shows line 2, until line 10 is picked
  assert.equal(lineChoice().line.name, '2');
  S.shownLine = '10';
  const { line } = lineChoice();
  assert.equal(line.name, '10');
  assert.equal(mapLine(late, line), 'Holidays');
  assert.equal(isChosen(early, line), true);
  assert.equal(isChosen(late, line), false);
});

test('a trip without a line that calls at stops is no depot run', () => {
  const trip = (calls, line = '', terminus = 'MASSY Gare') => ({ line, terminus, calls });
  assert.equal(depotRun(trip(21)), false);
  assert.equal(depotRun(trip(2)), true);
  assert.equal(depotRun(trip(0)), true);
  assert.equal(depotRun(trip(21, '', 'Leerfahrt')), true);
  assert.equal(depotRun(trip(2, '5')), false);
  const tour = { number: '1', trips: [trip(21)] };
  assert.deepEqual(shownLines([{ name: 'WEEK', tours: [tour] }]), []);
});
