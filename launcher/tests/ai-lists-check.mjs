// AI Lists: the order of the answers (launcher/ui/js/pages/ai-lists-model.js), no browser needed:
//   node launcher/tests/ai-lists-check.mjs
import assert from 'node:assert/strict';
import { listsModel, shouldRead, layerFor, tickRow, tickAll, paintRows, dirty, profileOf, withProfile, profileShown } from '../ui/js/pages/ai-lists-model.js';

const lists = (map, weight = 1) => ({
  groups: [{ name: map, depot: false, vehicles: [{ file: `Vehicles\\${map}.bus`, weight }], typgroups: [], random: true, modified: false }],
  lines: [],
});

/** A page with a `call` whose answers are held until the test lets them go. */
function page(answers) {
  const state = { map: '', date: 'd', busy: false, groups: [], saved: [], rules: [], savedRules: [], loaded: null, data: null, error: null };
  const held = [];
  const toasts = [];
  const model = listsModel({
    call: (cmd, args) => new Promise((resolve, reject) => held.push({ cmd, args, resolve: () => resolve(answers(cmd, args)), reject })),
    get: () => state,
    up: (p) => Object.assign(state, p),
    toast: (text, kind) => toasts.push([text, kind]),
    t: (x) => x,
  });
  const tick = () => new Promise((r) => setTimeout(r, 0));
  return { state, held, toasts, model, tick };
}

// 1. Edits made while a save is pending are refused, so the answer cannot replace them.
{
  const p = page((cmd, a) => (cmd === 'ai_lists' ? lists(a.map) : { groups: 1, rules: 0 }));
  const first = p.model.read('A', 'd');
  p.held.shift().resolve();
  await first;
  assert.equal(p.state.loaded, 'A|d');
  p.model.change({ groups: [{ ...p.state.groups[0], vehicles: [{ file: 'x', weight: 1 }] }] });
  const sending = p.model.save();
  await p.tick();
  assert.equal(p.state.busy, true);
  assert.equal(p.model.change({ groups: [] }), false, 'an edit during the save is refused');
  assert.equal(p.state.groups.length, 1);
  p.held.shift().resolve(); // the save
  await p.tick();
  p.held.shift().resolve(); // the read after it
  await sending;
  assert.equal(p.state.busy, false);
  assert.equal(p.model.change({ groups: [] }), true, 'edits are open again');
  assert.deepEqual(p.toasts.map((x) => x[1]), ['ok']);
}

// 2. A second save or reset while one is under way does nothing.
{
  const p = page(() => ({ groups: 0, rules: 0 }));
  const first = p.model.save();
  await p.tick();
  await p.model.reset();
  assert.equal(p.held.length, 1, 'only the first request was sent');
  p.held.shift().resolve();
  await p.tick();
  p.held.shift()?.resolve();
  await first.catch(() => {});
}

// 3. Of two reads, the latest wins whatever the order they come back in.
{
  const p = page((cmd, a) => lists(a.map));
  const a = p.model.read('A', 'd');
  const b = p.model.read('B', 'd');
  p.held[1].resolve(); // B first
  await b;
  p.held[0].resolve(); // A late
  await a;
  assert.equal(p.state.map, 'B');
  assert.equal(p.state.loaded, 'B|d');
  assert.equal(p.state.groups[0].name, 'B', 'the lists are those of the map shown');
}

// 4. A late failure of an old read does not show as the new map's error.
{
  const p = page((cmd, a) => lists(a.map));
  const a = p.model.read('A', 'd');
  const b = p.model.read('B', 'd');
  p.held[1].resolve();
  await b;
  p.held[0].reject(new Error('A broke'));
  await a;
  assert.equal(p.state.error, null);
  assert.equal(p.state.loaded, 'B|d');
}

// 5. The first read fails, nothing newer: the error shows and the map counts as read (no retry loop).
{
  const p = page(() => ({}));
  const a = p.model.read('A', 'd');
  p.held[0].reject(new Error('no map'));
  await a;
  assert.equal(p.state.error, 'no map');
  assert.equal(p.state.loaded, 'A|d');
  assert.equal(p.state.loading, null);
}

// 6. Unsaved edits are not replaced when the date changes: no automatic re-read while there are any.
{
  const p = page((cmd, a) => lists(a.map));
  const first = p.model.read('A', 'd1');
  p.held.shift().resolve();
  await first;
  assert.equal(shouldRead(p.state, 'A', 'd1'), false, 'already read');
  assert.equal(shouldRead(p.state, 'A', 'd2'), true, 'a new date is read while nothing is changed');
  p.model.change({ groups: [{ ...p.state.groups[0], vehicles: [{ file: 'x', weight: 5 }] }] });
  assert.equal(shouldRead(p.state, 'A', 'd2'), false, 'not over unsaved edits');
  p.model.change({ groups: p.state.saved }); // discarded
  assert.equal(shouldRead(p.state, 'A', 'd2'), true, 'read again once they are gone');
  p.state.busy = true;
  assert.equal(shouldRead(p.state, 'A', 'd2'), false, 'not while a save is under way');
}

// 7. A scenario's lists (#3523): the date changing on the Drive page reads the lists again, for the
// new date and the map's layer (the scenario may not run then); the same date keeps the scenario.
{
  const p = page((cmd, a) => lists(a.map));
  const first = p.model.read('A', 'd1', 'S1');
  assert.deepEqual(p.held[0].args, { map: 'A', date: 'd1', layer: 'S1' });
  p.held.shift().resolve();
  await first;
  p.state.date = 'd1';
  assert.equal(p.state.loaded, 'A|d1|S1');
  assert.equal(layerFor(p.state, 'A', 'd1'), 'S1', 'the scenario stays on the same date');
  assert.equal(shouldRead(p.state, 'A', 'd1', 'S1'), false, 'already read');
  assert.equal(layerFor(p.state, 'A', 'd2'), '', 'another date: the map');
  assert.equal(shouldRead(p.state, 'A', 'd2', layerFor(p.state, 'A', 'd2')), true, 'a new date is read');
  const second = p.model.read('A', 'd2', '');
  assert.deepEqual(p.held[0].args, { map: 'A', date: 'd2', layer: '' });
  p.held.shift().resolve();
  await second;
  assert.equal(p.state.loaded, 'A|d2');
  assert.equal(p.state.layer, '');
  assert.equal(layerFor(p.state, 'B', 'd1'), '', 'another map: the map');
}

// Depot buses ticked and given one paint (#4020): one type of one depot at a time.
{
  let t = tickRow(null, 'd:a', 0, 2);
  assert.deepEqual(t, { group: 'd:a', type: 0, rows: [2] });
  t = tickRow(t, 'd:a', 0, 0);
  assert.deepEqual(t.rows, [0, 2], 'a second bus of the type joins, in order');
  assert.deepEqual(tickRow(t, 'd:a', 1, 4), { group: 'd:a', type: 1, rows: [4] }, 'another type starts anew');
  assert.deepEqual(tickRow(t, 'd:b', 0, 1), { group: 'd:b', type: 0, rows: [1] }, 'another depot starts anew');
  t = tickRow(tickRow(t, 'd:a', 0, 0), 'd:a', 0, 2);
  assert.equal(t, null, 'the last one unticked leaves none');
  const all = tickAll(null, 'd:a', 0, 3);
  assert.deepEqual(all.rows, [0, 1, 2]);
  assert.equal(tickAll(all, 'd:a', 0, 3), null, 'Select all again: none');
  assert.deepEqual(tickAll(tickRow(null, 'd:a', 0, 1), 'd:a', 0, 3).rows, [0, 1, 2], 'some ticked: all of them');
  assert.equal(tickAll(null, 'd:a', 0, 0), null, 'a type without buses');
  const entries = [{ paint: 'A' }, { paint: 'B' }, { paint: '' }];
  paintRows(entries, [0, 2, 9], 'New');
  assert.deepEqual(entries.map((e) => e.paint), ['New', 'B', 'New'], 'only the ticked buses, a row gone is skipped');
  paintRows(entries, [0], '');
  assert.equal(entries[0].paint, '', 'its own paint again');
}

// Profiles (#4257): what differs from the map is kept, and comes back over the map's own groups.
{
  const cars = (name, weight) => ({ depot: false, name, vehicles: [{ file: 'a.ovh', weight }] });
  const rules = [{ line: '5', mode: 'only', factor: 1, types: ['b.bus'] }];
  const a = { data: { defaults: [cars('Cars', 1), cars('Taxis', 1)] }, groups: [cars('Cars', 7), cars('Taxis', 1)], rules, saved: [], savedRules: [] };
  const winter = profileOf(a);
  assert.deepEqual(winter, { groups: [cars('Cars', 7)], rules }, 'only the group changed');
  const profiles = { winter, map: { groups: [], rules: [] } };
  assert.equal(profileShown(a, profiles), 'winter');
  const own = { ...a, ...withProfile(a, profiles.map) };
  assert.deepEqual(own.groups, a.data.defaults, "the map's own lists");
  assert.equal(profileShown(own, profiles), 'map');
  assert.equal(dirty(own), true, 'a profile chosen is a change to be saved');
  own.groups[1].vehicles[0].weight = 3;
  assert.equal(a.data.defaults[1].vehicles[0].weight, 1, "the map's own are not edited");
  assert.equal(profileShown(own, profiles), null, 'changed since: no profile');
  // (as the launcher's core sends a profile back: numbers of 32 bits, null for what is not set)
  const typed = { ...a, groups: [{ depot: true, name: 'Cars', typgroups: [{ file: 'b.bus', entries: [] }] }, cars('Taxis', 1)], rules: [{ line: '5', mode: 'prefer', factor: 0.8, types: ['b.bus'] }] };
  typed.data = { defaults: [{ depot: true, name: 'Cars', typgroups: [] }, cars('Taxis', 1)] };
  const kept = profileOf(typed);
  kept.groups[0].typgroups[0].hof = null;
  kept.rules[0].factor = Math.fround(0.8);
  assert.equal(profileShown(typed, { kept }), 'kept', 'kept a moment ago');
  kept.rules[0].factor = Math.fround(0.75);
  assert.equal(profileShown(typed, { kept }), null, 'another share is another profile');
  const other = { ...a, data: { defaults: [cars('taxis', 2)] } };
  assert.deepEqual(withProfile(other, winter), { groups: [cars('taxis', 2)], rules }, 'a group this date does not have is left out');
}

console.log('ai-lists-check: ok');
