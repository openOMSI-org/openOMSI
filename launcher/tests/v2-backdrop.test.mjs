import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';

globalThis.window ||= {};
const { readPhoto } = await import('../ui/js/backdrop.js');

const answer = (head, bytes = [1, 2, 3]) => new Uint8Array([...new TextEncoder().encode(head), 10, ...bytes]).buffer;

test('a photo from the launcher is its header line, then its bytes', async () => {
  const photo = readPhoto(answer('{"type":"image/webp","credit":"sarkzin9"}', [82, 73, 70, 70]));
  assert.equal(photo.credit, 'sarkzin9');
  assert.equal(photo.blob.type, 'image/webp');
  assert.deepEqual([...new Uint8Array(await photo.blob.arrayBuffer())], [82, 73, 70, 70]);
  assert.equal(readPhoto(answer('{"type":"image/png","credit":null}')).credit, null);
});

test('anything but a photo is refused', () => {
  assert.equal(readPhoto(answer('{"type":"text/html","credit":"x"}')), null);
  assert.equal(readPhoto(answer('not json')), null);
  assert.equal(readPhoto(new TextEncoder().encode('<html>404</html>').buffer), null);
});

test('the photos come through the launcher: the page reaches no photo host', () => {
  const csp = JSON.parse(readFileSync(new URL('../src-tauri/tauri.conf.json', import.meta.url), 'utf8')).app.security.csp;
  for (const src of ['img-src', 'connect-src']) assert.ok(!csp[src].includes('raw.githubusercontent.com'), src);
});

test('the launcher fixture is a photo the browser checks can show', () => {
  // (a Buffer can be a view into a larger ArrayBuffer: hand over exactly its bytes, as fetch does)
  const file = readFileSync(new URL('./fixtures/backdrop_photo.bin', import.meta.url));
  const photo = readPhoto(file.buffer.slice(file.byteOffset, file.byteOffset + file.byteLength));
  assert.equal(photo.blob.type, 'image/webp');
  assert.ok(photo.credit);
});
