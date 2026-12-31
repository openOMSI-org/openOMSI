import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import vm from 'node:vm';

// The module with its imports stubbed (see random-bus.test.mjs).
async function load(services = {}, globals = {}) {
  const source = await readFile(new URL('../ui/js/pages/roster.js', import.meta.url), 'utf8');
  const context = vm.createContext({ ...globals });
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

test('the marks of the trips driven since tick a shift off, once each, matching line and tour', async () => {
  const { withMarks, nextShift } = await load();
  const day = (line, number, since) => ({ line, tour: number, number, since, trips: 2, marks: [], state: '' });
  const days = [day('5', '1', 1000), day('5', '1', 5000), day('5', '2', 0)];
  const trips = [
    { line: '5', tour: '1', time: 900, total: 10 },
    { line: '13', tour: '1', time: 1050, total: 99 },
    { line: '5', tour: '1', time: 1100, total: 80 },
    { line: '5', tour: '9', time: 1200, total: 50 },
    { line: '5', tour: '1', time: 5100, total: 60 },
  ];
  const once = withMarks(days, trips);
  assert.equal([...once[0].marks].map((m) => m.total).join(), '80');
  assert.equal([...once[1].marks].map((m) => m.total).join(), '60', 'the later shift of the same tour');
  assert.equal(withMarks(once, trips), once, 'nothing twice');
  const done = withMarks(once, [...trips, { line: '5', tour: '1', time: 1300, total: 90 }]);
  assert.equal(done[0].state, 'done');
  assert.equal(nextShift(done), 1);
});

test('dates and kinds of shifts', async () => {
  const { daysAfter, kindOf } = await load();
  assert.equal(daysAfter('1989-12-30', 3), '1990-01-02');
  assert.equal([4, 13, 21, 25.5].map((h) => kindOf(h * 3600)).join(), 'Early shift,Late shift,Night shift,Night shift');
});

test('setUp refreshes since when a shift is set up again and clears stale prep_day', async () => {
  const map = 'maps/M/global.cfg';
  const shift = (date, line, tour) => ({ date, line, tour, number: tour, shows: line, trip: 0, start: 3600, end: 7200, from: 'A', to: 'B', trips: 1, since: 0, marks: [], state: '' });
  const S = {
    choice: { map, date: '2026-05-01', prep_day: '2026-05-02' },
    rosters: { [map.toLowerCase()]: { shifts: 2, length: 'short', days: [shift('2026-05-01', '5', '1'), shift('2026-05-02', '5', '2')] } },
  };
  const chosen = [];
  const choose = (patch) => {
    chosen.push(patch);
    if (!patch.prep_day && ('date' in patch)) S.choice.prep_day = null;
    Object.assign(S.choice, patch);
  };
  const lines = [{ name: '5', tours: [{ number: '1', trips: [{ index: 0 }] }, { number: '2', trips: [{ index: 0 }] }] }];
  let now = 1000_000;
  const FakeDate = class extends Date { static now() { return now; } };
  const { setUp, withMarks } = await load({
    S,
    choose,
    set: (patch) => Object.assign(S, patch),
    call: async () => lines,
    unpackLines: (x) => x,
    setUpDuty: async () => true,
    remember: () => {},
    remembered: () => '{}',
  }, { Date: FakeDate });
  await setUp(map, 0);
  assert.deepEqual({ ...chosen[0] }, { date: '2026-05-01' }, 'same date still calls choose({ date })');
  assert.equal(S.choice.prep_day, null, 'stale prep_day cleared');
  assert.equal(S.rosters[map.toLowerCase()].days[0].since, 1000);

  now = 2000_000;
  await setUp(map, 1);
  assert.deepEqual({ ...chosen[1] }, { date: '2026-05-02', season: 'auto', own_date: null });
  assert.equal(S.rosters[map.toLowerCase()].days[1].since, 2000);

  now = 3000_000;
  await setUp(map, 0);
  assert.equal(S.rosters[map.toLowerCase()].days[0].since, 3000, 're-setting Monday updates since');
  const marked = withMarks(S.rosters[map.toLowerCase()].days, [{ line: '5', tour: '1', time: 3100, total: 92 }]);
  assert.equal(marked[0].state, 'done', 'trip driven after re-set Monday counts');
});

test('NextShift and Week disable Set up until S.vehicles is loaded', async () => {
  const map = 'maps/M/global.cfg';
  const day = { date: '2026-05-01', line: '5', tour: '1', number: '1', shows: '5', trip: 0, start: 3600, end: 7200, from: 'A', to: 'B', trips: 1, since: 0, marks: [], state: '' };
  const S = {
    choice: { map, date: '2026-05-01', lan_mode: 'off' },
    vehicles: null,
    rosters: { [map.toLowerCase()]: { shifts: 1, length: 'short', days: [day] } },
  };
  const htm = (statics, ...values) => ({ statics, values });
  const Button = (props) => ({ type: 'Button', props });
  // Collect `disabled` for every `<${Button} ... label="Set up" disabled=${...} />` node.
  const setUpDisabled = (node, out = []) => {
    if (!node || typeof node !== 'object') return out;
    if (Array.isArray(node)) { for (const x of node) setUpDisabled(x, out); return out; }
    if (node.statics && node.values) {
      for (let i = 0; i < node.values.length; i++) {
        if (node.values[i] === Button) {
          let hasLabel = false;
          let disabled = undefined;
          for (let j = i + 1; j < node.statics.length; j++) {
            const chunk = node.statics[j];
            if (chunk.includes('label="Set up"')) hasLabel = true;
            if (/disabled=$/.test(chunk)) disabled = node.values[j];
            if (chunk.includes('/>')) break;
          }
          if (hasLabel) out.push(disabled);
        } else {
          setUpDisabled(node.values[i], out);
        }
      }
    }
    return out;
  };
  const { NextShift, Week } = await load({
    S,
    html: htm,
    Button,
    useStore: () => S,
    useState: (init) => [typeof init === 'function' ? init() : init, () => {}],
    useEffect: () => {},
    useConfirm: () => [async () => false, null],
    curMap: () => ({ file: map }),
    realDate: () => false,
    longDate: (x) => x,
    clockTime: (x) => String(x),
    t: (x) => x,
  });
  assert.deepEqual(setUpDisabled(NextShift()), [true], 'Home Set up waits for S.vehicles');
  assert.deepEqual(setUpDisabled(Week({ onClose: () => {} })), [true], 'Week Set up waits for S.vehicles');
  S.vehicles = [];
  assert.deepEqual(setUpDisabled(NextShift()), [false], 'Home Set up enabled once S.vehicles is loaded');
  assert.deepEqual(setUpDisabled(Week({ onClose: () => {} })), [false], 'Week Set up enabled once S.vehicles is loaded');
});
