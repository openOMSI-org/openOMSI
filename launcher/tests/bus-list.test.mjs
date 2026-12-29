import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import vm from 'node:vm';

async function load(name, services = {}) {
  const source = await readFile(new URL(`../ui/js/pages/${name}`, import.meta.url), 'utf8');
  const context = vm.createContext({ window: {} });
  const module = new vm.SourceTextModule(source, { context });
  const imports = new Map([...source.matchAll(/import\s*\{([^}]+)\}\s*from\s*['"]([^'"]+)['"]/g)].map((m) => [m[2], m[1].split(',').map((s) => s.trim())]));
  await module.link((specifier) => new vm.SyntheticModule(imports.get(specifier), function () {
    for (const x of imports.get(specifier)) this.setExport(x, services[x] ?? (() => null));
  }, { context }));
  await module.evaluate();
  return module.namespace;
}

// (the game's omsi-launcher-model runs the same cases)
test('makes, models and versions are those of the shared cases', async () => {
  const { families } = await load('bus-picker.js');
  const { byMaker, withoutMaker } = await load('bus-list.js');
  const { cases } = JSON.parse(await readFile(new URL('fixtures/bus-list.json', import.meta.url), 'utf8'));
  for (const c of cases) {
    const buses = c.buses.map(([manufacturer, type_name, file]) => ({ manufacturer, type_name, file, name: `${manufacturer} ${type_name}`.trim() }));
    const list = byMaker(families(buses, c.starred)).map((m) => [m.maker, m.count, ...m.fams.map((f) => [withoutMaker(f.name, f.maker), ...f.versions.map((x) => [x.label, x.v.file])])]);
    assert.deepEqual(JSON.parse(JSON.stringify(list)), c.list, c.name);
  }
});
