// "Choose archive" on a phone: Android's file picker, or the page's own browser where the app may read the storage.
// Run: node --experimental-vm-modules --test launcher/tests/mobile-mod-archive.test.mjs
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import vm from 'node:vm';

async function choose(label, answer) {
  const calls = [];
  const seen = { installed: [], toasts: [], browsing: [], picking: [] };
  const state = { cache: {}, poll: {}, reading: {}, readError: {}, settling: [], boot: { content_dir: '/data/files' } };
  const context = vm.createContext({});
  const stubs = {
    html: (strings, ...vals) => ({ strings, vals }),
    useState: (v) => [typeof v === 'function' ? v() : v, (x) => x && typeof x === 'object' && 'archive' in x && seen.browsing.push({ ...x })],
    useEffect: () => {},
    useStore: () => state,
    set: (v) => 'pickingMod' in v && seen.picking.push(v.pickingMod),
    toast: (text, kind) => seen.toasts.push([text, kind]),
    remembered: (_, d) => d,
    t: (text, v) => text.replace(/\{(\w+)\}/g, (m, k) => v?.[k] ?? m),
    bytes: (n) => `${n} B`,
    call: async (cmd, args) => {
      calls.push([cmd, { ...args }]);
      if (answer instanceof Error) throw answer;
      return answer;
    },
    onPhone: true,
    installMod: (p) => seen.installed.push(p),
    useConfirm: () => [null, null],
  };
  const source = await readFile(new URL('../ui/js/pages/mods.js', import.meta.url), 'utf8');
  const module = new vm.SourceTextModule(source, { context });
  const names = new Map([...source.matchAll(/import\s*\{([^}]+)\}\s*from\s*['"]([^'"]+)['"]/g)].map((m) => [m[2], m[1].split(',').map((n) => n.trim())]));
  await module.link((from) => new vm.SyntheticModule(names.get(from), function () {
    for (const n of names.get(from)) this.setExport(n, stubs[n] ?? n);
  }, { context }));
  await module.evaluate();
  const button = (v) => {
    if (Array.isArray(v)) return v.reduce((r, x) => r || button(x), null);
    if (!v?.vals) return null;
    const i = v.strings.findIndex((x) => x.includes(`label="${label}"`));
    return i > 0 ? v.vals.slice(i).find((x) => typeof x === 'function') : button(v.vals);
  };
  await button(module.namespace.ModsPage())();
  return { calls, ...seen };
}

test('the copy of the chosen archive is installed', async () => {
  const r = await choose('Choose archive', { path: '/data/files/Mods/.picked/1-2/bus.zip' });
  assert.deepEqual(r.calls, [['pick_mod', { archive: true, mods: '/data/files/Mods' }]]);
  assert.deepEqual(r.installed, ['/data/files/Mods/.picked/1-2/bus.zip']);
  assert.deepEqual(r.picking, [true, false]);
  assert.deepEqual(r.browsing, []);
});

test('nothing chosen: nothing happens', async () => {
  const r = await choose('Choose archive', null);
  assert.deepEqual([r.installed, r.toasts, r.browsing], [[], [], []]);
});

test('the page browses the storage itself where the app may read it, and for a folder', async () => {
  assert.deepEqual((await choose('Choose archive', false)).browsing, [{ archive: true }]);
  assert.deepEqual((await choose('Choose a folder', false)).browsing, [{ archive: false }]);
});

test('a refusal or a failure is told, and the buttons come back', async () => {
  const texts = [];
  for (const a of [{ refused: 'notes.pdf' }, { needed: 9, free: 4 }, new Error('read failed')]) {
    const r = await choose('Choose archive', a);
    assert.deepEqual([r.installed, r.picking], [[], [true, false]]);
    texts.push(r.toasts.map(([text, kind]) => `${kind}: ${text}`).join());
  }
  assert.match(texts[0], /^error: notes\.pdf is neither/);
  assert.match(texts[1], /^error: does not fit: needs 9 B, 4 B free/);
  assert.equal(texts[2], 'error: read failed');
});
