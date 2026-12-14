import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import vm from 'node:vm';

async function launcher(settings) {
  let persisted = { ...settings };
  const context = vm.createContext({
    document: { documentElement: { dataset: {} } },
    navigator: { userAgent: 'Windows' },
    localStorage: { getItem: () => null, setItem: () => {} },
    matchMedia: () => ({ matches: false }),
    requestAnimationFrame: () => {}, setTimeout: () => {}, setInterval: () => {},
    window: {
      addEventListener: () => {},
      __TAURI__: {
        event: { listen: async () => () => {} },
        core: { invoke: async (_, { cmd, args }) => {
          if (cmd === 'bootstrap') return { language: 'en', settings: { ...persisted }, config: {}, choice: {}, root: null };
          if (cmd === 'settings_get') return { ...persisted };
          if (cmd === 'settings_patch') {
            Object.assign(persisted, args.patch);
            return { ...persisted };
          }
          if (cmd === 'poll') return { stamp: '', jobs: [], instances: [] };
          throw new Error(`Unexpected command: ${cmd}`);
        } },
      },
    },
  });
  const modules = new Map();
  async function module(url) {
    if (!modules.has(url.href)) {
      const source = url.pathname.endsWith('/vendor/preact-htm.js')
        ? 'export const useEffect = () => {}; export const useState = () => {};'
        : await readFile(url, 'utf8');
      modules.set(url.href, new vm.SourceTextModule(source, { context, identifier: url.href }));
    }
    return modules.get(url.href);
  }
  const data = await module(new URL('../ui/js/data.js', import.meta.url));
  await data.link((specifier, parent) => module(new URL(specifier, parent.identifier)));
  await data.evaluate();
  const schema = await module(new URL('../ui/js/pages/settings-schema.js', import.meta.url));
  await schema.link((specifier, parent) => module(new URL(specifier, parent.identifier)));
  await schema.evaluate();
  const store = await module(new URL('../ui/js/store.js', import.meta.url));
  return {
    tabs: schema.namespace.SETTINGS_TABS, data: data.namespace, state: store.namespace.S,
    persisted: () => ({ ...persisted }),
  };
}

test('mouse_hold is an editable launcher option and survives a save and restart', async () => {
  for (const legacy of [false, true]) {
    const app = await launcher({ mouse_hold: legacy, mouse_smooth: true });
    await app.data.boot();
    const rows = app.tabs.flatMap((tab) => (tab.cols || []).flatMap((col) => col.rows || []));
    assert.equal(rows.some((row) => row.key === 'mouse_hold'), true);
    assert.equal(rows.some((row) => row.key === 'mouse_smooth'), true);
    const flipped = !legacy;
    assert.equal(await app.data.saveSettings({ mouse_hold: flipped }), true);
    assert.equal(app.persisted().mouse_hold, flipped);
    assert.equal(app.state.settings.mouse_hold, flipped);

    const restarted = await launcher(app.persisted());
    await restarted.data.boot();
    assert.equal(restarted.state.settings.mouse_hold, flipped);
  }
});
