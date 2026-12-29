import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import vm from 'node:vm';

// The module with its imports stubbed (see random-bus.test.mjs).
async function load(services = {}) {
  const source = await readFile(new URL('../ui/js/pages/roster.js', import.meta.url), 'utf8');
  const context = vm.createContext({});
  const module = new vm.SourceTextModule(source, { context });
  const imports = new Map([...source.matchAll(/import\s*\{([^}]+)\}\s*from\s*['"]([^'"]+)['"]/g)].map((m) => [m[2], m[1].split(',').map((s) => s.trim())]));
  const stubs = { depotRun: (x) => !x.line, tourId: (x) => x.number, ...services };
  await module.link((specifier) => new vm.SyntheticModule(imports.get(specifier), function () {
    for (const name of imports.get(specifier)) this.setExport(name, stubs[name] ?? (() => null));
  }, { context }));
  await module.evaluate();
  return module.namespace;
}

test('a week has as many shifts as asked for, its last day off at the end (#5332)', async () => {
  const { workDays } = await load();
  for (let n = 1; n <= 7; n++) assert.equal([...workDays(n)].filter(Boolean).length, n, `${n} shifts`);
  assert.equal([...workDays(5)].map((x) => (x ? 'S' : '-')).join(''), 'SSS-SS-');
});

test('the shifts go from early to night, or to the nearest hours the map has', async () => {
  const asked = [];
  const { shiftOf } = await load({ randomDuty: (_, { start }) => void asked.push(start) });
  for (const at of [0, 2, 4]) assert.equal(shiftOf([], at, 5, 'any'), null);
  assert.equal(asked.filter((_, i) => i % 4 === 0).join(), 'early,evening,night');
  assert.equal(asked.filter((_, i) => i % 4 === 3).join(), 'any,any,any');
});

test('a shift runs from its first trip to the last one with passengers', async () => {
  const trip = (index, departure, arrival, line = '5') => ({ index, departure, arrival, line, from: `f${index}`, terminus: `t${index}` });
  const tour = { number: '1', trips: [trip(0, 100, 200), trip(1, 300, 400), trip(2, 500, 600), trip(3, 700, 800, '')] };
  const { shiftOf } = await load({ randomDuty: () => ({ line: { name: 'L' }, tour, trip: tour.trips[1] }) });
  const s = shiftOf([], 0, 1, 'any');
  assert.equal(`${s.from} ${s.to} ${s.start} ${s.end} ${s.trips}`, 'f1 t2 300 600 2');
});

test('the marks of the trips driven since tick a shift off, once each', async () => {
  const { withMarks, nextShift } = await load();
  const day = (number, since) => ({ line: 'L', tour: number, number, since, trips: 2, marks: [], state: '' });
  const days = [day('1', 1000), day('1', 5000), day('2', 0)];
  const trips = [{ tour: '1', time: 900, total: 10 }, { tour: '1', time: 1100, total: 80 }, { tour: '9', time: 1200, total: 50 }, { tour: '1', time: 5100, total: 60 }];
  const once = withMarks(days, trips);
  assert.equal([...once[0].marks].map((m) => m.total).join(), '80');
  assert.equal([...once[1].marks].map((m) => m.total).join(), '60', 'the later shift of the same tour');
  assert.equal(withMarks(once, trips), once, 'nothing twice');
  const done = withMarks(once, [...trips, { tour: '1', time: 1300, total: 90 }]);
  assert.equal(done[0].state, 'done');
  assert.equal(nextShift(done), 1);
});

test('dates and kinds of shifts', async () => {
  const { daysAfter, kindOf } = await load();
  assert.equal(daysAfter('1989-12-30', 3), '1990-01-02');
  assert.equal([4, 13, 21, 25.5].map((h) => kindOf(h * 3600)).join(), 'Early shift,Late shift,Night shift,Night shift');
});
