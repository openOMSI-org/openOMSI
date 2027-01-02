import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import test from 'node:test';
import vm from 'node:vm';

// Read as apple/Shared/Model/SharedScript.swift reads it: one script, no imports, no exports.
const swift = readFileSync(new URL('../../apple/Shared/Model/SharedScript.swift', import.meta.url), 'utf8');
const filesOf = (group) => swift.match(new RegExp(`static let ${group} = \\[([^\\]]+)\\]`))[1].match(/"([^"]+)"/g).map((name) => name.slice(1, -1));
const pathOf = (name) => (existsSync(new URL(`../ui/js/pages/${name}.js`, import.meta.url)) ? `ui/js/pages/${name}.js` : `ui/js/${name}.js`);
const load = (group) => {
  const context = vm.createContext({ t: (text) => text });
  vm.runInContext(filesOf(group).map((name) => readFileSync(new URL(`../${pathOf(name)}`, import.meta.url), 'utf8')).join('\n').replace(/^import .*$/gm, '').replace(/^export /gm, ''), context);
  return (code) => vm.runInContext(code, context);
};
const project = readFileSync(new URL('../../apple/project.yml', import.meta.url), 'utf8');
const native = load('settings')('nativeSettings');
const ADVANCED = { settings_view: 'advanced' };
const plain = (value) => JSON.parse(JSON.stringify(value));

const ios = { platform: 'ios', store: true, languages: [{ code: 'fr', name: 'Français' }] };
const mac = { platform: 'macos', store: false, languages: [{ code: 'fr', name: 'Français' }] };
const page = (settings, env, view = {}) => plain(native.page(settings, env, view));
const everything = (given, env, settings = { ...given, ...ADVANCED }) => page(settings, env).tabs.flatMap((tab) => {
  const first = page(settings, env, { tab: tab.id });
  return first.groups.flatMap((group) => page(settings, env, { tab: tab.id, group: group.id }).rows);
});

test('both apps carry the files', () => {
  for (const name of ['settings', 'controllers', 'network'].flatMap(filesOf)) assert.equal(project.split(`../launcher/${pathOf(name)}`).length, 3, name);
});

test('every row of every tab can be drawn', () => {
  for (const env of [ios, mac]) {
    for (const settings of [{}, { graphics: 'enhanced', ray_tracing: true, voice_enabled: true, realistic_damage: true, head_tracking: true, triple_screen: true }]) {
      const rows = everything(settings, env);
      assert.ok(rows.length > 150);
      for (const row of rows) {
        assert.ok(row.label, row.id);
        if (row.type === 'select') assert.ok(row.options.every((pair) => pair.every((x) => typeof x === 'string')), row.id);
        if (row.type === 'slider') assert.ok(Number.isFinite(row.number) && native.format(row.index, row.number), row.id);
      }
    }
  }
});

test('a phone and a store build leave out what they cannot have', () => {
  const keys = (env) => everything({ triple_screen: true, head_tracking: true }, env).map((row) => row.key);
  for (const key of ['fullscreen', 'vsync', 'mouse_sens', 'mouse_keep_cursor', 'triple_screen', 'head_tracking', 'pedal_brake', 'update_check', 'vr', 'graphics_api']) assert.ok(!keys(ios).includes(key), key);
  for (const key of ['touch_pedal_length', 'touch_steer_calm', 'pax_ask_early', 'volume', 'reset', 'support']) assert.ok(keys(ios).includes(key), key);
  for (const key of ['fullscreen', 'fullscreen_resolution', 'mouse_sens', 'mouse_keep_cursor', 'triple_screen', 'update_check']) assert.ok(keys(mac).includes(key), key);
  for (const key of ['touch_pedal_length', 'launcher_size', 'graphics_api', 'update_auto']) assert.ok(!keys(mac).includes(key), key);
  assert.ok(!page({}, ios).tabs.some((tab) => tab.id === 'ailists'));
  const rates = page({ max_fps: 0 }, ios, { keys: ['max_fps'] }).rows[0].options.map(([value]) => value);
  assert.deepEqual(rates, ['0', '30', '45', '60', '120']);
});

test('Swift draws every custom row it is given', () => {
  const source = readFileSync(new URL('../../apple/Shared/Pages/SettingsPage.swift', import.meta.url), 'utf8');
  const custom = source.slice(source.indexOf('private var custom: some View')).split('default: EmptyView()')[0];
  const drawn = [...custom.matchAll(/case "(\w+)"/g)].map((m) => m[1]);
  for (const env of [ios, mac]) for (const row of everything({}, env)) if (row.type === 'custom') assert.ok(drawn.includes(row.key), row.key);
});

test('a change is kept as the web page keeps it', () => {
  const row = (key, settings = {}) => page(settings, mac, { keys: [key] }).rows[0];
  const change = (key, settings, value) => plain(native.change(row(key, settings).index, settings, value));
  assert.deepEqual(change('msaa', { msaa: 2 }, '4'), { msaa: 4 });
  assert.deepEqual(change('time_speed', { time_speed: '1' }, '4'), { time_speed: '4' });
  assert.deepEqual(change('wheel_lock', {}, 30), { wheel_lock: 1 });
  assert.deepEqual(change('triple_distance_mm', { triple_screen: true }, 700), { triple_distance_mm: 700, triple_fov_deg: 0 });
  assert.equal(change('Reset the seat position', { seat_x: 1 }).seat_x, 0);
});

test('search and favourites', () => {
  assert.ok(page({}, mac, { query: 'tyre dust' }).rows.some((row) => row.key === 'tyre_dust'));
  assert.equal(page({}, mac, { query: 'no such setting' }).rows.length, 0);
  const kept = native.star('', 'sound:doppler');
  assert.ok(page({}, ios, { tab: 'favourites', favourites: kept }).rows.some((row) => row.key === 'doppler'));
  assert.ok(!page({}, ios, { tab: 'favourites', favourites: native.star(kept, 'sound:doppler') }).rows.some((row) => row.key === 'doppler'));
});

test('the simple Graphics page, and every level in the advanced view', () => {
  const step = (name, settings) => ({ name, settings });
  const levels = [
    { id: 'shadows', label: 'Sun shadows', help: 'How sharp', also: {}, steps: [step('Off', { shadows: false }), step('High', { shadows: true, shadow_size: 4096 })] },
    { id: 'scenery', label: 'Scenery detail', help: 'How many', also: { max_obj_dist: ['900'] }, steps: [step('Medium', { max_obj_dist: 'auto' }), step('Very high', { max_obj_dist: '1500' })] },
  ];
  const short = (settings, env = mac, view = {}) => page(settings, env, { tab: 'graphics', levels, ...view });
  const all = (settings) => page({ ...settings, ...ADVANCED }, mac, { tab: 'graphics', group: 'levels', levels });
  const level = (settings, id) => all(settings).rows.find((row) => row.id === `graphics:level:${id}`);
  const high = { graphics: 'enhanced', shadows: true, shadow_size: 4096, max_obj_dist: '900' };
  const { rows, simple } = short(high);
  assert.ok(simple && rows.length > 8 && rows.length <= 16, String(rows.length));
  assert.deepEqual(rows.filter((row) => row.steps).map((row) => row.id), ['graphics:level:shadows']);
  assert.deepEqual(all(high).rows.map((row) => row.id), ['graphics:level:shadows', 'graphics:level:scenery']);
  assert.ok(all(high).groups.some((group) => group.id === 'levels') && !page(ADVANCED, mac, { tab: 'graphics' }).groups.some((group) => group.id === 'levels'));
  assert.equal(new Set(rows.map((row) => row.id)).size, rows.length, 'an id twice');
  assert.deepEqual(rows.filter((row) => row.type === 'section').map((row) => row.label), ['Quality and presets', 'Screen and output', 'Scene detail']);
  for (const row of rows.filter((row) => row.control && !row.steps)) assert.equal(page(high, mac, { keys: [row.key] }).rows[0]?.index ?? row.index, row.index, row.id);
  assert.deepEqual([level(high, 'shadows').type, level(high, 'shadows').value, level(high, 'scenery').value], ['select', 'High', 'Medium']);
  assert.deepEqual(level(high, 'shadows').options, [['Off', 'Off'], ['High', 'High']]);
  assert.deepEqual(level(high, 'shadows').steps, levels[0].steps);
  const own = level({ ...high, shadow_size: 512 }, 'shadows');
  assert.deepEqual([own.value, own.options.at(-1)], ['', ['', 'Custom']]);
  assert.ok(level({ ...high, max_obj_dist: '1500' }, 'scenery').warn && !level(high, 'scenery').warn);
  assert.ok(!short(high, ios).rows.some((row) => row.key === 'vsync' || row.key === 'fullscreen'));
  assert.ok(!short({ ...high, ...ADVANCED }).simple && !short(high, mac, { query: 'shadow' }).simple);
});

test('the simple view has the essentials under their headings, and the search has everything', () => {
  for (const tab of ['driving', 'camera', 'sound', 'gameplay', 'general']) {
    const { rows, simple } = page({}, mac, { tab });
    const all = everything({}, mac).filter((row) => row.control && row.id.startsWith(tab + ':'));
    const kept = rows.filter((row) => row.control);
    assert.ok(simple && kept.length > 3 && kept.length <= 20 && kept.length < all.length, `${tab}: ${kept.length} of ${all.length}`);
    assert.equal(new Set(rows.map((row) => row.id)).size, rows.length, 'an id twice');
    assert.ok(rows.every((row, i) => row.type !== 'section' || rows[i + 1]?.control), `${tab}: a heading without rows`);
  }
  const find = (query, settings = {}) => page(settings, mac, { query }).rows;
  assert.equal(find('tyre dust').find((row) => row.key === 'tyre_dust').advanced, true);
  assert.equal(find('exact fare').find((row) => row.key === 'exact_fare').advanced, false);
  assert.equal(find('anti-aliasing').find((row) => row.key === 'msaa').advanced, true);
  assert.ok(find('tyre dust', ADVANCED).every((row) => !row.advanced));
});

test('the simple view counts the advanced settings that were changed', () => {
  const defaults = { doppler: true, vol_traction: 1, volume: 1 };
  const changed = (settings, view = {}) => page({ ...defaults, ...settings }, mac, { tab: 'sound', defaults, ...view }).changed;
  assert.equal(changed({}), 0);
  assert.equal(changed({ vol_traction: '1' }), 0);
  assert.equal(changed({ doppler: false, vol_traction: 0.5 }), 2);
  assert.equal(changed({ volume: 0.5 }), 0, 'volume is on the page itself');
  assert.equal(changed({ doppler: false, ...ADVANCED }), 0);
  assert.equal(changed({ doppler: false }, { defaults: undefined }), 0);
});

test('names of changed settings', () => {
  assert.deepEqual(plain(native.name('msaa', 4)), { label: 'Anti-aliasing', value: '4x MSAA' });
  assert.deepEqual(plain(native.name('upscaler', 'metalfx')), { label: 'Upscaling', value: 'Apple MetalFX (experimental)' });
  assert.deepEqual(plain(native.name('mouse_steering', true)), { label: 'Steering with the mouse', value: 'On' });
  assert.deepEqual(plain(native.name('unknown_key', 3)), { label: 'unknown_key', value: '3' });
});

test('a controller is set up and its buttons given as on the web page', () => {
  const js = load('controllers');
  const done = plain(js(`
    const rest = [0, -1, -1, null, null, null, null, null];
    const at = [[-1, -1, -1, null, null, null, null, null], [0, 1, -1, null, null, null, null, null], [0, -1, 1, null, null, null, null, null], null];
    const d = wizardDone(newDevice('Wheel'), wizardResult(rest, at), true);
    assignButton(d, 2, 'horn');
    assignButton(d, 2, 'wave');
    setLatching(d, 2, true);
    d`));
  assert.deepEqual(done.axes.slice(0, 3).map(([f]) => f), [0, 1, 2]);
  assert.equal(done.ff_invert, true);
  assert.deepEqual([done.buttons[2], done.more, done.latching], [['horn', '0'], [[2, 'wave']], [2]]);
  assert.deepEqual(plain(js(`unbindButton(d, 2, 'horn')`)).buttons[2], ['wave', '0']);
  assert.ok(js('KNOWN.horn') && js('PAD_ACTION_GROUPS.length') > 3 && js('zoneOf(withZone("", "brake", 0.1), "brake")') === 0.1);
});

test('the lines of a map and the wheel to test work outside a page', () => {
  const run = load('network');
  const lines = [{ tours: [{ trips: [{ name: 'A', line: '1', terminus: '' }] }] }];
  const strands = run('strandsOf')({ ways: [['A']], pieces: [{ p: [0, 0, 100, 0], w: [0] }] }, lines);
  assert.equal(run('strandAt')(strands, 50, 12, 1), -1);
  assert.equal(run('strandAt')(strands, 50, 12, 1, 16), 0);
  assert.deepEqual(plain(run('shownLines')(lines).map((l) => l.name)), ['1']);
  assert.match(run('lineColor')(0).color, /^#[0-9a-f]{6}$/);
  const found = load('controllers')('wheelToTest')([{ name: 'Wheel', guid: 'AB', ff: true, gamepad: false }], [], {}, []);
  assert.deepEqual(plain(found), { name: 'Wheel', key: 'Wheel\0ab' });
});
