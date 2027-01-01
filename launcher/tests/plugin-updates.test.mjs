import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import vm from 'node:vm';

// The plugins page with its imports stubbed (see display-format.test.mjs): `updateOf` uses none of them.
async function page() {
  const source = await readFile(new URL('../ui/js/pages/plugins.js', import.meta.url), 'utf8');
  const context = vm.createContext({ window: {} });
  const module = new vm.SourceTextModule(source, { context });
  const imports = new Map([...source.matchAll(/import\s*\{([^}]+)\}\s*from\s*['"]([^'"]+)['"]/g)].map((m) => [m[2], m[1].split(',').map((s) => s.trim())]));
  await module.link((specifier) => new vm.SyntheticModule(imports.get(specifier), function () {
    for (const name of imports.get(specifier)) this.setExport(name, () => null);
  }, { context }));
  await module.evaluate();
  return module.namespace;
}

const entries = [
  { id: 'reversing-camera', version: '1.1.0', installed: '1.0.0', update: true },
  { id: 'speed-warning', version: '1.0.0', installed: '1.0.0', update: false },
];

test('an installed plugin finds its newer version in the catalog', async () => {
  const { updateOf } = await page();
  assert.equal(updateOf({ name: 'reversing-camera/', catalog: '1.0.0' }, entries), entries[0]);
  assert.equal(updateOf({ name: 'speed-warning/', catalog: '1.0.0' }, entries), undefined);
  assert.equal(updateOf({ name: 'reversing-camera/', catalog: null }, entries), undefined, 'not put there by the catalog');
  assert.equal(updateOf({ name: 'reversing-camera/', catalog: '1.1.0' }, entries), undefined, 'updated since the catalog was read');
  assert.equal(updateOf({ name: 'reversing-camera/', catalog: '1.0.0' }, []), undefined, 'no catalog, as offline');
});
