import { same } from './settings-values.js';

const groups = {
  graphics: [
    ['display', 'Display', 'fullscreen fullscreen_resolution resolution vsync max_fps min_fps graphics_api sim_thread auto_lighten software_cursor colour_grade colour_saturation colour_contrast tone_mapping'],
    ['quality', 'Quality', 'graphics @preset msaa upscaler @nvidia_dlss_install upscale_quality fsr_quality fsr_sharpness dlss_sharpness render_scale anisotropy detail_textures ground_bump led_glow led_mips'],
    ['lighting', 'Lighting', 'ray_tracing shadow_size ssao shadows shadow_casters shadow_distance brightness night_brightness nightmap_glow shadow_blobs reflections road_glare traffic_headlights street_light light_shadows light_glow puddles'],
    ['weather', 'Weather & effects', 'clouds enhanced_sky sun_glow cloud_quality cloud_shadows rain_quality tyre_dust cold_breath driving_motion_blur* vehicle_smoke fireworks window_frost window_mist windshield_imperfections windy_trees moving_tree_shadows stars_twinkle detailed_trees fallen_leaves road_snow'],
    ['mirrors', 'Mirrors', 'mirror_*'],
    ['resources', 'World & memory', '#World_&_memory view_distance start_tiles force_minimum_loading max_obj_dist min_obj_size object_complexity video_memory texture_vram_saver texture_compression gpu_texture_compression @optimise'],
    ['profiles', 'Profiles', '#Profiles @profiles'],
  ],
  driving: [
    ['keyboard', 'Keyboard & mouse', '#Keyboard_&_mouse drive_keys steering_linear old_steering red_steer_spd blinker_cancel brake_hold key_pedal_speed auto_clutch auto_shift arrow_look_stays'],
    ['mouse', 'Mouse', 'mouse_*'],
    ['wheel', 'Wheel and pedals', '#Wheel_and_pedals wheel_* cab_wheel_rotation pedal_* momentary_gears arrows_switch_cams ctrl_background'],
    ['gamepad', 'Gamepad', '#Gamepad pad_*'],
    ['feedback', 'Force feedback', '#Force_feedback ff_*'],
    ['touch', 'Touch controls', '#Touch_controls touch_*'],
  ],
  camera: [
    ['view', "Driver's view", 'look_* right_stick_look hands_in_cab body_in_cab alt_view mirror_hud precision_zoom zoom_* flashlight_cursor'],
    ['seat', 'Seat position', '#Seat_position seat_*'],
    ['movement', 'A head at rest', '#A_head_at_rest head_idle* steer_look* head_movement driverview_smooth'],
    ['outside', 'Outside views', 'camera_collision driver driver_character'],
    ['tracking', 'Head tracking', '#Head_tracking #Rotation #Position head_tracking* tobii_edges'],
    ['triple', 'Two or three screens', '#Two_or_three_screens triple_*'],
    ['vr', 'Virtual reality', '#Virtual_reality vr*'],
  ],
  sound: [
    ['volume', 'Volume', 'volume vol_* doppler ambient pax_voices'],
    ['radio', 'Radio stations', 'milezero* radio_* @radio'],
    ['voice', 'Voice chat in multiplayer', '#Voice_chat_in_multiplayer voice_*'],
  ],
  gameplay: [
    ['passengers', 'Passengers', 'boarding standing_chance passenger_* character_models exact_fare pax_* auto_announce'],
    ['traffic', 'Traffic', '#Traffic ai_* parked_buses_drawn'],
    ['simulation', 'Simulation', 'maintenance autosave collision_* realistic_damage damage_* trip_prep_minutes use_real_* time_* metar_* get_up full_tank trip_summary'],
  ],
  general: [
    ['appearance', 'Interface', '@theme @launcher_layout @launcher_size language machine_translation launcher_rest ui_* tooltips'],
    ['hud', 'Information on screen', 'hud_style show_fps perf_overlay bench_log info_bar info_bar_detail hud_delay_box chat* name_tags photo_mode'],
    ['notes', 'Messages on the screen', 'notes*'],
    ['online', 'Online', 'discord_* disable_plugins ws_host_* remote_cockpit stream_overlay streamer_mode presence @crash_reports hardware_id @mod_sharing player_collisions lan_player_teleport'],
    ['navigator', 'Navigator', '#Navigator navigator nav_* @corner'],
    ['updates', 'Updates', 'update_* @version'],
    ['support', 'Support & reset', '#Reset #Support @reset @support developer_mode'],
  ],
};

/** The simple Graphics page, as the game's (`GRAPHICS` in essential.rs): settings by their key, and
 * levels (`graphics_levels`) by `level:<id>`. */
export const SIMPLE_GRAPHICS = [
  ['Quality and presets', '@preset graphics'],
  ['Screen and output', 'fullscreen fullscreen_resolution resolution vsync max_fps brightness'],
  ['Scene detail', 'upscaler @nvidia_dlss_install upscale_quality fsr_quality level:shadows view_distance'],
].map(([label, keys]) => ({ label, keys: keys.split(' ') }));

/** The topic of the advanced view that has every level. */
export const LEVELS = { id: 'levels', label: 'Scene detail' };

export const withLevels = (tab, groups, levels) => (tab?.id === 'graphics' && levels?.length ? [...groups.slice(0, 2), LEVELS, ...groups.slice(2)] : groups);

export const levelEntries = (tab, levels) => levels.map((level) => levelEntry(tab, LEVELS, level));

const levelEntry = (tab, group, level) => ({ tab, group, row: { type: 'level', ...level }, id: `${tab.id}:level:${level.id}`, key: `simple:level:${level.id}` });

/** The settings of the simple view on the other pages. The game has the same list (`ESSENTIAL` in essential.rs). */
const ESSENTIAL = 'drive_keys mouse_sens auto_clutch auto_shift wheel_range wheel_lock ff_enabled pad_type touch_door_mode touch_camera_mode seat_y seat_z look_sens head_movement steer_look hands_in_cab mirror_hud driver_character head_tracking head_tracking_source triple_screen triple_layout vr vr_scale volume vol_own_bus vol_ai vol_passengers vol_announce vol_radio ambient audio_headphones voice_enabled voice_mode voice_input_device boarding exact_fare pax_density ai_unsched_factor maintenance autosave collision_vehicles collision_objects realistic_damage use_real_time use_real_date metar_sync language units time_format colour_vision ui_scale info_bar navigator notes chat show_fps update_check developer_mode'.split(' ');
const ESSENTIAL_ROWS = ['Change the keys', 'Set up a wheel or pedals', 'Field of view', 'Reset the seat position', '@radio', '@theme', '@corner', '@crash_reports', '@version', '@reset', '@support'];
const SIMPLE_KEYS = new Set(SIMPLE_GRAPHICS.flatMap((block) => block.keys));
const SIMPLE_ROWS = new Set([...ESSENTIAL, ...ESSENTIAL_ROWS]);

export const isAdvanced = (entry) => !(entry.tab.id === 'graphics' ? SIMPLE_KEYS : SIMPLE_ROWS).has(settingToken(entry.row));

/** The entries of a tab in the simple view: one page, its groups as headings. */
export function simpleEntries(tab, rows, levels) {
  if (tab.id === 'graphics') return simpleGraphics(tab, rows, levels);
  const kept = rows.filter((entry) => entry.tab === tab && isSettingControl(entry.row) && !isAdvanced(entry));
  return kept.flatMap((entry, i) => entry.group === kept[i - 1]?.group ? [entry] : [{ ...entry, row: { type: 'section', title: entry.group.label }, id: 'section:' + entry.group.id, key: 'simple:' + entry.group.id }, entry]);
}

/** How many settings the simple view leaves out of a tab are not as they came. The graphics levels and presets say it themselves. */
export function advancedChanged(tab, rows, settings, defaults) {
  if (!defaults || tab.id === 'graphics') return 0;
  return rows.filter((entry) => entry.tab === tab && isAdvanced(entry) && defaults[entry.row.key] != null && !same(settings[entry.row.key] ?? defaults[entry.row.key], defaults[entry.row.key])).length;
}

/** The entries of the short page: the schema's own rows, and a row for each level. */
function simpleGraphics(tab, rows, levels) {
  return SIMPLE_GRAPHICS.flatMap(({ label, keys }) => {
    const group = { id: 'simple', label };
    const found = keys.flatMap((key) => {
      if (!key.startsWith('level:')) return rows.filter((entry) => entry.tab === tab && settingToken(entry.row) === key).map((entry) => ({ ...entry, key: 'simple:' + entry.key }));
      const level = levels.find((l) => 'level:' + l.id === key);
      return level ? [levelEntry(tab, group, level)] : [];
    });
    return found.length ? [{ tab, group, row: { type: 'section', title: label }, id: 'section:' + label, key: 'simple:' + label }, ...found] : [];
  });
}

const defaults = { graphics: 'quality', driving: 'keyboard', camera: 'view', sound: 'volume', gameplay: 'passengers', general: 'appearance' };
const customLabels = { profiles: 'Profiles', preset: 'Quality preset', optimise: 'Optimise for my PC', nvidia_dlss_install: 'NVIDIA DLSS runtime (optional)', theme: 'Launcher theme', launcher_layout: 'Launcher layout', launcher_size: 'Launcher size', corner: 'Corner', version: 'Updates', reset: 'Reset', support: 'Support', radio: 'Radio stations' };

export const settingToken = (row) => typeof row.key === 'string' ? row.key : row.id ? '@' + row.id : row.type === 'section' ? '#' + row.title.replaceAll(' ', '_') : row.label || row.text;
export const settingLabel = (row) => row.label || customLabels[row.id] || row.title || '';
export const settingId = (tab, row) => tab.id + ':' + settingToken(row);
export const isSettingVisible = (row, settings, platform, { onPhone = platform === 'android', inTauri = true } = {}) => {
  if (row.id === 'launcher_layout' && onPhone) return false;
  if (row.id === 'launcher_size' && !inTauri) return false;
  return !row.when || row.when(settings, platform);
};
export const isSettingControl = (row) => !['section', 'note'].includes(row.type);

export function settingsGroups(tab) {
  const definitions = groups[tab.id];
  if (!definitions) return tab.cols.map((col, i) => ({ id: String(i), label: col.title, rows: col.rows }));
  const rules = definitions.map(([id, label, keys]) => ({ id, label, keys: keys.split(' '), rows: [] }));
  for (const col of tab.cols) {
    let previous = rules.find((rule) => rule.label === col.title) || rules.find((rule) => rule.id === defaults[tab.id]) || rules[0];
    for (const row of col.rows) {
      const token = settingToken(row);
      let target = rules.find((rule) => rule.keys.some((key) => key.endsWith('*') ? token?.startsWith(key.slice(0, -1)) : token === key));
      if (!target && row.type === 'button') {
        if (row.controls === 1 || row.label === 'Reset wheel settings') target = rules.find((rule) => rule.id === 'wheel');
        if (row.label === 'Reset the seat position') target = rules.find((rule) => rule.id === 'seat');
        if (row.label === 'Reset head-tracking axes') target = rules.find((rule) => rule.id === 'tracking');
        if (row.label === 'Change the VR keys') target = rules.find((rule) => rule.id === 'vr');
      }
      target ||= row.type === 'note' || row.type === 'section' ? previous : rules.find((rule) => rule.id === defaults[tab.id]) || rules[0];
      target.rows.push(row);
      previous = target;
    }
  }
  return rules.filter((rule) => rule.rows.length);
}

export function readFavourites(text) {
  try { const value = JSON.parse(text); return new Set(Array.isArray(value) ? value.filter((id) => typeof id === 'string') : []); }
  catch { return new Set(); }
}

export const fold = (text) => String(text || '').normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();

export function matchesSetting(entry, words, settings, t) {
  const { row, tab, group } = entry;
  const help = typeof row.help === 'function' ? row.help(settings) : row.help;
  const texts = [settingLabel(row), help, tab.label, group.label];
  const text = fold([...texts, ...texts.filter(Boolean).map((text) => t(text)), typeof row.key === 'string' && row.key].join(' '));
  return words.every((word) => text.includes(word));
}
