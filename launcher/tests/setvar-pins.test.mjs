import test from 'node:test';
import assert from 'node:assert/strict';
import { optionValues, thumbnailContext, frameSize, displayedPins, inCategory, dictionaryStore, describe, pinGroups, readDictionary } from '../ui/js/setvar-pins.js';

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

test('large preview frames keep their aspect and hit targets in CSS pixels', () => {
  for (const [width,height,dpr,w,h] of [
    [2800,900,2,4096,1317], [900,2800,2,1317,4096],
    [5120,2880,1,4096,2304], [3000,2600,2,4096,3550],
    [1280,720,1.5,1920,1080], [2048,1152,2,4096,2304],
  ]) {
    assert.deepEqual(frameSize(width,height,dpr), {w,h});
    const pins = displayedPins([['grille',[0.8,0.2]]], width,height,w,h);
    const [target] = pinGroups(pins,width,height);
    assert.deepEqual(target.names, ['grille']);
    assert.ok(Math.abs(target.x - 0.8)*width < 1);
    assert.ok(Math.abs(target.y - 0.2)*height < 1);
  }
});

test('cover maps the actual frame and clips pins during resize on either axis', () => {
  const pins = [['a',[0.2,0.2]], ['b',[0.01,0.01]]];
  const [[, [,y]]] = displayedPins(pins,2800,900,4096,1800);
  assert.equal(Math.round(y*900),81);
  assert.equal(displayedPins(pins,2800,900,4096,1800).length,1);
  assert.deepEqual(displayedPins(pins,900,2800,1800,4096), [['a',[y,0.2]]]);
});

test('Studio categories, sides and option labels inherit independently', () => {
  const d = readDictionary(JSON.stringify({
    global:{vis_wheels:{label:'Wheels',category:'引擎',options:{1:'Classic'}}},
    vehicles:{TEST:{vis_wheels:{category:'配件',side:'外观',description:'Trim'}},
      [bus]:{VIS_WHEELS:{side:'Inside',category:'unknown',options:{0:'Stock'}}}},
  }));
  const item = describe(d,bus,variable);
  assert.ok(inCategory(item,'accessories','interior'));
  assert.ok(!inCategory(item,'accessories','exterior'));
  assert.equal(item.label,'Wheels');
  assert.equal(item.description,'Trim');
  assert.deepEqual({...item.options},{0:'Stock',1:'Classic'});
  assert.equal(describe(d,'Vehicles/Test/B.bus',variable).side,'exterior');
  assert.equal(describe(d,'Vehicles/Else/B.bus',variable).category,'engine');
});

test('script-only, unclassified and aliased settings are reachable without pins', () => {
  for (const [key,expected] of [['gearbox','transmission'],[1,'transmission'],['燃料','fuel'],
    ['发动机','engine'],['parts','accessories'],[null,'accessories']]) {
    const d = readDictionary(JSON.stringify({global:{unknown:{category:key}}}));
    const entry = describe(d,bus,{name:'unknown'});
    assert.ok(inCategory(entry,'',''));
    assert.ok(inCategory(entry,expected,''));
  }
  assert.equal(describe(null,bus,{name:'vis_motor'}).category,'engine');
  assert.equal(describe(null,bus,{name:'gearbox'}).category,'transmission');
  assert.equal(describe(null,bus,{name:'cng'}).category,'fuel');
  assert.equal(describe(null,bus,{name:'vis_steering_wheel'}).side,'interior');
  assert.equal(describe(null,bus,variable).side,'exterior');
});

test('switching the active option keeps its thumbnails across overrides and automatic', () => {
  const key = (values, paint = 'Red', lights = false) =>
    thumbnailContext({ paint, lights, values }, 'door');
  const initial = key({ wheel: '1' });
  assert.equal(key({ door: '1', wheel: '1' }), initial);
  assert.equal(key({ wheel: '1', door: '0' }), initial);
  assert.notEqual(key({ wheel: '0' }), initial);
  assert.notEqual(key({ wheel: '1' }, 'Blue'), initial);
  assert.notEqual(key({ wheel: '1' }, 'Red', true), initial);
});

test('a CTI with only zero retains the model visibility option and its thumbnail', () => {
  const paint = { value:'0', paints:['S2R-0067'] };
  const values = optionValues([paint], ['1','0','1.0','invalid']);
  assert.deepEqual(values, [paint, { value:'1', paints:[] }]);
  assert.deepEqual(optionValues([paint]), [paint]);
  assert.deepEqual(optionValues([], ['10','2']).map(x => x.value), ['0','2','10']);
});
