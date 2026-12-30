import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';

const source = await readFile(new URL('../ui/js/data.js', import.meta.url), 'utf8');
const body = source.match(/export (function unpackLines[\s\S]*?\n})\n/)[1];
const unpackLines = new Function(`${body}; return unpackLines;`)();

test('each trip gets its own times over the shared run of stops', () => {
  const trip = (departure) => ({ departure });
  const lines = unpackLines({
    lines: [{ tours: [{ trips: [trip(100), trip(700)] }] }, { tours: [{ trips: [trip(50)] }] }],
    patterns: [[['A', 0, false], ['B', 90, true]], [['C', 0, false]]],
    runs: [0, 0, 1],
  });
  const trips = lines.flatMap((l) => l.tours).flatMap((t) => t.trips);
  assert.deepEqual(trips[1].stops, [{ name: 'A', arr: 700, dep: 700, passed: false }, { name: 'B', arr: 790, dep: 790, passed: true }]);
  assert.deepEqual(trips[2].stops.map((s) => s.name), ['C']);
  assert.equal({ ...trips[0] }.stops.length, 2);
});

test('the plain list of the mock data is left as it is', () => {
  assert.deepEqual(unpackLines([]), []);
});
