// Career: the page finds words for everything the rules (`crates/omsi-campaign`) say, and
// starts the shift the roster shows.
import assert from 'node:assert/strict';
import { readFile, readdir } from 'node:fs/promises';
import test from 'node:test';
import { SENTENCES, STEPS, GOALS, ENDINGS, ENTRIES, CHARACTERS } from '../ui/js/career-text.js';
import { words, speaker, dutyOf, weekBars, gradeOf, fitBuses, inspectionLeft, repairPrice, knownLines, closeRegulars, money } from '../ui/js/career-model.js';

const src = new URL('../../crates/omsi-campaign/src/', import.meta.url);
const files = (await readdir(src)).filter((f) => f !== 'tests.rs');
const rust = (await Promise.all(files.map((f) => readFile(new URL(f, src), 'utf8')))).join('\n');
const all = (re) => [...new Set([...rust.matchAll(re)].map((m) => m[1]))];

test('every sentence of the rules has words', () => {
  const said = all(/"((?:tutor|dispatcher|rival|workshop|staff|bank|contract|tender)\.\w+)"/g);
  assert.ok(said.length >= 12, said.join());
  const answers = all(/"(event\.\w+\.\w+)"/g);
  assert.ok(answers.length >= 18, answers.join());
  const wanted = [
    ...said,
    ...answers.flatMap((a) => [a, `${a}.reply`]),
    'event.trainee.refuse', 'event.trainee.refuse.reply', 'event.door.take.turned.reply', 'event.lost.leave.turned.reply',
    ...[2, 3, 4, 5, 6].map((n) => `chapter.${n}`),
    ...Object.keys(ENDINGS).map((e) => `ending.${e}`),
    ...['great', 'good', 'fair', 'poor'].flatMap((w) => [0, 1, 2].map((n) => `word.${w}.${n}`)),
    'word.missed',
    ...[0, 1, 2, 3, 4, 5].flatMap((k) => [0, 1, 2, 3].map((n) => `regular.${k}.${n}`)),
  ];
  assert.deepEqual(wanted.filter((k) => !SENTENCES[k]), []);
});

test('a company counts in its own currency', () => {
  assert.equal(money(10, 'en'), '€10');
  assert.equal(money(10, 'en', { currency: 'JPY', rate: 150 }), '¥1,500');
});

test('every key the page puts into words is known', () => {
  assert.deepEqual(all(/step\(\s*"(\w+)"/g).filter((k) => !STEPS[k]), []);
  assert.deepEqual(all(/\("(\w+)", \d+\.0\)/g).filter((k) => !GOALS[k]), []);
  assert.deepEqual(all(/book\(\s*"(\w+)"/g).filter((k) => !ENTRIES[k]), []);
  assert.deepEqual(all(/pay_for\("(\w+)"/g).filter((k) => !ENTRIES[k]), []);
  const characters = /CHARACTERS: \[&str; 6\] = \[([^\]]+)\]/.exec(rust)[1].match(/\w+/g);
  assert.deepEqual(characters.filter((k) => !CHARACTERS[k]), []);
});

test("a map's own event keeps its own words", () => {
  const t = (s, v) => s.replace(/\{(\w+)\}/g, (_, k) => v[k]);
  assert.equal(words({ who: 'Olga', text: 'Hello {line}' }, {}, t), 'Hello {line}');
  assert.equal(speaker({ who: 'Olga', text: 'Hello' }, { tutor: 'Hanna' }), 'Olga');
  assert.equal(speaker({ who: 'constructor', text: 'Hello' }, {}), 'constructor');
  assert.equal(words({ who: 'town', kind: 'contract.failed', vars: { line: '5', money: '-80' } }, {}, t, (n) => `${n} EUR`).includes('80 EUR'), true);
});

test('a shift starts with its own trip, a few minutes early and never the day before', () => {
  const shift = { map: 'm', line: '5', tour: 'id', number: '3', first: 4, start: 8 * 3600 };
  const { choice, extra } = dutyOf(shift, '1989-05-30');
  assert.deepEqual([choice.time, choice.start_trip, extra.tour, extra.trip], [475, ['5', 'id', 4], '3', '4']);
  assert.equal(dutyOf({ ...shift, start: 60 }, '1989-05-30').choice.time, 0);
  assert.deepEqual([extra.date, extra.time, extra.own_clock], ['1989-05-30', '07:55', true]);
  assert.equal(extra.departs, '08:00');
});

test('a break is gone on from the next trip, after midnight on the next day', () => {
  const shift = { map: 'm', line: '5', tour: 'id', number: '3', first: 4, start: 85800, leaves: [85800, 87000] };
  const { choice, extra } = dutyOf(shift, '1989-12-31', 1);
  assert.deepEqual([choice.date, choice.time, extra.time, extra.departs, extra.trip], ['1990-01-01', 5, '00:05', '00:10', '5']);
});

test('the weeks go from the oldest to the newest, a loss below zero', () => {
  const bars = weekBars([{ from: 'b', income: { a: 5 }, costs: { c: 15 } }, { from: 'a', income: { a: 20 }, costs: {} }]);
  assert.deepEqual(bars.map((b) => [b.from, b.net, b.part]), [['a', 20, 1], ['b', -10, -0.5]]);
  assert.equal(gradeOf(70, 70, 92), 'Right on track');
});

test('the office reads the same facts on every launcher', () => {
  const bus = { condition: 60.5, inspected: '1989-05-30', broken: false };
  assert.deepEqual([inspectionLeft(bus, '1989-06-09'), repairPrice(bus, 22), repairPrice({ condition: 100 }, 22)], [74, 880, 22]);
  const buses = [{ ...bus, broken: true }, { ...bus, condition: 24 }, bus];
  assert.deepEqual(['1989-08-22', '1989-08-23'].map((day) => fitBuses({ buses }, day)), [[bus], []]);
  const c = {
    lines: [{ map: 'maps\\M/global.cfg', line: 'X1' }],
    reputation: { taught: 39, 'maps/m/global.cfg|x1': 12, 'maps/m/global.cfg|7': 40 },
    regulars: { a: [{ name: 'A', friend: 0 }, { name: 'B', friend: 2 }], b: [{ name: 'C', friend: 5 }] },
  };
  assert.deepEqual(knownLines(c).map(([line, r]) => [line, r]), [['7', 40], ['X1', 12]]);
  assert.deepEqual(closeRegulars(c).map((r) => r.name), ['C', 'B']);
});
