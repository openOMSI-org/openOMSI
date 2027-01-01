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
  assert.match(web, /\$\{!\(session\.manual && mods\.sharing\) && choice\}/);
});

test('missingReport lists missing and different-version items with folder names and hashes', () => {
  const overviewBody = web.slice(web.indexOf('export function overview'), web.indexOf('const SHOWN')).replace('export ', '');
  const reportBody = web.slice(web.indexOf('export const shortHash'), web.indexOf('function partBadge')).replaceAll('export ', '');
  const { overview, missingReport } = new Function(`${overviewBody}\n${reportBody}\nreturn { overview, missingReport };`)();
  const mods = {
    map: { path: 'maps/Alpha/global.cfg', folder: 'maps/Alpha', installed: false, share: false, bytes: 0, hash: 'f1-1234567890abcdef' },
    vehicles: [{ path: 'Vehicles/BusA/a.bus', folder: 'Vehicles/BusA', installed: true, status: 'mismatch', share: false, bytes: 0, hash: 'f1-aaaa1111bbbb2222', local_hash: 'f1-cccc3333dddd4444' }],
    sounds: [{ path: 'Sounds/PackA', folder: 'Sounds/PackA', installed: false, share: false, bytes: 0, hash: 'f1-9999888877776666' }],
    parts: [{ path: 'Sceneryobjects/ObjA', folder: 'Sceneryobjects/ObjA', installed: true, status: 'checking', share: false, bytes: 0 }],
    traffic: [],
    buses: [],
  };
  const o = overview(mods);
  assert.equal(o.issues, 3);
  assert.equal(o.checking, true);
  assert.equal(o.vehicles.mismatch.length, 1);
  assert.equal(o.sounds.missing.length, 1);
  const text = missingReport(mods);
  assert.match(text, /Map:/);
  assert.match(text, /- \[missing\] maps\/Alpha\/global\.cfg \(maps\/Alpha\) \[12345678\]/);
  assert.match(text, /Server buses:/);
  assert.match(text, /- \[different version\] Vehicles\/BusA\/a\.bus \(Vehicles\/BusA\) \[server aaaa1111, installed cccc3333\]/);
  assert.match(text, /Sound folders:/);
  assert.match(text, /- \[missing\] Sounds\/PackA \[99998888\]/);
});

test('the dialog stops checking, and a failed second look keeps the list', () => {
  const body = web.slice(web.indexOf('function partBadge'), web.indexOf('function Part({'));
  const badge = new Function('t', 'html', 'Icon', `${body}; return partBadge;`)((text) => text);
  const part = { all: 3, only: '', missing: [], mismatch: [], checking: 1 };
  assert.equal(badge(part, null, false), 'Checking versions...');
  assert.equal(badge(part, null, true), 'All {all} installed');
  const failed = web.slice(web.indexOf('if (refresh || tries)'), web.indexOf('if (session?.manual) toast'));
  assert.match(failed, /late: true/);
  assert.match(failed, /return;/);
  assert.doesNotMatch(failed, /sessionMods: null/);
});
