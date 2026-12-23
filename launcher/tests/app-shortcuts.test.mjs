import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';

const source = await readFile(new URL('../ui/js/pages/app-shortcuts.js', import.meta.url), 'utf8');
const { SHORTCUTS, choices, resolved, toText, withChord } = await import(`data:text/javascript;base64,${Buffer.from(source).toString('base64')}`);

test("the launcher lists the game's own shortcuts, all of them, in its order", async () => {
  const rust = await readFile(new URL('../../crates/omsi-input/src/shortcuts.rs', import.meta.url), 'utf8');
  const game = [...rust.matchAll(/^    Shortcut \{ id: "([^"]*)", label: "([^"]*)", default: "([^"]*)" \},$/gm)].map((m) => m.slice(1));
  assert.ok(game.some(([id]) => id === 'timetable') && game.some(([id]) => id === 'give_change_0050'));
  assert.deepEqual(SHORTCUTS, game);
});

test('the settings text is read and written as the game does', () => {
  assert.equal(toText(choices('')), '');
  assert.equal(toText(choices('timetable=Ctrl+T;pause=off;nonsense=Q;screenshot')), 'pause=off;timetable=Ctrl+T');
  assert.equal(toText(choices('pause=Q;pause=Ctrl+Q')), 'pause=Ctrl+Q');
  assert.equal(toText(choices('pause=what', () => false)), '');
});

test("a player's choice takes the chord of a default, which is left without a key", () => {
  const own = withChord(choices(''), 'give_change_0050', 'P');
  assert.equal(toText(own), 'give_change_0050=P');
  assert.equal(resolved(own).get('give_change_0050'), 'P');
  assert.equal(resolved(own).get('pause'), '');
  assert.equal(resolved(choices('')).get('pause'), 'P');
});

test('the key just pressed works, even where another choice had it', () => {
  const own = withChord(choices('pause=Ctrl+Q'), 'timetable', 'Ctrl+Q');
  assert.equal(toText(own), 'pause=off;timetable=Ctrl+Q');
  assert.equal(resolved(own).get('timetable'), 'Ctrl+Q');
  assert.equal(resolved(withChord(own, 'timetable', '')).get('timetable'), '');
});
