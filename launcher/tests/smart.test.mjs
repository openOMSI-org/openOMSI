import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { changed, downloading, fitTag, gigabytes, installed, withService, withSource } from '../ui/js/pages/smart-model.js';

const config = { enabled: false, source: 'local', local: { model: 'a', gpu: true }, external: { provider: 'openai', endpoint: 'https://x', model: 'm' }, vehicles: { enabled: true, model: 'a' }, passengers: { enabled: true, model: 'b' } };
const local = {
  engine: { progress: { state: 'done' } },
  models: [{ id: 'a', name: 'A', progress: { state: 'done' } }, { id: 'b', name: 'B', progress: { state: 'paused' } }],
  own: [{ id: 'file:c.gguf', name: 'c.gguf' }],
};

test('one value changes and the rest stays', () => {
  const next = changed(config, 'vehicles.interval_s', 6);
  assert.deepEqual(next.vehicles, { enabled: true, model: 'a', interval_s: 6 });
  assert.equal(next.local, config.local);
  assert.equal(changed(config, 'enabled', true).enabled, true);
  assert.equal(config.enabled, false);
});

test('another service or place forgets the models and the address of the last', () => {
  const service = withService(config, 'anthropic');
  assert.deepEqual(service.external, { provider: 'anthropic', endpoint: '', model: '' });
  assert.equal(service.vehicles.model + service.passengers.model, '');
  const place = withSource(config, 'external');
  assert.deepEqual([place.source, place.vehicles.model, place.external.model], ['external', '', 'm']);
});

test('only models that are there can be chosen', () => {
  assert.deepEqual(installed(local), [['a', 'A'], ['file:c.gguf', 'c.gguf']]);
  assert.deepEqual(installed(null), []);
  assert.equal(downloading(local), false);
  assert.equal(downloading({ ...local, engine: { progress: { state: 'checking' } } }), true);
  assert.equal(downloading(null), false);
});

test('sizes and how a model fits are told in words', () => {
  assert.equal(gigabytes(2740937888), '2.7 GB');
  assert.equal(gigabytes(33135057), '33 MB');
  assert.deepEqual(fitTag('tight'), ['warn', 'Tight on memory']);
  assert.equal(fitTag('unknown'), null);
});

test('a download begins only after the player has said yes', () => {
  const source = readFileSync(new URL('../ui/js/pages/smart.js', import.meta.url), 'utf8');
  const act = source.slice(source.indexOf('const act = async'), source.indexOf('const test = async'));
  assert.ok(act.indexOf("what === 'download' && !(await ask(") < act.indexOf('await call('));
  assert.equal(source.split("'llm_download'").length, 2);
});

test('every text of the page is in the language files', () => {
  const known = readFileSync(new URL('../../crates/omsi-app/locales/app.yml', import.meta.url), 'utf8');
  const source = ['smart.js', 'smart-model.js'].map((f) => readFileSync(new URL(`../ui/js/pages/${f}`, import.meta.url), 'utf8')).join('\n');
  const texts = [...source.matchAll(/ (?:label|title|hint|placeholder)="([^"]+)"/g), ...source.matchAll(/\bt\('([^']+)'/g), ...source.matchAll(/'([A-Z][a-z][^'\n]*)'/g)].map((m) => m[1]);
  assert.ok(texts.length > 40);
  for (const text of new Set(texts)) assert.ok(known.includes(`\n${JSON.stringify(text)}:`), text);
});
