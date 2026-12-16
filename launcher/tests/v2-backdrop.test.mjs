import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';

globalThis.window ||= {};
const { photoList, photoAuthor } = await import('../ui/js/backdrop.js');

const sha = (c) => c.repeat(64);

test('the photo author is read as on the loading screen', () => {
  assert.equal(photoAuthor('sarkzin9.png'), 'sarkzin9');
  assert.equal(photoAuthor('sarkzin9_1.webp'), 'sarkzin9');
  assert.equal(photoAuthor('solaris_1261.png'), 'solaris_1261');
  assert.equal(photoAuthor('RPEGAMES_1.jpeg'), 'RPEGAMES');
});

test('only valid, distinct catalog entries are used', () => {
  const list = photoList({ version: 1, photos: [
    { name: 'a.png', sha256: sha('a'), size: 10 },
    { name: 'a_1.png', sha256: sha('a'), size: 10 },
    { name: 'b.png', sha256: 'nothex', size: 10 },
    { name: '../c.png', sha256: sha('c'), size: 10 },
    { name: 'd.png', sha256: sha('d'), size: 2_000_000 },
    { name: 'e.png', sha256: sha('e'), size: 5 },
  ] });
  assert.deepEqual(list, [{ sha256: sha('a'), author: 'a' }, { sha256: sha('e'), author: 'e' }]);
  assert.deepEqual(photoList({ version: 2, photos: [] }), []);
  assert.deepEqual(photoList(null), []);
});

test('the launcher CSP lets in the community catalog and nothing else of raw.githubusercontent.com', () => {
  const csp = JSON.parse(readFileSync(new URL('../src-tauri/tauri.conf.json', import.meta.url), 'utf8')).app.security.csp;
  const raw = (src) => src.split(/\s+/).filter((s) => s.includes('raw.githubusercontent.com'));
  assert.deepEqual(raw(csp['img-src']), ['https://raw.githubusercontent.com/openOMSI-org/GameImages/catalog/']);
  assert.deepEqual(raw(csp['connect-src']), ['https://raw.githubusercontent.com/openOMSI-org/GameImages/catalog/manifest.json']);
});
