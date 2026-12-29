import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import vm from 'node:vm';

// The module with its imports stubbed (see random-bus.test.mjs).
async function load() {
  const source = await readFile(new URL('../ui/js/pages/mod-sets.js', import.meta.url), 'utf8');
  const context = vm.createContext({});
  const module = new vm.SourceTextModule(source, { context });
  const imports = new Map([...source.matchAll(/import\s*\{([^}]+)\}\s*from\s*['"]([^'"]+)['"]/g)].map((m) => [m[2], m[1].split(',').map((s) => s.trim())]));
  await module.link((specifier) => new vm.SyntheticModule(imports.get(specifier), function () {
    for (const name of imports.get(specifier)) this.setExport(name, () => null);
  }, { context }));
  await module.evaluate();
  return module.namespace;
}

const mod = (id, name, path, enabled) => ({ id, name, paths: [path], enabled });
const ids = (list) => [...list].map((m) => m.id).join();

test('a set switches its own mods on, the others off, and says which are gone (#5347)', async () => {
  const { planOf, member } = await load();
  const installed = [mod('a', 'A', 'Vehicles/A', true), mod('b', 'B', 'maps/B', false), mod('c', 'C', 'Vehicles/C', true)];
  const plan = planOf({ mods: [member(installed[0]), member(installed[1]), { id: 'x', name: 'Gone', path: 'maps/X' }] }, installed);
  assert.equal(ids(plan.on), 'b');
  assert.equal(ids(plan.off), 'c');
  assert.equal([...plan.missing].join(), 'Gone');
  const all = planOf(null, installed);
  assert.equal(`${ids(all.on)}|${ids(all.off)}`, 'b|', 'all mods is the way back');
});

test('a mod that got another id since is still found by what it holds', async () => {
  const { planOf } = await load();
  const now = [mod('SD202', 'SD202', 'Vehicles/SD202', false)];
  const plan = planOf({ mods: [{ id: 'found:Vehicles/SD202', name: 'old name', path: 'vehicles\\sd202' }] }, now);
  assert.equal(ids(plan.on), 'SD202');
  assert.equal(plan.missing.length, 0);
});

test('a set renamed or changed keeps its place in the list', async () => {
  const { withSet } = await load();
  const sets = [{ name: 'Berlin' }, { name: 'Poland' }];
  assert.equal([...withSet(sets, 'berlin', { name: 'Spandau' })].map((x) => x.name).join(), 'Spandau,Poland');
  assert.equal([...withSet(sets, 'New', { name: 'New' })].map((x) => x.name).join(), 'Berlin,Poland,New');
});
