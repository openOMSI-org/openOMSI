// The whole network over the map: which lines run on which road, and the one under the pointer.
import assert from 'node:assert/strict';
import test from 'node:test';

globalThis.window = globalThis.window || {};
globalThis.requestAnimationFrame = globalThis.requestAnimationFrame || (() => 0);
const { strandsOf, strandAt, strandWidth, lineColor } = await import('../ui/js/network.js');

const line = (name, ...trips) => ({ name, tours: [{ trips: trips.map(([id, shows]) => ({ name: id, line: shows, terminus: '' })) }] });
const lines = [line('1', ['A', '1'], ['depot', '']), line('2', ['B', '2']), line('Works', ['W', ''])];
const net = {
  ways: [['A'], ['B'], ['depot'], ['W'], ['nobody']],
  pieces: [
    { p: [0, 0, 100, 0], w: [0, 1] },
    { p: [100, 50, 100, 0], w: [1] },
    { p: [0, 0, -50, 0], w: [2] },
    { p: [0, 90, 50, 90], w: [3] },
    { p: [0, 200, 50, 200], w: [4] },
  ],
};

test('a road carries each of its lines once, depot runs only of a line with nothing else', () => {
  assert.deepEqual(strandsOf(net, lines).map((s) => s.on), [[0, 1], [1], [2]]);
});

test('lines that share a road lie side by side, the first on the same side whichever way it was drawn', () => {
  const back = { ways: net.ways, pieces: [{ p: [100, 0, 0, 0], w: [0, 1] }] };
  for (const n of [net, back]) {
    const strands = strandsOf(n, lines);
    const beside = strandWidth(2) / 2;
    assert.equal(strandAt(strands, 40, beside, 1), 0);
    assert.equal(strandAt(strands, 40, -beside, 1), 1);
    assert.equal(strandAt(strands, 40, -30, 1), -1);
  }
});

test('pieces of one road become one stretch, which keeps its sides on the way back', () => {
  const pieces = [[0, 0, 100, 0], [200, 0, 100, 0], [230, 0, 330, 0]].map((p) => ({ p, w: [0, 1] }));
  assert.deepEqual(strandsOf({ ways: net.ways, pieces }, lines).map((s) => s.p), [[330, 0, 230, 0, 200, 0, 100, 0, 100, 0, 0, 0]]);
  const loop = [[0, 0, 100, 0], [100, 0, 100, 15], [100, 15, 0, 15]].map((p) => ({ p, w: [0, 1] }));
  const strands = strandsOf({ ways: net.ways, pieces: loop }, lines);
  for (const y of [0, 15]) assert.equal(strandAt(strands, 40, y + strandWidth(2) / 2, 1), 0);
});

test('neighbouring lines have colours of their own', () => {
  assert.equal(new Set(Array.from({ length: 24 }, (_, i) => lineColor(i).color)).size, 24);
});
