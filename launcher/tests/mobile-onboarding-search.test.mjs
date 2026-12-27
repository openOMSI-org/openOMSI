// Run the phone onboarding's Copy step with the bridge held, to check a stale folder search.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import vm from 'node:vm';

const source = await readFile(new URL('../ui/js/mobile/onboarding.js', import.meta.url), 'utf8');

async function copyStep(free_bytes) {
  const calls = [];
  const pending = [];
  const effects = [];
  let wake = null;
  const services = {
    html: (strings, ...values) => ({ strings, values }),
    useState: (initial) => [initial, () => {}],
    useRef: (current) => ({ current }),
    useEffect: (fn) => effects.push(fn),
    S: { config: {}, boot: { content_dir: '/storage/emulated/10/openOMSI', free_bytes } },
    set: (patch) => calls.push(['set', patch]),
    remember: () => {},
    t: (text) => text,
    bytes: String,
    call: (cmd, args) => {
      calls.push([cmd, args]);
      if (cmd === 'list_dir') return new Promise((resolve, reject) => pending.push({ resolve, reject }));
      return Promise.resolve({ saved: true, root: args?.root, config: {} });
    },
    loadContent: () => calls.push(['loadContent']),
  };
  const document = {
    hidden: false,
    addEventListener: (_, fn) => { wake = fn; },
    removeEventListener: () => {},
  };
  const context = vm.createContext({ console, document, setInterval: () => 1, clearInterval: () => {} });
  const module = new vm.SourceTextModule(source + '\nexport { Copy, ways };', { context });
  const imports = new Map();
  for (const match of source.matchAll(/import\s*\{([^}]+)\}\s*from\s*['"]([^'"]+)['"]/g)) {
    imports.set(match[2], match[1].split(',').map((name) => name.trim()));
  }
  await module.link((specifier) => {
    const names = imports.get(specifier);
    return new vm.SyntheticModule(names, function () {
      for (const name of names) this.setExport(name, services[name] ?? (() => null));
    }, { context });
  });
  await module.evaluate();
  let foundCount = 0;
  const page = module.namespace.Copy({ back: () => {}, later: () => {}, found: () => foundCount++ });
  const cleanup = effects[0]();
  return { calls, pending, cleanup, wake: () => wake(), found: () => foundCount, text: JSON.stringify(page), ways: module.namespace.ways };
}

const settle = () => new Promise((resolve) => setImmediate(resolve));

test('a search still running when the step is left saves nothing', async () => {
  const step = await copyStep();
  assert.equal(step.pending.length, 1);
  step.cleanup();
  step.pending[0].resolve();
  await settle();
  assert.deepEqual(step.calls.map((c) => c[0]), ['list_dir']);
  assert.equal(step.found(), 0);
});

test('a second search waits for the first one', async () => {
  const step = await copyStep();
  step.wake();
  assert.equal(step.pending.length, 1);
  step.pending[0].resolve();
  await settle();
  assert.deepEqual(step.calls.map((c) => c[0]), ['list_dir', 'bootstrap', 'config_save', 'set', 'loadContent']);
  assert.equal(step.found(), 1);
});

test('no folder yet: nothing is saved', async () => {
  const step = await copyStep();
  step.pending[0].reject(new Error('missing'));
  await settle();
  assert.deepEqual(step.calls.map((c) => c[0]), ['list_dir']);
});

test('the folder is looked for in the content folder', async () => {
  const step = await copyStep();
  step.pending[0].resolve();
  await settle();
  assert.equal(step.calls[0][1].path, '/storage/emulated/10/openOMSI/OMSI 2');
  assert.equal(step.calls[1][1].root, '/storage/emulated/10/openOMSI/OMSI 2');
});

test('the store build offers the Files app and Android/media, the APK a file manager', async () => {
  const { ways } = await copyStep();
  const store = ways('Android/data/org.openomsi.game/files', true);
  assert.deepEqual(Array.from(store, (w) => w.id), ['files', 'usb', 'steam', 'media']);
  assert.equal(store[3].steps[0][1].path, 'Android/media/org.openomsi.game');
  assert.deepEqual(Array.from(ways('openOMSI', false), (w) => w.id), ['usb', 'drive', 'steam']);
});

test('the size of the copy is told, and a lack of space before it starts', async () => {
  const short = /Not enough free space/;
  const small = await copyStep(3e9);
  assert.match(small.text, /The copy takes about/);
  assert.match(small.text, short);
  assert.doesNotMatch((await copyStep(20e9)).text, short);
  assert.doesNotMatch((await copyStep(undefined)).text, short, 'free space unknown');
});
