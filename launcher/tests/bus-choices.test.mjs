import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import vm from 'node:vm';

async function load(name) {
  const source = await readFile(new URL(`../ui/js/pages/${name}`, import.meta.url), 'utf8');
  const context = vm.createContext({ window: {} });
  const module = new vm.SourceTextModule(source, { context });
  const imports = new Map([...source.matchAll(/import\s*\{([^}]+)\}\s*from\s*['"]([^'"]+)['"]/g)].map((m) => [m[2], m[1].split(',').map((s) => s.trim())]));
  await module.link((specifier) => new vm.SyntheticModule(imports.get(specifier), function () {
    for (const x of imports.get(specifier)) this.setExport(x, () => null);
  }, { context }));
  await module.evaluate();
  return module.namespace;
}

const plain = (x) => JSON.parse(JSON.stringify(x));

const bus = (name, order, doors, gearbox, extra = {}) => ({
  file: `Vehicles/City/${name}.bus`, folder: 'City', manufacturer: 'Aa', type_name: `City ${name}`, name: `Aa City ${name}`,
  choice: { group: 'Town bus', row: 'Model 1', keys: ['doors', 'gearbox'], values: [doors, gearbox], order, ...extra },
});

const all = [
  bus('a', 1, '2', 'Voith'),
  bus('b', 0, '2', 'ZF'),
  bus('c', 2, '3', 'Voith'),
  { file: 'Vehicles/City/old.bus', folder: 'City', manufacturer: 'Aa', type_name: 'City old', name: 'Aa City old' },
];
const [a, b, c, old] = all;

test('the buses of a line are one entry, standing for the chosen bus or the default', async () => {
  const { foldRows, holds } = await load('bus-choices.js');
  const rows = foldRows(all);
  assert.deepEqual(plain(rows.map((x) => [x.file, x.rowTitle ?? null])), [[b.file, 'Model 1'], [old.file, null]]);
  assert.ok(holds(rows[0], c.file));
  assert.ok(!holds(rows[0], old.file));
  assert.equal(foldRows(all, [c.file])[0].file, c.file);
  assert.equal(foldRows([a, old], [c.file])[0].file, a.file);
});

test('a drop-down offers what exists with the choices above it', async () => {
  const { dropdowns } = await load('bus-choices.js');
  const of = (v) => plain(dropdowns(all, v).map((d) => [d.label, d.value, d.options.map(([x]) => x)]));
  assert.deepEqual(of(b), [['Doors', '2', ['2', '3']], ['Gearbox', 'ZF', ['ZF', 'Voith']]]);
  assert.deepEqual(of(c), [['Doors', '3', ['2', '3']], ['Gearbox', 'Voith', ['Voith']]]);
  assert.deepEqual(plain(dropdowns(all, old)), []);
});

test('a change keeps the choices below it where such a bus exists', async () => {
  const { pickChoice } = await load('bus-choices.js');
  assert.equal(pickChoice(all, b, 1, 'Voith'), a.file);
  assert.equal(pickChoice(all, b, 0, '3'), c.file);
  assert.equal(pickChoice(all, c, 0, '2'), a.file);
});

test('a translated value is shown and the file value decides', async () => {
  const { dropdowns } = await load('bus-choices.js');
  const low = bus('l', 0, '2', 'Low', { keys: ['doors', 'Dach'], shown: ['2', 'Tief'] });
  const [, roof] = dropdowns([low], low);
  assert.deepEqual(plain([roof.label, roof.known, roof.value, roof.options]), ['Dach', false, 'Low', [['Low', 'Tief']]]);
});

test('a key of any name is shown as written, not looked up among the built-in properties', async () => {
  const { dropdowns } = await load('bus-choices.js');
  for (const key of ['constructor', 'toString', '__proto__']) {
    const v = bus('k', 0, '2', 'ZF', { keys: ['doors', key] });
    const [, d] = dropdowns([v], v);
    assert.deepEqual([d.known, d.label], [false, key]);
  }
});

test('a line with a group is listed under it by its name; other buses stay as they were', async () => {
  const { foldRows } = await load('bus-choices.js');
  const { families } = await load('bus-picker.js');
  const out = families(foldRows(all));
  assert.deepEqual(plain(out.map((f) => [f.name, f.versions.map((x) => x.label)])), [['City old', ['City old']], ['Town bus', ['Model 1']]].map(([n, l]) => [n === 'City old' ? old.name : n, l]));
  assert.deepEqual(plain(families(foldRows(all), ['vehicles/city/c.bus']).map((f) => f.name)), ['Town bus', old.name]);
});

test('two folders with a group of the same name stay two lists', async () => {
  const { foldRows } = await load('bus-choices.js');
  const { families } = await load('bus-picker.js');
  const other = { ...bus('z', 0, '2', 'ZF'), file: 'Vehicles/Town/z.bus', folder: 'Town' };
  assert.deepEqual(plain(families(foldRows([a, other])).map((f) => f.name)), ['Town bus', 'Town bus']);
});
