import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import vm from 'node:vm';

const context = vm.createContext({});
const source = await readFile(new URL('../ui/js/pages/friends.js', import.meta.url), 'utf8');
const module = new vm.SourceTextModule(source, { context });
const names = new Map([...source.matchAll(/import\s*\{([^}]+)\}\s*from\s*['"]([^'"]+)['"]/g)].map((m) => [m[2], m[1].split(',').map((n) => n.trim())]));
await module.link((from) => new vm.SyntheticModule(names.get(from), function () {
  for (const n of names.get(from)) this.setExport(n, n);
}, { context }));
await module.evaluate();

test('friends who can be joined come first, those who are away last', () => {
  const friend = (name, online) => ({ name, online });
  const on = (playing, join = null) => ({ playing, map: '', join });
  const list = [friend('Zoe', null), friend('Ana', null), friend('Ben', on(false)), friend('Cem', on(true)), friend('Dan', on(true, 'OPENOMSI-K7M4P2'))];
  assert.equal(module.namespace.sorted(list).map((f) => f.name).join(' '), 'Dan Cem Ben Ana Zoe');
  assert.equal(list[0].name, 'Zoe');
});
