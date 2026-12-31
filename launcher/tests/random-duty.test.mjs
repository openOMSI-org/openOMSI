import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import vm from 'node:vm';

// The module with its imports stubbed (see random-bus.test.mjs).
async function load(services = {}) {
  const source = await readFile(new URL('../ui/js/pages/random-duty.js', import.meta.url), 'utf8');
  const context = vm.createContext({});
  const module = new vm.SourceTextModule(source, { context });
  const imports = new Map([...source.matchAll(/import\s*\{([^}]+)\}\s*from\s*['"]([^'"]+)['"]/g)].map((m) => [m[2], m[1].split(',').map((s) => s.trim())]));
  const stubs = {
    depotRun: (x) => !x.line,
    busFile: (f) => f.toLowerCase(),
    favKey: (f) => f.toLowerCase(),
    transportRefusal: (map, v) => (map?.trams && !v.tram ? 'trams only' : null),
    randomBus: (list) => (list.length ? { bus: list[0].file, paint: '' } : null),
    ...services,
  };
  await module.link((specifier) => new vm.SyntheticModule(imports.get(specifier), function () {
    for (const name of imports.get(specifier)) this.setExport(name, stubs[name] ?? (() => null));
  }, { context }));
  await module.evaluate();
  return module.namespace;
}

const h = 3600;
const trip = (index, from, to, line = '1') => ({ index, line, departure: from * h, arrival: to * h });
const tour = (number, runs, ...trips) => ({ number, runs, trips });
const lines = [
  { name: 'closed', user_allowed: false, tours: [tour('x', true, trip(0, 8, 9))] },
  { name: '1', user_allowed: true, tours: [
    tour('1/1', true, trip(0, 5, 5.5, ''), trip(1, 6, 7), trip(2, 7, 8), trip(3, 17, 18)),
    tour('1/2', false, trip(0, 8, 9)),
  ] },
  { name: 'N1', user_allowed: true, tours: [tour('N', true, trip(0, 23, 24), trip(1, 25, 26))] },
];
const every = (run) => {
  const seen = new Set();
  for (const a of [0, 0.5, 0.999]) for (const b of [0, 0.999]) for (const c of [0, 0.4, 0.999]) {
    const draws = [a, b, c];
    const r = run(() => draws.shift());
    seen.add(r && `${r.tour.number}:${r.trip.index}`);
  }
  return [...seen].sort();
};

test('a random duty runs that day, on a line open to the player, from a trip with passengers (#5330)', async () => {
  const { randomDuty } = await load();
  assert.deepEqual(every((rnd) => randomDuty(lines, {}, rnd)), ['1/1:1', '1/1:2', '1/1:3', 'N:0', 'N:1']);
});

test('the time and the length narrow it down, over midnight too', async () => {
  const { randomDuty } = await load();
  assert.deepEqual(every((rnd) => randomDuty(lines, { start: 'early' }, rnd)), ['1/1:1', '1/1:2']);
  assert.deepEqual(every((rnd) => randomDuty(lines, { start: 'night' }, rnd)), ['N:0', 'N:1']);
  assert.deepEqual(every((rnd) => randomDuty(lines, { start: 'now', now: 0.5 * h }, rnd)), ['N:1']);
  assert.deepEqual(every((rnd) => randomDuty(lines, { length: 'long' }, rnd)), ['1/1:1', '1/1:2']);
  assert.equal(randomDuty(lines, { start: 'day' }), null);
  assert.equal(randomDuty([], {}), null);
});

test('the bus is one the timetable gives the tour, else any the map takes', async () => {
  const { busForDuty } = await load();
  const list = [
    { file: 'A.bus', paints: ['Red'], numbers: [['12', '']] },
    { file: 'B.bus', paints: [], missing_packs: ['Pack'] },
  ];
  const plain = (x) => x && `${x.bus}|${x.paint}|${x.number}`;
  const given = [{ file: 'b.bus', paint: '', number: '' }, { file: 'a.bus', paint: 'Red', number: '12' }];
  assert.equal(plain(busForDuty(given, list, null, null, () => 0)), 'A.bus|Red|12');
  assert.equal(plain(busForDuty([], list, null, null, () => 0)), 'A.bus||');
  assert.equal(busForDuty(given, list, null, []), null, 'no starred bus');
});

test('time_sync locks the roll to the next hour of local time', async () => {
  const day = [{ name: '1', user_allowed: true, tours: [tour('1/1', true, trip(0, 6, 7), trip(1, 20.5, 21.5))] }];
  const runRoll = async (settings, choice, wish, localMinutes = 20 * 60) => {
    let picked = null;
    const errors = [];
    const { roll } = await load({
      S: { settings, choice: { map: 'm', time: 6 * 60, lan_mode: 'off', ...choice }, lines: { list: day }, favourites: [] },
      realTime: () => !!settings.use_real_time,
      localNow: () => ({ time: localMinutes }),
      selectableVehicles: () => [],
      chooseTour: (_t, x) => { picked = x.index; },
      t: (s) => s,
      toast: (msg, kind) => { if (kind === 'error') errors.push(msg); },
    });
    await roll({ start: 'any', length: 'any', starred: false, ...wish });
    return { picked, errors };
  };

  assert.deepEqual(await runRoll({ time_sync: true }, {}, { start: 'any' }), { picked: 1, errors: [] });
  assert.deepEqual(await runRoll({ time_sync: true }, {}, { start: 'early' }), { picked: 1, errors: [] });
  assert.equal((await runRoll({ time_sync: true }, {}, { start: 'any' }, 12 * 60)).picked, null);
  assert.equal((await runRoll({ time_sync: true }, {}, { start: 'any' }, 12 * 60)).errors.length, 1);
  assert.deepEqual(await runRoll({ time_sync: true }, { lan_mode: 'join' }, { start: 'any' }), { picked: 0, errors: [] });
  assert.deepEqual(await runRoll({ time_sync: false }, {}, { start: 'early' }), { picked: 0, errors: [] });
  assert.deepEqual(await runRoll({ time_sync: false }, {}, { start: 'now' }), { picked: 0, errors: [] });
});
