import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import vm from 'node:vm';

async function card(answer) {
  let state = null;
  let effect;
  const calls = [];
  const context = vm.createContext({
    html: (strings, ...values) => ({ strings, values }),
    useState: () => [state, (value) => { state = value; }],
    useEffect: (fn) => { effect = fn; },
    call: async (command) => {
      calls.push(command);
      if (answer instanceof Error) throw answer;
      return answer;
    },
    t: (text) => text,
  });
  const source = await readFile(new URL('../ui/js/pages/steam.js', import.meta.url), 'utf8');
  const module = new vm.SourceTextModule(source, { context });
  await module.link((specifier) => {
    const exports = specifier.includes('preact-htm')
      ? 'export const { html, useState, useEffect } = globalThis;'
      : specifier.endsWith('/api.js') ? 'export const { call } = globalThis; export const onPhone = false;'
      : specifier.endsWith('/i18n.js') ? 'export const { t } = globalThis; export const language = () => "en";'
      : specifier.endsWith('/ui.js') ? 'export const Button = "Button", Card = "Card", Field = "Field", Input = "Input", Notice = "Notice", Select = "Select", Spinner = "Spinner", Toggle = "Toggle";'
      : specifier.endsWith('/store.js') ? 'export const S = {}, set = () => {}, toast = () => {};'
      : 'export const loadContent = () => {};';
    return new vm.SourceTextModule(exports, { context });
  });
  await module.evaluate();
  assert.equal(module.namespace.SteamCard(), null);
  const cleanup = effect();
  await new Promise(setImmediate);
  const output = module.namespace.SteamCard();
  cleanup();
  return { output, calls };
}

test('suspended Steam card shows the reason without mounting account or download controls', async () => {
  const reason = 'Pending Valve authorization';
  const { output, calls } = await card({ available: false, disabled_reason: reason, account: 'saved user' });
  assert.ok(output.values.includes(reason));
  assert.ok(!output.values.some((value) => typeof value === 'function'));
  assert.deepEqual(calls, ['steam_status']);
});

test('unavailable or older API fails closed without offering authentication', async () => {
  for (const answer of [new Error('Status unavailable'), { login: 'idle', account: 'saved user' }]) {
    const { output, calls } = await card(answer);
    assert.ok(!output.values.some((value) => typeof value === 'function'));
    assert.deepEqual(calls, ['steam_status']);
  }
});

test('explicit availability mounts the retained download flow for reviewed reactivation', async () => {
  const { output, calls } = await card({ available: true });
  assert.equal(output.values.find((value) => typeof value === 'function')?.name, 'ActiveSteamCard');
  assert.deepEqual(calls, ['steam_status']);
});
