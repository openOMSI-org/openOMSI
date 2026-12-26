import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import vm from 'node:vm';

async function launcher(settings, storage = new Map(), systemLight = false) {
  const patches = [];
  let persisted = { ...settings };
  const context = vm.createContext({
    document: { documentElement: { dataset: {} } },
    navigator: { userAgent: 'Windows' },
    localStorage: { getItem: (key) => storage.get(key) ?? null, setItem: (key, value) => storage.set(key, value) },
    matchMedia: () => ({ matches: systemLight }),
    requestAnimationFrame: () => {}, setTimeout: () => {}, setInterval: () => {},
    window: {
      addEventListener: () => {},
      __TAURI__: {
        event: { listen: async () => () => {} },
        core: { invoke: async (_, { cmd, args }) => {
          if (cmd === 'bootstrap') return { language: 'en', settings: { ...persisted }, config: {}, choice: {}, root: null };
          if (cmd === 'settings_get') return { ...persisted };
          if (cmd === 'settings_patch') {
            patches.push({ ...args.patch });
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
  const layout = await module(new URL('../ui/js/pages/settings-layout.js', import.meta.url));
  await layout.link((specifier, parent) => module(new URL(specifier, parent.identifier)));
  await layout.evaluate();
  const store = await module(new URL('../ui/js/store.js', import.meta.url));
  return {
    tabs: schema.namespace.SETTINGS_TABS, data: data.namespace, layout: layout.namespace, state: store.namespace.S, patches, storage,
    theme: () => context.document.documentElement.dataset.theme,
    persisted: () => ({ ...persisted }),
  };
}


const key = 'body_in_cab';
test("the driver's body has its switch in the driver's view group and is saved", async () => {
  const app = await launcher({ [key]: false });
  await app.data.boot();
  const camera = app.tabs.find((tab) => tab.id === 'camera');
  const view = app.layout.settingsGroups(camera).find((group) => group.id === 'view');
  const keys = view.rows.map((row) => row.key);
  assert.equal(view.rows.find((row) => row.key === key)?.type, 'toggle');
  assert.equal(keys.indexOf(key), keys.indexOf('hands_in_cab') + 1);
  for (const enabled of [true, false]) {
    assert.equal(await app.data.saveSettings({ [key]: enabled }), true);
    assert.equal(app.persisted()[key], enabled);
  }
});
