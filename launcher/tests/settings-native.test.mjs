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
const plain = (value) => JSON.parse(JSON.stringify(value));

const ios = { platform: 'ios', store: true, languages: [{ code: 'fr', name: 'Français' }] };
const mac = { platform: 'macos', store: false, languages: [{ code: 'fr', name: 'Français' }] };
const page = (settings, env, view = {}) => plain(native.page(settings, env, view));
const everything = (settings, env) => page(settings, env).tabs.flatMap((tab) => {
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

test('the anti-aliasing is one row for the MSAA, FXAA and TAA', () => {
  const see = (settings, env = mac) => {
    const rows = page({ upscaler: 'default', graphics: 'enhanced', msaa: 1, post_aa: 'fxaa', ...settings }, env, { keys: ['msaa', 'post_aa', 'render_scale'] }).rows;
    const [aa] = rows;
    return [rows.map((row) => row.key).join(' '), aa.value, aa.options.map(([value]) => value).join(' ')];
  };
  const all = 'off fxaa 2 4 8 taa', plainOnes = 'off fxaa 2 4 8';
  assert.deepEqual(see({}), ['msaa render_scale', 'fxaa', all]);
  assert.deepEqual(see({ post_aa: 'off' }), ['msaa render_scale', 'off', all]);
  // (FXAA smooths only where MSAA is off)
  assert.deepEqual(see({ msaa: 4 }), ['msaa render_scale', '4', all]);
  assert.deepEqual(see({ msaa: 4, post_aa: 'taa' }), ['msaa', 'taa', all]);
  for (const other of [{ graphics: 'vanilla' }, { graphics: 'vanilla_plus' }, { triple_screen: true }, { upscaler: 'fsr1' }]) {
    assert.deepEqual(see({ post_aa: 'taa', ...other }), ['msaa render_scale', 'fxaa', plainOnes]);
    assert.deepEqual(see({ msaa: 4, post_aa: 'taa', ...other }), ['msaa render_scale', '4', plainOnes]);
  }
  // (OpenGL and DirectX 11 cannot run TAA; a Mac draws with Metal whatever the setting says)
  const windows = { ...mac, platform: 'windows' };
  for (const graphics_api of ['gl', 'angle']) {
    assert.deepEqual(see({ msaa: 2, post_aa: 'taa', graphics_api }, windows), ['msaa render_scale', '2', plainOnes]);
    assert.deepEqual(see({ msaa: 2, post_aa: 'taa', graphics_api }), ['msaa', 'taa', all]);
  }
  for (const graphics_api of ['auto', 'dx12', 'vulkan']) assert.deepEqual(see({ msaa: 2, post_aa: 'taa', graphics_api }, windows), ['msaa', 'taa', all]);
  assert.deepEqual(see({ post_aa: 'taa' }, ios), ['msaa render_scale', 'fxaa', plainOnes]);
  assert.deepEqual(see({ msaa: 4, upscaler: 'metalfx', temporal_upscalers: ['metalfx'] }), ['msaa', 'upscaler', 'upscaler']);
  const row = page({ graphics: 'enhanced' }, mac, { keys: ['msaa'] }).rows[0];
  const pick = (value) => plain(native.change(row.index, { msaa: 4, post_aa: 'fxaa' }, value));
  assert.deepEqual([pick('off'), pick('fxaa'), pick('8'), pick('taa')], [{ msaa: 1, post_aa: 'off' }, { msaa: 1, post_aa: 'fxaa' }, { msaa: 8, post_aa: 'fxaa' }, { post_aa: 'taa' }]);
  assert.deepEqual(plain(native.name('post_aa', 'taa')), { label: 'Anti-aliasing', value: 'TAA' });
  assert.deepEqual(plain(native.name('msaa', 1)), { label: 'Anti-aliasing', value: 'FXAA' });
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
  assert.deepEqual(change('msaa', { msaa: 2 }, '4'), { msaa: 4, post_aa: 'fxaa' });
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
