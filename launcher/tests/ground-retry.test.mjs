import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { retryGround } from '../ui/js/ground-retry.js';

const setup = () => {
  const waits = [];
  const G = { built: null, asking: null, failed: true };
  let drawn = 0;
  let shown = true;
  const fail = () => {
    G.failed = true;
    retryGround(G, () => shown, () => drawn++, (go, ms) => waits.push({ go, ms }));
  };
  return { G, waits, fail, drawn: () => drawn, leave: () => (shown = false) };
};

test('a map nobody touches is drawn again after its ground failed', () => {
  const t = setup();
  t.fail();
  assert.equal(t.waits[0].ms, 10000);
  assert.equal(t.drawn(), 0);
  t.waits[0].go();
  assert.equal(t.G.failed, false);
  assert.equal(t.drawn(), 1);
});

test('a helper that keeps failing is asked less and less often', () => {
  const t = setup();
  for (let i = 0; i < 6; i++) {
    t.fail();
    t.waits[i].go();
  }
  assert.deepEqual(t.waits.map((w) => w.ms), [10000, 20000, 40000, 80000, 120000, 120000]);
});

test('a map that was left is not asked for again', () => {
  const t = setup();
  t.fail();
  t.leave();
  t.waits[0].go();
  assert.equal(t.G.failed, true);
  assert.equal(t.drawn(), 0);
});

test('the map page uses it, and starts afresh once the ground has come', () => {
  const page = readFileSync(new URL('../ui/js/routemap.js', import.meta.url), 'utf8');
  assert.match(page, /retryGround\(G, \(\) => ground\.current === G && !!cv\.current, \(\) => latest\.current\(\)\)/);
  assert.match(page, /G\.built = ask;\s+G\.failures = 0;/);
});
