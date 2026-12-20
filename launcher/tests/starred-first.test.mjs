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
  { file: 'Vehicles/A/a.bus', name: 'Alpha', manufacturer: 'Aa' },
  { file: 'Vehicles\\B\\b.bus', name: 'Beta', manufacturer: 'Bb' },
  { file: 'Vehicles/C/c.bus', name: 'Gamma', manufacturer: 'Cc' },
];

test('families with a starred bus come first, the rest keep their order', async () => {
  const { families } = await picker();
  assert.deepEqual([...families(buses).map((f) => f.name)], ['Alpha', 'Beta', 'Gamma']);
  assert.deepEqual([...families(buses, ['vehicles/c/c.bus', 'vehicles/b/b.bus']).map((f) => f.name)], ['Beta', 'Gamma', 'Alpha']);
});

test('a favourite key ignores case and path separators', async () => {
  const { favKey } = await picker();
  assert.equal(favKey('Vehicles\\B\\b.bus'), 'vehicles/b/b.bus');
});
