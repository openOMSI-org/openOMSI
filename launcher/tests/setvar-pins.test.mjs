import test from 'node:test';
import assert from 'node:assert/strict';
import { dictionaryStore, describe, pinGroups, readDictionary } from '../ui/js/setvar-pins.js';

const bus = 'Vehicles/Test/Example.bus';
const variable = { name:'vis_wheels' };

test('a more specific entry only overrides the fields it supplies', () => {
  const d = readDictionary(JSON.stringify({
    global: { VIS_WHEELS: { label: 'Wheels', options: { 0: 'Stock', 1: 'Other' } } },
    vehicles: {
      test: { vis_wheels: { description: 'Both axles', options: { 1: 'Chrome' } } },
      'Vehicles\\Test\\Example.bus': { vis_wheels: { label: 'Hubcaps' } },
    },
  }));
  const e = describe(d, bus, variable);
  assert.equal(e.label, 'Hubcaps');
  assert.equal(e.description, 'Both axles');
  assert.equal(e.options[0], 'Stock');
  assert.equal(e.options[1], 'Chrome');
  assert.equal(describe(d, 'Vehicles/Other/car.bus', variable).label, 'Wheels');
});

test('missing labels and malformed imports do not change the vehicle', () => {
  assert.throws(() => readDictionary('[]'));
  assert.throws(() => readDictionary('!'));
  const d = readDictionary('\uFEFF{"global":{"vis_wheels":{"label":42,"options":{"1":[]}}}}');
  assert.equal(describe(d, bus, variable).label, variable.name);
  assert.equal(describe(d, bus, variable).options[1], undefined);
  assert.deepEqual(variable, { name: 'vis_wheels' });
});

test('overlapping controls share a target until zoom separates them', () => {
  const pins = [['mirror', [0.2,0.3]],['door',[0.22,0.31]],['roof',[0.5,0.1]]];
  assert.deepEqual(pinGroups(pins,800,600).map(p => p.names), [['mirror','door'],['roof']]);
  assert.equal(pinGroups(pins,2000,1000).length, 3);
});

const sample = JSON.stringify({global:{vis_wheels:{label:'Wheel covers'}}});
const upload = (text) => ({size:text.length, text:async () => text});

test('a dictionary survives a bus change and restart until explicitly reset', async () => {
  const data = new Map();
  const storage = () => ({
    getItem: k => data.get(k), setItem: (k,v) => data.set(k,v), removeItem: k => data.delete(k),
  });
  const store = dictionaryStore(storage);
  await store.load(upload(sample));
  for (const file of [bus, 'Vehicles/Other/car.bus', bus]) {
    assert.equal(describe(store.get().dictionary, file, variable).label, 'Wheel covers');
  }
  const next = dictionaryStore(storage);
  assert.equal(describe(next.get().dictionary, bus, variable).label, 'Wheel covers');
  await next.load(null);
  assert.equal(dictionaryStore(storage).get().dictionary, null);
});

test('storage failures keep session data and failed imports preserve it', async () => {
  const store = dictionaryStore(() => { throw Error('blocked'); });
  const active = await store.load(upload(sample));
  assert.equal(active.temporary, true);
  assert.equal((await store.load({size:2097153})).error, 'size');
  assert.equal((await store.load({text:async () => { throw Error(); }})).error, 'read');
  for (const bad of ['!', '{}', '{"vehicles":[],"global":{}}']) {
    assert.equal((await store.load(upload(bad))).error, 'format');
  }
  assert.equal(store.get().dictionary, active.dictionary);
});

test('a slow read cannot undo a reset', async () => {
  const store = dictionaryStore();
  let finish;
  const pending = store.load({text: () => new Promise(resolve => { finish = resolve; })});
  await store.load(null);
  finish(sample);
  assert.equal((await pending).dictionary, null);
});
