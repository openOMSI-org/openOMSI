import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import vm from 'node:vm';

// The bus picker with its imports stubbed (see display-format.test.mjs): `randomBus` asks only
// `transportRefusal`, given here as "the map takes trams only".
async function picker() {
  const source = await readFile(new URL('../ui/js/pages/bus-picker.js', import.meta.url), 'utf8');
  const context = vm.createContext({ window: {} });
  const module = new vm.SourceTextModule(source, { context });
  const imports = new Map([...source.matchAll(/import\s*\{([^}]+)\}\s*from\s*['"]([^'"]+)['"]/g)].map((m) => [m[2], m[1].split(',').map((s) => s.trim())]));
  const services = {
    transportRefusal: (map, v) => (map?.trams && !(v.transport || []).includes('tram') ? 'trams only' : null),
  };
  await module.link((specifier) => new vm.SyntheticModule(imports.get(specifier), function () {
    for (const name of imports.get(specifier)) this.setExport(name, services[name] ?? (() => null));
  }, { context }));
  await module.evaluate();
  return module.namespace;
}

const buses = [
  { file: 'Vehicles/A/a.bus', paints: ['Red', 'Blue'] },
  { file: 'Vehicles/B/b.bus', paints: [], missing_packs: ['Pack'] },
  { file: 'Vehicles/T/t.ovh', paints: ['Old'], transport: ['tram'] },
];

test('a random bus is one of those shown that can be driven, with one of its paints (#3822)', async () => {
  const { randomBus } = await picker();
  const seen = new Set();
  for (let i = 0; i < 40; i++) {
    // (the first draw picks the bus, the second its paint)
    const draws = [(i % 8) / 8, Math.floor(i / 8) / 5];
    const r = randomBus(buses, null, () => draws.shift());
    assert.notEqual(r.bus, 'Vehicles/B/b.bus', 'a bus with missing parts is never chosen');
    const v = buses.find((x) => x.file === r.bus);
    assert.ok(['', ...v.paints].includes(r.paint), `a paint of its own: ${r.paint}`);
    seen.add(`${r.bus}|${r.paint}`);
  }
  // every drivable bus and every paint, the standard one too, comes up
  assert.equal(seen.size, 5);
  // (the module runs in a context of its own: its objects are compared by their fields)
  const last = randomBus(buses, null, () => 0.999999);
  assert.equal(`${last.bus}|${last.paint}`, 'Vehicles/T/t.ovh|Old', 'the last of each');
});

test('a random bus keeps to what the map takes, and there may be none', async () => {
  const { randomBus } = await picker();
  for (const x of [0, 0.5, 0.99]) {
    assert.equal(randomBus(buses, { trams: true }, () => x).bus, 'Vehicles/T/t.ovh');
  }
  assert.equal(randomBus(buses.slice(0, 2), { trams: true }), null);
  assert.equal(randomBus([], null), null);
});
