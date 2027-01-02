import { html, useState, useEffect, useRef } from '../../vendor/preact-htm.js';
import { useStore, remembered, remember } from '../store.js';
import { t } from '../i18n.js';
import { Icon } from '../icons.js';
import { saveSettings } from '../data.js';
import { Button, Search, Segmented, useConfirm } from '../ui.js';
import { SETTINGS_TABS } from './settings-schema.js';
import { call, inTauri, onPhone } from '../api.js';
import { settingsGroups, simpleEntries, isAdvanced, advancedChanged, settingId, settingLabel, isSettingVisible, isSettingControl, readFavourites, fold, matchesSetting, LEVELS, levelEntries, withLevels } from './settings-layout.js';
import { AiListsPage } from './ai-lists.js';
import { SmartPage } from './smart.js';
import { AutoSetupBlock } from './auto-setup.js';

const icons = { graphics: 'sliders', driving: 'gamepad', camera: 'user', sound: 'play', gameplay: 'bus', general: 'sliders', ailists: 'traffic', smart: 'bolt' };
// (not in the schema: the Swift app reads that one too and has no such page)
const smart = { id: 'smart', label: 'Artificial intelligence', page: 'smart', cols: [], when: (s, p) => p !== 'ios' };
const pages = { ailists: AiListsPage, smart: SmartPage };
const TABS = [...SETTINGS_TABS, smart];
const allGroups = new Map(TABS.map((tab) => [tab.id, settingsGroups(tab)]));
const entries = SETTINGS_TABS.flatMap((tab) => allGroups.get(tab.id).flatMap((group) => group.rows.map((row, i) => ({ tab, group, row, id: settingId(tab, row), key: tab.id + ':' + group.id + ':' + i }))));
function settingHelp(entry, settings) {
  const help = typeof entry.row.help === 'function' ? entry.row.help(settings) : entry.row.help;
  return help || 'No additional description is available for this setting.';
}

function useLevels(mode) {
  const [levels, setLevels] = useState([]);
  useEffect(() => {
    let gone = false;
    call('graphics_levels', { mode: String(mode || '') }).then((l) => !gone && setLevels(l || []), () => {});
    return () => (gone = true);
  }, [mode]);
  return levels;
}

function useDefaults() {
  const [defaults, setDefaults] = useState(null);
  useEffect(() => { call('settings_defaults').then(setDefaults, () => {}); }, []);
  return defaults;
}

export function SettingsNavigation({ Row }) {
  const s = useStore();
  const [category, setCategory] = useState(() => remembered('settings-tab', 'graphics'));
  const [sections, setSections] = useState({});
  const [favourites, setFavourites] = useState(() => readFavourites(remembered('settings-favourites', '["graphics:resolution","graphics:max_fps","sound:volume","driving:wheel_range"]')));
  const [query, setQuery] = useState('');
  const [focused, setFocused] = useState(null);
  const [ask, dialog] = useConfirm();
  const defaults = useDefaults();
  const simple = s.settings?.settings_view !== 'advanced';
  const levels = useLevels(s.settings?.graphics);
  const scroll = useRef();
  useEffect(() => {
    const key = (event) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'f') {
        event.preventDefault();
        document.querySelector('.settings-search input')?.focus();
      } else if (event.key === 'Escape' && document.activeElement?.closest('.settings-search')) setQuery('');
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, []);
  useEffect(() => { if (scroll.current) scroll.current.scrollTop = 0; }, [category, sections, query, simple]);
  if (!s.settings) return null;
  const platform = s.boot?.platform || '';
  const visible = (row) => isSettingVisible(row, s.settings, platform, { onPhone: onPhone || platform === 'android', inTauri });
  const tabs = TABS.filter(visible);
  const favouritesPage = category === 'favourites';
  const current = tabs.find((tab) => tab.id === category) || tabs[0];
  const groups = withLevels(current, allGroups.get(current.id).filter((group) => group.rows.some((row) => isSettingControl(row) && visible(row))), levels);
  const requested = sections[current.id] ?? remembered('settings-section-' + current.id, '');
  const group = groups.find((group) => group.id === requested) || groups[0];
  const words = fold(query).split(/\s+/).filter(Boolean);
  const searching = words.length > 0;
  const Own = !searching && !favouritesPage && pages[current.page];
  const visibleEntries = entries.filter((entry) => tabs.includes(entry.tab) && visible(entry.row));
  const favouriteCount = visibleEntries.filter((entry) => isSettingControl(entry.row) && favourites.has(entry.id)).length;
  const simplePage = simple && !current.page && !searching && !favouritesPage;
  const changed = simplePage ? advancedChanged(current, visibleEntries, s.settings, defaults) : 0;
  const shown = simplePage ? simpleEntries(current, visibleEntries, levels) : group === LEVELS && !searching && !favouritesPage ? levelEntries(current, levels) : visibleEntries.filter((entry) => searching ? isSettingControl(entry.row) && matchesSetting(entry, words, s.settings, t) : favouritesPage ? isSettingControl(entry.row) && favourites.has(entry.id) : entry.tab === current && entry.group === group);
  const label = searching ? 'Search all settings' : favouritesPage ? 'Favourite settings' : current.label;
  const pick = (id) => { setCategory(id); setQuery(''); setFocused(null); remember('settings-tab', id); };
  const pickGroup = (id) => {
    setSections({ ...sections, [current.id]: id });
    setFocused(null);
    remember('settings-section-' + current.id, id);
  };
  const view = (name) => {
    setFocused(null);
    saveSettings({ settings_view: name });
  };
  const pin = (id) => {
    const next = new Set(favourites);
    next.has(id) ? next.delete(id) : next.add(id);
    setFavourites(next);
    remember('settings-favourites', JSON.stringify([...next]));
  };
  return html`<div class="settings-frame">
    <aside class="settings-categories" aria-label=${t('Settings')}>
      <h1>${t('Settings')}</h1>
      <nav>
        <button class=${favouritesPage && !searching ? 'on' : ''} data-settings-category="favourites" aria-current=${favouritesPage && !searching ? 'page' : undefined} onClick=${() => pick('favourites')}><${Icon} name="star" /><span>${t('Favourite settings')}</span><small>${favouriteCount}</small></button>
        <div class="settings-nav-label">${t('Game preferences')}</div>
        ${tabs.map((tab) => html`<button key=${tab.id} class=${!favouritesPage && !searching && tab === current ? 'on' : ''} data-settings-category=${tab.id} aria-current=${!favouritesPage && !searching && tab === current ? 'page' : undefined} onClick=${() => pick(tab.id)}><${Icon} name=${icons[tab.id]} /><span>${t(tab.label)}</span></button>`)}
      </nav>
    </aside>
    <section class="settings-main">
      <header class="settings-heading">
        <div class="settings-heading-line"><div><div class="settings-breadcrumb">${t('Settings')} / ${t(label)}</div><h2>${t(label)}</h2></div><div class="settings-heading-tools"><div class="settings-view"><${Segmented} value=${simple ? 'simple' : 'advanced'} options=${[['simple', 'Simple'], ['advanced', 'Advanced']]} onChange=${view} /></div><div class="settings-search"><${Search} value=${query} onInput=${setQuery} placeholder="Search all settings (Ctrl+F)" /></div></div></div>
        ${!searching && !favouritesPage && !current.page && !simplePage && html`<nav class="settings-subtabs" aria-label=${t(current.label)}>${groups.map((item) => html`<button key=${item.id} class=${item === group ? 'on' : ''} data-settings-group=${item.id} aria-current=${item === group ? 'page' : undefined} onClick=${() => pickGroup(item.id)}>${t(item.label)}</button>`)}</nav>`}
      </header>
      <div class="settings-body" ref=${scroll}>
        ${!searching && !current.page && html`<${AutoSetupBlock} />`}
        ${Own ? html`<${Own} />` : html`<div class="settings-workspace">
          <section class=${'settings-options' + (simplePage ? ' simple' : '')}>
            ${!simplePage && html`<div class="settings-options-heading"><h3>${t(searching ? 'Search results' : favouritesPage ? 'Favourite settings' : group?.label || current.label)}<small>${t('{n} options', { n: shown.filter((entry) => isSettingControl(entry.row)).length })}</small></h3></div>`}
            <div class="settings-options-card" key=${searching ? 'search' : favouritesPage ? 'favourites' : simplePage ? 'simple:' + current.id : current.id + ':' + group?.id}>
              ${shown.length ? shown.map((entry) => {
                const { row, id, key } = entry;
                if (row.type === 'section' && row.title === group?.label && !simplePage && !searching && !favouritesPage) return null;
                const control = isSettingControl(row);
                const selected = focused?.id === id;
                const helpId = "settings-description-" + key;
                return html`<div key=${key} class=${'settings-entry' + (control ? ' control' : ' structural') + (row.type === 'custom' ? ' custom' : '') + (control && selected ? ' help-selected' : '')} data-setting-key=${typeof row.key === 'string' ? row.key : row.id || undefined} onFocusIn=${() => setFocused(entry)} onClick=${() => setFocused(entry)}>
                  ${(searching || favouritesPage) && html`<div class="settings-result-path">${t(entry.tab.label)} / ${t(entry.group.label)}${simple && isAdvanced(entry) && html`<span class="settings-tag">${t('Advanced')}</span>`}</div>`}
                  <div class="settings-entry-content"><${Row} row=${row} ask=${ask} compact simple=${simplePage} /></div>
                  ${control && html`<div class="settings-entry-tools"><button class=${'settings-help' + (selected ? ' on' : '')} aria-label=${t('View help for {name}', { name: t(settingLabel(row)) })} aria-controls=${'settings-description ' + helpId} title=${t('View help for {name}', { name: t(settingLabel(row)) })} onClick=${(event) => { event.stopPropagation(); setFocused(entry); }}><${Icon} name="info" size=${16} /><span>${t('Setting help')}</span></button>${row.type !== 'level' && !(simplePage && current.id === 'graphics') && html`<button class=${'settings-pin star' + (favourites.has(id) ? ' on' : '')} aria-label=${t(favourites.has(id) ? 'Remove from favourites: {name}' : 'Add to favourites: {name}', { name: t(settingLabel(row)) })} aria-pressed=${favourites.has(id)} title=${t(favourites.has(id) ? 'Remove from favourite settings' : 'Add to favourite settings')} onClick=${(event) => { event.stopPropagation(); pin(id); }}><${Icon} name="star" /></button>`}</div>`}
                  ${control && html`<div id=${helpId} class="settings-inline-help" hidden=${!selected}><b>${t('About this setting')}</b><p>${t(settingHelp(entry, s.settings))}</p></div>`}
                </div>`;
              }) : html`<div class="empty"><${Icon} name=${searching ? 'search' : 'star'} /><b>${t(searching ? 'No setting matches this search' : 'No favourite settings yet')}</b><p>${t(searching ? 'Try a setting name or its English key.' : 'Use the star beside a setting to keep it here.')}</p></div>`}
            </div>
            ${simplePage && html`<div class="settings-advanced"><span class="muted small">${changed ? t('Advanced settings changed: {n}', { n: changed }) : t('Every single setting, for fine tuning')}</span><${Button} icon="sliders" label="Advanced settings" onClick=${() => view('advanced')} /></div>`}
          </section>
          <aside class="settings-info" id="settings-description" aria-live="polite"><div class="settings-info-icon"><${Icon} name=${icons[current.id]} size=${44} /></div><div class="settings-info-label"><${Icon} name="info" size=${16} />${t('About this setting')}</div><h3>${t(focused ? settingLabel(focused.row) : 'Setting help')}</h3><p>${t(focused ? settingHelp(focused, s.settings) : 'Select Help beside a setting to see what it does.')}</p></aside>
        </div>`}
      </div>
    </section>
    ${dialog}
  </div>`;
}
