import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import { EVENTS, boardRows, busesAtHome, eventKey, noteRights, officeOpen, openDuties, orderOf, roleMay, roomMaps, weekdayOf } from '../ui/js/shared-company-model.js';

const shift = (tour, first, trips, start) => ({ map: 'maps/Town/global.cfg', line: '5', tour, first, trips, start });
const duty = (id, state, s, more = {}) => ({ id, state, date: '2027-01-04', member: 'a', shift: s, ...more });
const contract = { map: 'Maps\\town\\global.cfg', line: '5' };

test('a trip somebody has is not free, a missed one is', () => {
  const shifts = [shift('t1', 1, 2, 100), shift('t1', 3, 2, 300), shift('t2', 1, 2, 200)];
  const ids = (board) => boardRows(shifts, board, '2027-01-04', contract).map((r) => r.duty?.id || `${r.shift.tour}/${r.shift.first}`);
  assert.deepEqual(ids([]), ['t1/1', 't2/1', 't1/3']);
  assert.deepEqual(ids([duty('d', 'reserved', shift('t1', 2, 2, 150))]), ['d', 't2/1'], 'it shares a trip with both');
  assert.deepEqual(ids([duty('d', 'missed', shift('t1', 1, 2, 100))]), ['t1/1', 'd', 't2/1', 't1/3']);
  assert.deepEqual(ids([duty('d', 'done', shift('t1', 1, 4, 100), { trips: 2 })]), ['d', 't2/1', 't1/3'], 'ended half way');
  assert.deepEqual(ids([duty('d', 'done', shift('t1', 1, 4, 100), { trips: 2, driven: [2, 3] })]), ['t1/1', 'd', 't2/1'], 'the first two left out');
  assert.deepEqual(ids([duty('d', 'done', shift('t1', 1, 2, 100), { date: '2027-01-05' })]).length, 3, 'another day');
  assert.equal(ids([duty('d', 'done', { ...shift('t1', 1, 2, 100), line: '6' })]).length, 3, 'another line');
});

test('what is still to drive comes in its order', () => {
  const board = [duty('late', 'reserved', shift('t', 1, 1, 500)), duty('early', 'driving', shift('t', 1, 1, 100)), duty('over', 'done', shift('t', 1, 1, 50)), duty('other', 'reserved', shift('t', 1, 1, 1), { member: 'b' })];
  assert.deepEqual(openDuties(board, 'a').map((d) => d.id), ['early', 'late']);
});

test('a bus is taken when it is in order, at home and nobody\'s', () => {
  const bus = (id, more = {}) => ({ id, broken: false, condition: 90, inspected: '2027-01-01', ...more });
  const firm = { buses: [bus('home'), bus('out'), bus('hired'), bus('broken', { broken: true })], staff: [{ bus: 'hired' }] };
  const board = [duty('d', 'driving', shift('t', 1, 1, 1), { bus: 'out' }), duty('e', 'done', shift('t', 2, 1, 1), { bus: 'home' })];
  assert.deepEqual(busesAtHome(firm, board, '2027-01-04').map((b) => b.id), ['home']);
});

test('a room is offered on the maps the company drives on and the player has', () => {
  const company = { firm: { contracts: [contract] }, lines: [{ map: 'maps/Far/global.cfg' }] };
  const room = { map: 'MAPS/town/global.cfg', host: 'a', players: 2, opening: false };
  const maps = roomMaps(company, [room], ['maps/Town/global.cfg', 'maps/Other/global.cfg']);
  assert.deepEqual(maps, [{ file: 'maps/Town/global.cfg', room }]);
  assert.equal(roomMaps(company, [], ['maps/Far/global.cfg'])[0].room, undefined);
});

test('the office opens from Monday on', () => {
  assert.equal(weekdayOf('2027-01-04'), 0);
  assert.equal(weekdayOf('2027-01-03'), 6);
  assert.equal(officeOpen({ opened: '2027-01-04' }, '2027-01-10'), true);
  assert.equal(officeOpen({ opened: '2027-01-04' }, '2027-01-11'), false);
  assert.equal(officeOpen({ opened: '' }, '2027-01-04'), false);
});

test('every order of the office is one the rules know, with the fields they want', async () => {
  const rust = await readFile(new URL('../../crates/omsi-campaign/src/members.rs', import.meta.url), 'utf8');
  const acts = rust.slice(rust.indexOf('pub enum Act {'), rust.indexOf('impl Role {'));
  const office = {
    buy: { id: 'x', paint: 'p' }, sell: { id: 'x' }, service: { id: 'x', what: 'wash' }, hire: { id: 'x' }, dismiss: { id: 'x' }, assign: { id: 'x', contract: 'c', bus: 'b', hours: 'late' },
    care: { id: 'x', what: 'raise' }, sign: { id: 'x' }, give_up: { id: 'x' }, bid: { id: 'x', bid: 'low' }, sign_bus: { id: 'x', paint: 'p', plate: 'a', number: '1' }, borrow: { amount: 5 }, currency: { code: 'JPY' }, build: { id: 'x', what: 'place' },
  };
  for (const [op, args] of Object.entries(office)) {
    const { do: name, ...fields } = orderOf(op, args);
    const variant = name.replace(/(^|_)(\w)/g, (_, __, c) => c.toUpperCase());
    const wanted = new RegExp(`\\n    ${variant} \\{([^}]*)\\}`).exec(acts);
    assert.ok(wanted, op);
    assert.deepEqual(Object.keys(fields).sort(), [...wanted[1].matchAll(/(\w+):/g)].map((m) => m[1]).sort(), op);
  }
  assert.equal(orderOf('build', { what: 'depot', name: 'North' }).site, '');
});

test('nobody is shown a button their role cannot use', () => {
  assert.equal(roleMay('workshop', 'service'), true);
  assert.equal(roleMay('driver', 'service'), false);
  assert.equal(roleMay('dispatcher', 'plan'), true);
  assert.equal(roleMay('dispatcher', 'buy'), false);
  assert.equal(roleMay('director', 'buy'), true);
});

test('each thing the rules remember has its words, a newer one is left out', async () => {
  const source = (name) => readFile(new URL(`../../crates/omsi-campaign/src/${name}.rs`, import.meta.url), 'utf8');
  const [rules, results] = [await source('news'), await source('results')];
  const kinds = [...rules.slice(rules.indexOf('fn event_of'), rules.indexOf('fn remember')).matchAll(/\("([a-z_]+)", /g), ...results.matchAll(/what: "([a-z_]+)"/g)].map((m) => m[1]);
  assert.deepEqual([...new Set(kinds)].sort(), Object.keys(EVENTS).sort());
  assert.equal(eventKey('constructor'), null);
});

test('a planner deletes any message, a driver their own', () => {
  assert.deepEqual([['dispatcher', false], ['driver', true], ['driver', false], ['trainee', true]].map((a) => noteRights(...a)), [true, true, false, false]);
});
