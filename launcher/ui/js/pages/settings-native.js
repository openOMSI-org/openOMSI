// The Settings page as data, for the Swift launcher of iPhone, iPad and Mac: the rows, groups and
// search of settings-navigation.js, so a setting added to the schema is there too. Swift reads
// this file, the schema, the layout and the values as one script, without their import and export
// words (apple/Shared/Model/SettingsSchema.swift): their top-level names must differ.

import { t } from '../i18n.js';
import { SETTINGS_TABS } from './settings-schema.js';
import { settingsGroups, settingToken, settingLabel, settingId, isSettingVisible, isSettingControl, readFavourites, fold, matchesSetting, simpleEntries, isAdvanced, advancedChanged, LEVELS, levelEntries, withLevels } from './settings-layout.js';
import { num, same, asStored, stepNow, isLevelHeavy } from './settings-values.js';

const WEB_ONLY = ['@launcher_layout', '@launcher_size', '@nvidia_dlss_install', 'graphics_api', 'update_auto'];
// (an iPhone or iPad has no wheel, no window, no head tracker and no second screen)
const NOT_ON_IOS_GROUPS = ['driving:mouse', 'camera:tracking', 'camera:triple'];
const NOT_ON_IOS = [
  'vsync', 'hud_style', 'tooltips', 'machine_translation', 'launcher_rest', 'audio_surround', 'alt_view', 'precision_zoom', 'zoom_*', 'flashlight_cursor',
  'wheel_lock', 'cab_wheel_rotation', 'pedal_*', 'arrows_switch_cams', 'arrow_look_stays', 'ctrl_background', 'Set up a wheel or pedals', 'Wheels with a saved direction*',
];
const FAVOURITES = '["graphics:resolution","graphics:max_fps","sound:volume","driving:wheel_range"]';

const named = (token, names) => names.some((name) => (name.endsWith('*') ? token.startsWith(name.slice(0, -1)) : name === token));
const nativeRows = SETTINGS_TABS.flatMap((tab) => settingsGroups(tab).flatMap((group) => group.rows.map((row) => ({ tab, group, row, id: settingId(tab, row) })))).map((entry, index) => ({ ...entry, index }));
const HEAVY_TEXT = 'Heavy: can cost many frames per second on most graphics cards';
const keyOf = (row, s) => (typeof row.key === 'function' ? row.key(s) : row.key);
const textOf = (text, s) => (typeof text === 'function' ? text(s) : text) || '';

function onSystem({ tab, group, row }, s, env) {
  const token = settingToken(row) || '';
  if (named(token, WEB_ONLY) || (env.store && token.startsWith('update_'))) return false;
  if (env.platform === 'ios' && (NOT_ON_IOS_GROUPS.includes(`${tab.id}:${group.id}`) || named(token, NOT_ON_IOS))) return false;
  return isSettingVisible(row, s, env.platform);
}

function optionsOf(row, s, env) {
  const options = typeof row.options === 'function' ? row.options(s, { languages: env.languages || [] }) : row.options;
  // (iOS shows at most 120 pictures a second, and only at a display's own steps)
  const kept = row.key === 'max_fps' && env.platform === 'ios' ? options.filter(([v]) => Number(v) <= 120) : options;
  return [...kept.map(([v, label]) => [v, row.raw ? label : t(label)]), ...((row.choices && env.choices?.[row.key]) || [])];
}

function describe(entry, s, env) {
  const { tab, group, row, id } = entry;
  const key = keyOf(row, s);
  const out = { index: entry.index ?? -1, id, type: row.type, key: key || row.id || '', label: t(settingLabel(row) || row.text || ''), help: t(textOf(row.help, s)), path: `${t(tab.label)} / ${t(group.label)}`, icon: row.icon || '', control: isSettingControl(row) };
  const cur = s[key];
  if (row.type === 'select') {
    out.options = optionsOf(row, s, env);
    const hit = out.options.find(([v]) => same(cur, v) || String(cur) === String(v));
    out.value = hit ? hit[0] : row.unknown ?? (cur == null ? '' : typeof cur === 'boolean' ? (cur ? '1' : '0') : String(cur));
    if (row.heavy?.(out.value, s)) out.warn = t(HEAVY_TEXT);
    out.choices = !!row.choices;
  } else if (row.type === 'toggle') {
    out.on = !!cur;
    if (row.heavy?.(out.on, s)) out.warn = t(HEAVY_TEXT);
  } else if (row.type === 'slider') {
    const v = num(row.get ? row.get(s) : cur);
    Object.assign(out, { number: isNaN(v) ? row.def : v, min: row.min, max: row.max, step: row.step });
  } else if (row.type === 'text') {
    Object.assign(out, { value: cur || '', placeholder: row.placeholder || '', check: row.check || '' });
  } else if (row.type === 'button') {
    if (row.controls != null) out.controls = row.controls;
  } else if (row.type === 'level') {
    // (drawn as a choice; each step brings the settings it stands for)
    const now = stepNow(row.steps, s, row.also);
    Object.assign(out, { type: 'select', steps: row.steps, value: now ? now.name : '', options: [...row.steps.map((step) => [step.name, t(step.name)]), ...(now ? [] : [['', t('Custom')]])] });
    if (isLevelHeavy(row, nativeRows.map((e) => e.row), s)) out.warn = t(HEAVY_TEXT);
  }
  return out;
}

/** What the page shows. `view`: `tab`, `group`, `query`, `favourites` (the kept JSON text), or
 * `keys` for these rows alone; `levels` is the answer of `graphics_levels`, `defaults` that of `settings_defaults`. */
function nativeSettingsPage(s, env, view) {
  const rows = nativeRows.filter((entry) => onSystem(entry, s, env));
  if (view.keys) return { tabs: [], groups: [], tab: '', group: '', rows: view.keys.flatMap((key) => rows.filter((e) => settingToken(e.row) === key).map((e) => describe(e, s, env))) };
  const favourites = readFavourites(view.favourites || FAVOURITES);
  const tabs = SETTINGS_TABS.filter((tab) => (tab.page ? !tab.when || tab.when(s, env.platform) : rows.some((e) => e.tab === tab)));
  const words = fold(view.query).split(/\s+/).filter(Boolean);
  const tab = tabs.find((x) => x.id === view.tab) || (view.tab === 'favourites' ? null : tabs[0]);
  const mine = rows.filter((e) => e.tab === tab);
  const groups = withLevels(tab, [...new Set(mine.filter((e) => isSettingControl(e.row)).map((e) => e.group))], view.levels);
  const group = groups.find((x) => x.id === view.group) || groups[0];
  const short = s.settings_view !== 'advanced';
  const simple = short && !words.length && !!tab && !tab.page;
  const shown = simple ? simpleEntries(tab, rows, view.levels || []) : words.length
    ? rows.filter((e) => isSettingControl(e.row) && matchesSetting(e, words, s, t))
    : group === LEVELS
      ? levelEntries(tab, view.levels)
    : tab
      ? mine.filter((e) => e.group === group && !(e.row.type === 'section' && e.row.title === group.label))
      : rows.filter((e) => isSettingControl(e.row) && favourites.has(e.id));
  return {
    tabs: tabs.map((x) => ({ id: x.id, label: t(x.label) })),
    groups: groups.map((x) => ({ id: x.id, label: t(x.label) })),
    tab: tab ? tab.id : 'favourites',
    group: group?.id || '',
    simple,
    changed: simple ? advancedChanged(tab, rows, s, view.defaults) : 0,
    favourites: rows.filter((e) => favourites.has(e.id)).map((e) => e.id),
    rows: shown.map((e) => ({ ...describe(e, s, env), advanced: short && isAdvanced(e) })),
  };
}

/** The settings a row's new value changes (a button has none). */
function nativeSettingsChange(index, s, v) {
  const { row } = nativeRows[index];
  const key = keyOf(row, s);
  if (row.type === 'button') return row.patch ? row.patch(s) : {};
  if (row.type === 'select') return { [key]: asStored(s[key], v) };
  if (row.type !== 'slider') return { [key]: v };
  return row.put ? row.put(v, s) : { [key]: row.store ? row.store(v) : v, ...(row.also || {}) };
}

const nativeSettingsFormat = (index, v) => String(nativeRows[index].row.format?.(v) ?? v);

/** A favourite added or taken away; the text to keep. */
function nativeSettingsStar(text, id) {
  const all = readFavourites(text || FAVOURITES);
  if (!all.delete(id)) all.add(id);
  return JSON.stringify([...all]);
}

/** A setting's name and, with a value, what the page calls it (the changes "Optimise" lists). */
function nativeSettingsName(key, value) {
  // (the mouse steering has no row: the game's own key switches it)
  const row = key === 'mouse_steering' ? { type: 'toggle', label: 'Steering with the mouse' } : nativeRows.find((e) => e.row.key === key)?.row;
  if (!row) return { label: key, value: value == null ? '' : String(value) };
  const all = { temporal_upscalers: ['dlss', 'fsr4', 'fsr3', 'metalfx'], frame_generation_choices: ['fsr3', 'metalfx'], upscaler: 'metalfx' };
  const text = value == null ? '' : typeof value === 'boolean' ? t(value ? 'On' : 'Off') : row.type === 'slider' ? row.format(num(value)) : row.type === 'select' ? optionsOf(row, all, {}).find(([v]) => same(value, v) || String(value) === String(v))?.[1] ?? String(value) : String(value);
  return { label: t(row.label), value: text };
}

export const nativeSettings = { page: nativeSettingsPage, change: nativeSettingsChange, format: nativeSettingsFormat, star: nativeSettingsStar, name: nativeSettingsName };
