import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dictionaryLibrary, dictionaryLanguage, checkPack } from '../ui/js/dictionary-library.js';
import { describe } from '../ui/js/setvar-pins.js';

const sample = JSON.stringify({ global: { vis_x: { label: 'Custom' } } });
const pack = JSON.stringify({ vehicles: { Test: { vis_x: { label: 'Pack', description: 'shared' } } } });
const memory = () => {
  const data = new Map();
  return () => ({ getItem: k => data.get(k), setItem: (k,v) => data.set(k,v), removeItem: k => data.delete(k) });
};
const part = state => describe(state.dictionary, 'Vehicles/Test/a.bus', { name: 'vis_x' });

test('automatic selects an available language and overrides persist', () => {
  assert.equal(dictionaryLanguage('', 'zh-TW'), 'zh');
  assert.equal(dictionaryLanguage('', 'de_AT'), 'de');
  assert.equal(dictionaryLanguage('', 'fr'), 'en');
  const storage = memory();
  dictionaryLibrary(storage).choose('zh', 'de');
  assert.equal(dictionaryLibrary(storage).open('en').lang, 'zh');
});

test('personal labels survive community downloads, switching, restart and removal', async () => {
  const storage = memory();
  const lib = dictionaryLibrary(storage);
  await lib.open('en').personal.load(new Blob([sample]));
  await lib.open('en').pack.load(new Blob([pack]));
  assert.equal(part(lib.open('en')).label, 'Custom');
  assert.equal(part(lib.open('en')).description, 'shared');
  assert.equal(lib.open('zh').dictionary, null);
  const fresh = dictionaryLibrary(storage);
  assert.equal(part(fresh.open('en')).label, 'Custom');
  await fresh.open('en').personal.load(null);
  assert.equal(part(fresh.open('en')).label, 'Pack');
  await fresh.open('en').pack.load(null);
  assert.equal(fresh.open('en').dictionary, null);
});

test('the single legacy import stays assigned to its original language', () => {
  const storage = memory();
  storage().setItem('setvar-dictionary-v1',sample);
  assert.equal(part(dictionaryLibrary(storage).open('de')).label, 'Custom');
  const fresh = dictionaryLibrary(storage);
  assert.equal(fresh.open('en').dictionary, null);
  assert.equal(part(fresh.open('de')).label, 'Custom');
});

test('checking a pack ignores formatting, rejects bad data and never installs it', () => {
  for (const lang of ['en','de','zh']) {
    const raw = readFileSync(new URL('../setvar-dictionaries/setvar-dictionary.' + lang + '.json', import.meta.url),'utf8');
    assert.equal(checkPack(raw, sample), raw);
    assert.equal(checkPack(raw, JSON.stringify(JSON.parse(raw))), null);
  }
  for (const bad of ['<html>', '{}', '{"global":{}}']) assert.throws(() => checkPack(bad, sample));
});
