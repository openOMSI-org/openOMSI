import { html, render } from '../ui/vendor/preact-htm.js';
import { S, set, remember } from '../ui/js/store.js';
import { isSettingVisible } from '../ui/js/pages/settings-layout.js';

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const assert = (ok, message) => { if (!ok) throw new Error(message); };

export async function run(root) {
  const originalTauri = window.__TAURI__;
  const originalState = { ...S };
  const storageKeys = ['settings-tab', 'settings-favourites', 'settings-section-graphics'];
  const originalStorage = storageKeys.map((key) => [key, localStorage.getItem(key)]);
  const report = [];
  const commands = [];
  let dlss = { installed: false, supported: false };
  let saved = await (await fetch('./fixtures/settings_get.json')).json();
  saved = { ...saved, graphics: 'enhanced', ray_tracing: false, fullscreen: false, temporal_upscalers: ['dlss'], upscaler: 'default' };
  const profiles = { 'City drive': { shadows: false, fullscreen: true, msaa: 2 } };
  window.__TAURI__ = { core: { invoke: async (command, payload) => {
    const { cmd, args = {} } = payload || {};
    commands.push([cmd || command, args]);
    if (cmd === 'settings_patch') return saved = { ...saved, ...args.patch };
    if (cmd === 'settings_defaults') return { doppler: !saved.doppler };
    if (cmd === 'graphics_profiles') return { ...profiles };
    if (cmd === 'graphics_profile_save') { profiles[args.name] = { msaa: saved.msaa }; return args.name; }
    if (cmd === 'graphics_profile_delete') { delete profiles[args.name]; return true; }
    if (cmd === 'graphics_presets') return [];
    if (cmd === 'graphics_levels') return [
      { id: 'shadows', label: 'Sun shadows', help: 'Shadow help', steps: [{ name: 'Off', settings: { shadows: false } }, { name: 'Low', settings: { shadows: true, shadow_size: 1024, shadow_distance: 'normal' } }] },
      { id: 'scenery', label: 'Scenery detail', help: 'Scenery help', also: { max_obj_dist: ['auto', '900'] }, steps: [{ name: 'Medium', settings: { min_obj_size: 0.013, max_obj_dist: 'auto' } }, { name: 'Very high', settings: { min_obj_size: 0.005, max_obj_dist: '1500' } }] },
      ...(args.mode === 'enhanced' ? [{ id: 'lighting', label: 'Lighting', help: 'Light help', steps: [{ name: 'Low', settings: { light_glow: false } }] }] : []),
    ];
    if (command === 'nvidia_dlss_status') return dlss;
    if (cmd === 'optimise_status') return {};
    if (cmd === 'radio_stations') return [];
    if (cmd === 'translations') return {};
    return null;
  } }, event: { listen: async () => () => {} } };
  let mounted = false;
  try {
    remember('settings-tab', 'graphics');
    remember('settings-favourites', '[]');
    remember('settings-section-graphics', 'display');
    const { SettingsPage } = await import('../ui/js/pages/settings.js');
    const { SETTINGS_TABS } = await import('../ui/js/pages/settings-schema.js');
    const layoutRow = { type: 'custom', id: 'launcher_layout' };
    const sizeRow = { type: 'custom', id: 'launcher_size' };
    assert(!isSettingVisible(layoutRow, saved, 'android', { onPhone: true, inTauri: true }), 'Launcher layout must be unavailable on phones');
    assert(!isSettingVisible(sizeRow, saved, 'windows', { onPhone: false, inTauri: false }), 'Launcher size must be unavailable outside Tauri');
    report.push('PASS launcher-specific controls follow phone and Tauri availability');
    const mount = async () => {
      set({ boot: { platform: 'windows', version: 'test' }, settings: { ...saved }, config: {}, page: 'settings' });
      render(html`<div class="shell settings-test-shell"><main class="main"><div class="page page-settings"><${SettingsPage} /></div></main></div>`, root);
      mounted = true;
      await sleep(100);
    };
    const click = async (selector) => {
      const el = root.querySelector(selector);
      assert(el, 'Missing control: ' + selector);
      el.click();
      await sleep(80);
    };
    await mount();
    assert(!root.querySelector('.settings-subtabs'), 'The short graphics page has no topic strip');
    assert(root.querySelector('[data-setting-key="shadows"]'), 'The short graphics page must show the shadow levels');
    assert(!root.querySelector('[data-setting-key="lighting"]') && !root.querySelector('[data-setting-key="msaa"]'), 'The other levels and anti-aliasing are advanced');
    const unexplained = [...root.querySelectorAll('.settings-entry.control')].filter((row) => row.querySelector('.settings-inline-help')?.textContent.includes('No additional description'));
    assert(!unexplained.length, 'Options without a help text on the short page: ' + unexplained.map((row) => row.dataset.settingKey).join(', '));
    const body = root.querySelector('.settings-body');
    const panel = root.querySelector('#settings-description');
    if (panel.offsetHeight) {
      body.scrollTop = body.scrollHeight;
      assert(panel.getBoundingClientRect().bottom > body.getBoundingClientRect().top + 40, 'The help must stay in view at the bottom of the page');
      body.scrollTop = 0;
    }
    assert(!root.querySelector('[data-setting-key="led_mips"]'), 'Fine tuning stays off the short graphics page');
    assert(root.querySelectorAll('.settings-entry.control').length <= 15, 'The short graphics page must stay short');
    const dlssRow = () => root.querySelector('[data-setting-key="nvidia_dlss_install"]');
    assert(!dlssRow()?.offsetHeight, 'No empty DLSS row without an RTX card');
    render(null, root);
    dlss = { installed: false, supported: true };
    await mount();
    assert(dlssRow().offsetHeight && dlssRow().previousElementSibling.dataset.settingKey === 'upscaler', 'The DLSS files are offered under Upscaling');
    assert(!dlssRow().querySelector('input'), 'The terms open with the button');
    dlssRow().querySelector('button').click();
    await sleep(80);
    assert(dlssRow().querySelector('input[type="checkbox"]'), 'The terms must be accepted before the download');
    render(null, root);
    dlss = { installed: true, supported: true };
    await mount();
    assert(!dlssRow()?.offsetHeight, 'Nothing to install once DLSS is there');
    await click('[data-settings-category="sound"]');
    assert(root.querySelector('[data-setting-key="volume"]') && !root.querySelector('[data-setting-key="doppler"]'), 'The simple view has the essentials of each page');
    assert(!root.querySelector('.settings-subtabs') && root.querySelector('.settings-entry.structural'), 'One page with its topics as headings');
    assert(root.querySelector('.settings-advanced').textContent.includes('1'), 'The simple view says how many advanced settings were changed');
    const find = root.querySelector('.settings-search input');
    find.value = 'doppler'; find.dispatchEvent(new Event('input', { bubbles: true }));
    await sleep(80);
    assert(root.querySelector('[data-setting-key="doppler"] .settings-tag'), 'The search finds advanced settings and marks them');
    find.value = 'announcements'; find.dispatchEvent(new Event('input', { bubbles: true }));
    await sleep(80);
    assert(!root.querySelector('[data-setting-key="vol_announce"] .settings-tag'), 'An essential setting is not marked');
    find.value = ''; find.dispatchEvent(new Event('input', { bubbles: true }));
    await sleep(80);
    await click('[data-settings-category="graphics"]');
    report.push('PASS simple view of every page, its reminder and the search through everything');
    await click('[data-setting-key="shadows"] .settings-help');
    assert(root.querySelector('#settings-description p').textContent === 'Shadow help', 'A level explains itself');
    root.querySelector('.settings-advanced button').click();
    await sleep(80);
    assert(root.querySelector('[data-settings-group="display"].on'), 'The advanced view opens the topic used last');
    render(null, root); mounted = false;
    await mount();
    const scenery = () => root.querySelector('[data-setting-key="scenery"]').textContent;
    saved = { ...saved, min_obj_size: 0.013, max_obj_dist: '900' };
    render(null, root);
    await mount();
    await click('[data-settings-group="levels"]');
    assert(root.querySelector('[data-setting-key="lighting"]'), 'Light is a level in Enhanced');
    assert(!root.querySelector('.settings-pin'), 'A level is no favourite');
    assert(scenery().includes('Medium') && !scenery().includes('Custom'), "A phone's 900 m is still Medium");
    assert(!scenery().includes('Heavy'), 'Medium scenery is not heavy');
    saved = { ...saved, min_obj_size: 0.005, max_obj_dist: '1500' };
    render(null, root);
    await mount();
    await click('[data-settings-group="levels"]');
    assert(scenery().includes('Very high') && scenery().includes('Heavy'), 'A costly level is marked as its single options are');
    await click('[data-settings-group="display"]');
    report.push('PASS simple graphics page, every level in the advanced view, and the view kept in the settings');
    assert(root.querySelector('.settings-categories'), 'Settings need persistent category navigation');
    assert(root.querySelector('[data-settings-group="display"]'), 'Display must be a short subpage');
    assert(root.querySelector('[data-settings-group="profiles"]'), 'Graphics profiles must remain directly visible');
    report.push('PASS persistent categories and graphics profile subpage');
    assert(!root.querySelector('.settings-help-hint'), 'Do not repeat the sidebar help instruction above the list');
    assert(root.querySelector('#settings-description').textContent.includes('Select Help beside a setting'), 'Keep the initial help instruction in the sidebar');
    assert(root.querySelector('[data-setting-key="sim_thread"]'), 'Display must include the simulation-thread setting');
    const searchKey = new KeyboardEvent('keydown', { key: 'f', ctrlKey: true, cancelable: true, bubbles: true });
    window.dispatchEvent(searchKey);
    assert(searchKey.defaultPrevented && document.activeElement === root.querySelector('.settings-search input'), 'Ctrl+F must focus setting search');
    const otherKey = new KeyboardEvent('keydown', { key: 'k', ctrlKey: true, cancelable: true, bubbles: true });
    window.dispatchEvent(otherKey);
    assert(!otherKey.defaultPrevented, 'Settings must leave Ctrl+K available to the browser');
    report.push('PASS Ctrl+F search without capturing Ctrl+K');
    const beforeHelp = commands.filter(([cmd]) => cmd === 'settings_patch').length;
    await click('[data-setting-key="fullscreen"] .settings-help');
    const helpRow = root.querySelector('[data-setting-key="fullscreen"]');
    assert(helpRow.querySelector('.settings-help').getAttribute('aria-label').includes('Fullscreen'), 'Help button must name its setting');
    assert(root.querySelector('#settings-description h3').textContent === 'Fullscreen', 'Help must select the setting in the description panel');
    assert(helpRow.querySelector('.settings-inline-help'), 'Small screens need an explanation beside the setting');
    if (innerWidth <= 1250) assert(getComputedStyle(helpRow.querySelector('.settings-inline-help')).display !== 'none', 'Help must stay visible when the sidebar is hidden');
    assert(commands.filter(([cmd]) => cmd === 'settings_patch').length === beforeHelp, 'Viewing help must not change a setting');
    report.push('PASS discoverable help buttons and responsive explanations without changing settings');

    const { settingsGroups, readFavourites } = await import('../ui/js/pages/settings-layout.js');
    for (const tab of SETTINGS_TABS) {
      const source = tab.cols.flatMap((col) => col.rows);
      const grouped = settingsGroups(tab).flatMap((group) => group.rows);
      assert(grouped.length === source.length && source.every((row) => grouped.filter((item) => item === row).length === 1), 'Lost or duplicated schema rows in ' + tab.id);
    }
    assert(readFavourites('bad JSON').size === 0 && readFavourites('{}').size === 0, 'Broken saved favourites must not crash settings');
    const extra = { type: 'toggle', key: 'future_setting', label: 'A future setting' };
    assert(settingsGroups({ id: 'graphics', cols: [{ title: 'Graphics', rows: [extra] }] }).some((group) => group.rows.includes(extra)), 'New schema entries need a visible fallback');
    report.push('PASS every original row is retained, future rows have a fallback and saved favourites are validated');

    await click('[data-settings-group="profiles"]');
    assert(root.textContent.includes('Save current graphics as profile'), 'Profile saving disappeared');
    assert(root.textContent.includes('City drive'), 'Existing saved profiles must load');
    assert(root.querySelector('.settings-profile-saved') && root.querySelector('.settings-profile-save'), 'Saved profiles and saving current graphics must be separate sections');
    const findButton = (label) => [...root.querySelectorAll('button')].find((button) => button.textContent.trim() === label);
    assert(findButton('Load') && findButton('Delete'), 'Profile load/delete controls disappeared');
    findButton('Load').click();
    await sleep(120);
    const patch = commands.findLast(([cmd]) => cmd === 'settings_patch')?.[1].patch;
    assert(patch?.msaa === 2 && patch.shadows === false && !('fullscreen' in patch), 'Profiles must preserve their allowlist');
    const nameInput = root.querySelector('input[maxlength="40"]');
    nameInput.value = 'Rain drive';
    nameInput.dispatchEvent(new Event('input', { bubbles: true }));
    await sleep(40);
    findButton('Save current graphics as profile').click();
    await sleep(120);
    assert(commands.some(([cmd, args]) => cmd === 'graphics_profile_save' && args.name === 'Rain drive'), 'Profile saving must call the original command');
    assert(root.textContent.includes('Rain drive'), 'The new profile must remain selected');
    findButton('Delete').click();
    await sleep(120);
    assert(!commands.some(([cmd]) => cmd === 'graphics_profile_delete'), 'Profile deletion must ask first');
    document.querySelector('[role="dialog"] .btn.danger').click();
    await sleep(120);
    assert(commands.some(([cmd, args]) => cmd === 'graphics_profile_delete' && args.name === 'Rain drive'), 'Profile deletion must call the original command');
    report.push('PASS real profile save/load/delete and safe profile loading');

    const search = root.querySelector('.settings-search input');
    search.value = 'profiles'; search.dispatchEvent(new Event('input', { bubbles: true }));
    await sleep(100);
    assert(root.textContent.includes('Save current graphics as profile'), 'Search must include the custom profiles block');
    search.value = 'shadow_casters'; search.dispatchEvent(new Event('input', { bubbles: true }));
    await sleep(100);
    // (the profile just loaded turned Sun shadows off: the shadow map's own rows follow it, #2743)
    assert(!root.querySelector('[data-setting-key="shadow_casters"]'), 'Shadows cast by must follow Sun shadows');
    set({ settings: { ...S.settings, shadows: true } });
    await sleep(100);
    assert(root.querySelector('[data-setting-key="shadow_casters"]'), 'Search must include all settings');
    search.value = 'upscaler'; search.dispatchEvent(new Event('input', { bubbles: true }));
    await sleep(80);
    const upscaler = root.querySelector('[data-setting-key="upscaler"]');
    assert(upscaler && !upscaler.querySelector('.name span'), 'Do not repeat help below the setting name');
    await click('[data-setting-key="upscaler"] .settings-help');
    assert(root.querySelector('#settings-description p').textContent.includes('Standard Catmull-Rom'), 'Keep functional help in the description panel');
    search.value = 'traffic_headlights'; search.dispatchEvent(new Event('input', { bubbles: true }));
    await sleep(80);
    const headlight = root.querySelector('[data-setting-key="traffic_headlights"]');
    assert(headlight && !headlight.querySelector('.slider .help'), 'Slider descriptions must also use the help button');
    report.push('PASS compact controls retain their descriptions through Help');
    search.value = ''; search.dispatchEvent(new Event('input', { bubbles: true }));
    await sleep(80);
    await click('[data-settings-group="display"]');
    await click('[data-setting-key="fullscreen"] .settings-pin');
    await click('[data-settings-category="favourites"]');
    assert(root.querySelector('[data-setting-key="fullscreen"]'), 'Favourites must contain the pinned setting');
    render(null, root); mounted = false;
    await mount();
    await click('[data-settings-category="favourites"]');
    assert(root.querySelector('[data-setting-key="fullscreen"]'), 'Favourites must survive reopening settings');
    await click('[data-setting-key="fullscreen"] .toggle');
    await sleep(100);
    assert(commands.some(([cmd, args]) => cmd === 'settings_patch' && args.patch.fullscreen === true), 'Real controls must still save changes');
    report.push('PASS global search, persistent favourites and setting writes');

    await click('[data-settings-category="graphics"]');
    await click('[data-settings-group="quality"]');
    set({ settings: { ...S.settings, upscaler: 'dlss' } });
    await sleep(100);
    assert(!root.querySelector('[data-setting-key="msaa"]'), 'Temporal upscaling must still hide MSAA');
    report.push('PASS original conditional visibility');

    render(null, root); mounted = false;
    const savedFavourites = ['graphics:vsync', 'graphics:@nvidia_dlss_install', 'graphics:ray_tracing', 'graphics:missing_setting', 'general:@launcher_layout'];
    remember('settings-favourites', JSON.stringify(savedFavourites));
    await mount();
    set({ boot: { ...S.boot, platform: 'android' }, settings: { ...S.settings, graphics: 'vanilla' } });
    await sleep(100);
    await click('[data-settings-category=favourites]');
    const favouriteCount = () => Number(root.querySelector('[data-settings-category=favourites] small').textContent);
    const assertFavouriteCount = (expected) => {
      assert(favouriteCount() === expected, 'Favourite count must exclude hidden and stale saved IDs');
      assert(root.querySelectorAll('.settings-entry.control').length === expected, 'Favourite count must match the displayed controls');
    };
    assertFavouriteCount(1);
    assert(!root.querySelector('[data-setting-key="launcher_layout"]'), 'Android must not show launcher layout Help or favourite controls');
    const favouriteSearch = root.querySelector('.settings-search input');
    favouriteSearch.value = 'shadow_casters';
    favouriteSearch.dispatchEvent(new Event('input', { bubbles: true }));
    await sleep(80);
    assert(favouriteCount() === 1, 'Searching must not change the visible favourite count');
    await click('[data-settings-category=favourites]');
    set({ boot: { ...S.boot, platform: 'windows' } });
    await sleep(100);
    assertFavouriteCount(3);
    set({ settings: { ...S.settings, graphics: 'enhanced' } });
    await sleep(100);
    assertFavouriteCount(4);
    assert(JSON.stringify(JSON.parse(localStorage.getItem('settings-favourites'))) === JSON.stringify(savedFavourites), 'Visibility changes must preserve saved favourite IDs');
    report.push('PASS visible favourite count follows platform and setting changes without removing saved IDs');
    await click('[data-settings-category="graphics"]');
    for (const theme of ['dark', 'light']) {
      document.documentElement.dataset.theme = theme;
      assert(root.querySelector('.settings-body').getBoundingClientRect().width > 0, 'Settings content is hidden in ' + theme);
      assert(document.documentElement.scrollWidth <= innerWidth + 1, 'Horizontal page overflow in ' + theme);
    }
    const optionsCard = root.querySelector('.settings-options-card');
    const helpButton = root.querySelector('.settings-help');
    const scrollArea = root.querySelector('.settings-body');
    assert(getComputedStyle(optionsCard).borderStyle === 'none', 'Settings rows must not be framed by an outlined card');
    assert(getComputedStyle(helpButton).borderTopWidth === '0px', 'Help actions must match the launcher button style without an outline');
    assert(getComputedStyle(scrollArea).overflowY === 'auto', 'Settings content must remain scrollable');
    assert(getComputedStyle(scrollArea).scrollbarWidth === 'none', 'Settings content scrollbar must be visually hidden');
    assert(getComputedStyle(root.querySelector('.settings-subtabs')).scrollbarWidth === 'none', 'Topic strip scrollbar must be visually hidden');
    assert(getComputedStyle(root.querySelector('.settings-categories nav')).scrollbarWidth === 'none', 'Category rail scrollbar must be visually hidden');
    const appMain = root.querySelector('main.main');
    appMain.classList.add('m-main');
    assert(getComputedStyle(root.querySelector('.settings-frame')).flexDirection === 'column', 'MobileApp settings should use a horizontal category rail');
    assert(getComputedStyle(appMain).minHeight === '0px', 'MobileApp settings container must allow its content to scroll within the viewport');
    assert(root.querySelector('.settings-frame').getBoundingClientRect().height <= appMain.getBoundingClientRect().height + 1, 'Mobile settings layout must stay within its viewport and scroll internally');
    assert(document.documentElement.scrollWidth <= innerWidth + 1, 'MobileApp settings must not cause horizontal viewport overflow');
    appMain.classList.remove('m-main');
    report.push('PASS unframed launcher styling with hidden but functional scrollbars');
    report.push('PASS light/dark layout without horizontal page overflow');
    return report.join('\n');
  } finally {
    if (mounted) render(null, root);
    window.__TAURI__ = originalTauri;
    for (const [key, value] of originalStorage) value == null ? localStorage.removeItem(key) : localStorage.setItem(key, value);
    set(originalState);
  }
}
