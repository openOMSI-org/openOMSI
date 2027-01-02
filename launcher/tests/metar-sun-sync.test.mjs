import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import vm from 'node:vm';

test('METAR sun sync is an independent Simulation setting on every platform', async () => {
  const context = vm.createContext({});
  const load = async (path) => {
    const module = new vm.SourceTextModule(await readFile(new URL(path, import.meta.url), 'utf8'), { context });
    await module.link(() => new vm.SourceTextModule('export const t = (text) => text; export const same = Object.is;', { context }));
    await module.evaluate();
    return module.namespace;
  };
  const schema = await load('../ui/js/pages/settings-schema.js');
  const layout = await load('../ui/js/pages/settings-layout.js');
  const gameplay = schema.SETTINGS_TABS.find((tab) => tab.id === 'gameplay');
  const simulation = layout.settingsGroups(gameplay).find((group) => group.id === 'simulation');
  const row = simulation.rows.find((row) => row.key === 'metar_sun_sync');
  assert.equal(row.type, 'toggle');
  for (const platform of ['windows', 'linux', 'macos', 'android', 'ios']) {
    assert.equal(layout.isSettingVisible(row, { metar_sync: false }, platform), true);
  }
});
