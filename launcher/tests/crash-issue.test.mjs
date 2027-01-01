// The crash report's address: GitHub's sign-in page gets it encoded once more and fails on a long one.
import assert from 'node:assert/strict';
import test from 'node:test';

globalThis.window = globalThis.window || {};
globalThis.location ??= { search: '', hash: '' };
globalThis.navigator ??= { userAgent: '' };
globalThis.requestAnimationFrame = globalThis.requestAnimationFrame || (() => 0);
const { issueUrl } = await import('../ui/js/crash.js');

test('a long log is cut to what GitHub keeps for a player who is not signed in', () => {
  const tail = `system: Linux\n...\n${'[t INFO g] scenery: 1 sounds (12 m away)\n'.repeat(900)}the very end`;
  const url = issueUrl({ version: '1', os: 'linux', what: 'panicked', gap: '...', tail });
  assert.ok(encodeURIComponent(url).length <= 5000, url);
  const body = new URL(url).searchParams.get('body');
  assert.match(body, /system: Linux/);
  assert.match(body, /the very end/);
  assert.ok(body.length > 2000, String(body.length));
});
