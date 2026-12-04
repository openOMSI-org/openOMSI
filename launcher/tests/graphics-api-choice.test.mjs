import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import vm from 'node:vm';

test('Windows exposes a single DirectX 11 choice backed by ANGLE', async () => {
  const context = vm.createContext({});
  const source = await readFile(new URL('../ui/js/pages/settings-schema.js', import.meta.url), 'utf8');
  const schema = new vm.SourceTextModule(source, { context });
  await schema.link(() => new vm.SourceTextModule('export const t = (text) => text;', { context }));
  await schema.evaluate();
  const rows = schema.namespace.SETTINGS_TABS.flatMap((tab) => tab.cols.flatMap((col) => col.rows));
  const choices = (platform) => rows.filter((row) => row.key === 'graphics_api' && (!row.when || row.when({}, platform))).flatMap((row) => row.options);
  assert.deepEqual(Array.from(choices('windows'), ([key]) => key), ['auto', 'vulkan', 'dx12', 'gl', 'angle']);
  assert.equal(choices('windows').filter(([, label]) => /DirectX 11/.test(label)).length, 1);
  assert.equal(choices('linux').some(([key]) => key === 'angle' || key === 'dx11'), false);
  assert.equal(choices('android').some(([key]) => key === 'angle' || key === 'dx11'), false);
});
