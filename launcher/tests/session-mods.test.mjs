// Mods of a session joined: what is counted as missing and as downloadable, and the terms'
// version, which the game, the web launcher and the Apple launcher must agree on.
// Run: node --test launcher/tests/session-mods.test.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';

const read = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), 'utf8');
const web = read('launcher/ui/js/session-mods.js');

test('one version of the terms everywhere', () => {
  const number = (path, find) => Number(read(path).match(find)?.[1]);
  const terms = number('launcher/ui/js/session-mods.js', /MOD_TERMS = (\d+)/);
  assert.ok(terms >= 1);
  assert.equal(number('crates/omsi-lan/src/mods/upload/sending.rs', /TERMS: u32 = (\d+)/), terms);
  assert.equal(number('apple/Shared/Views/ModSharing.swift', /static let terms = (\d+)/), terms);
});

test('a paid add-on is said to be one, whatever its author file says', () => {
  const word = new Function(`${web.slice(web.indexOf('export const busWord'), web.indexOf('/** The setting: turned')).replace('export ', '')}; return busWord;`)();
  assert.match(word({ paid: true, share: false }), /paid add-on from Steam/);
  assert.match(word({ paid: false, share: true }), /allows sharing/);
  assert.match(word({ paid: false, share: false }), /has not allowed/);
});

test('the overview counts what is missing and what its author lets go', () => {
  const body = web.slice(web.indexOf('export function overview'), web.indexOf('const SHOWN'));
  const overview = new Function(`${body.replace('export ', '')}; return overview;`)();
  const mod = (path, installed, share, bytes = 0) => ({ path, installed, share, bytes });
  const o = overview({
    map: mod('maps/A/global.cfg', false, false),
    parts: [mod('Sceneryobjects/a', true, true, 5), mod('Sceneryobjects/b', false, true, 7)],
    traffic: [],
    buses: [mod('Vehicles/z/z.bus', false, false), mod('Vehicles/y/y.bus', false, true, 11)],
  });
  assert.equal(o.map.missing.length, 1);
  assert.deepEqual([o.parts.all, o.parts.missing.length], [2, 1]);
  assert.deepEqual(o.buses.missing.map((m) => m.share), [true, false]);
  assert.deepEqual([o.offered.length, o.bytes], [2, 18]);
  assert.deepEqual(overview({}).offered, []);
});

test('a player may say yes before anything can be downloaded', () => {
  // (a bus an admin approves later comes only to a game started with that yes)
  const line = web.match(/const wants = (.*);/)[1];
  const wants = new Function('mods', 'take', 'agreed', 's', `return ${line};`);
  const s = { settings: {} };
  assert.equal(wants({ sharing: true, buses: [] }, true, () => true, s), true);
  assert.equal(wants({ sharing: true }, false, () => true, s), false);
  assert.equal(wants({ sharing: true }, true, () => false, s), false);
  assert.equal(wants({ sharing: false }, true, () => true, s), false);
  assert.match(web, /\$\{mods\.sharing \? html`<\$\{Toggle\} checked=\$\{wants\}/);
});
