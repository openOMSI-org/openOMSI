import test from 'node:test';
import assert from 'node:assert/strict';
import { describe, pinGroups, readDictionary } from '../ui/js/setvar-pins.js';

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
