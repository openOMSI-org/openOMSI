// Plugins (#3919, #3920): switch, check and set up the game's plugins; install reviewed ones.

import { html, useState, useEffect } from '../../vendor/preact-htm.js';
import { useStore, toast } from '../store.js';
import { t } from '../i18n.js';
import { call } from '../api.js';
import { Icon } from '../icons.js';
import { Button, Card, Dialog, Empty, Notice, PageHead, Picture, Search, Select, Slider, Spinner, Tabs, Tag, Toggle, Input, useConfirm } from '../ui.js';
import { cached } from '../data.js';

const KIND = { lua: 'Lua', oop: '.oop', opl: 'OMSI', native: 'Native' };

/** What full access is for a plugin, as a tag: [kind, text], or null when it does not ask. */
export function accessTag(access) {
  if (!access) return null;
  if (access.granted) return ['warn', 'Full access'];
  if (access.stale) return ['danger', 'Code changed since full access was allowed'];
  if (access.status === 'denied') return ['', 'Full access denied in the last game'];
  return ['', 'Asks for full access'];
}
const STATE = {
  loaded: ['ok', 'Ran in the last game'],
  failed: ['danger', 'Did not load in the last game'],
  switched_off: ['warn', 'Stopped in the last game after errors'],
};

/** The value a setting has: the saved one, else its default. */
export function settingValue(setting, values) {
  const v = values?.[setting.key];
  return v === undefined || v === null ? setting.default : v;
}

/** The catalog's entry with a newer version of an installed plugin, or undefined. */
export function updateOf(plugin, entries) {
  if (!plugin.catalog) return undefined;
  const id = plugin.name.replace(/\/$/, '').toLowerCase();
  return entries.find((e) => e.update && e.id === id && e.installed === plugin.catalog);
}

/** One control of a plugin's settings form. */
function SettingControl({ s, value, onChange }) {
  const label = s.label || s.key;
  if (s.type === 'bool') return html`<${Toggle} label=${label} checked=${!!value} onChange=${onChange} />`;
  if (s.type === 'number') {
    return html`<${Slider} label=${label} value=${value} min=${s.min ?? 0} max=${s.max ?? 100} step=${s.step || 'any'} onChange=${onChange} />`;
  }
  if (s.type === 'choice') {
    return html`<div class="field"><label>${label}</label><${Select} raw value=${value} options=${(s.choices || []).map((c) => [c, c])} onChange=${onChange} /></div>`;
  }
  return html`<div class="field"><label>${label}</label><${Input} value=${value} onInput=${onChange} maxlength="256" /></div>`;
}

function SettingsDialog({ plugin, onClose, onSaved }) {
  const [values, setValues] = useState(() => Object.fromEntries((plugin.settings || []).map((s) => [s.key, settingValue(s, plugin.values)])));
  const [saving, setSaving] = useState(false);
  const save = async () => {
    setSaving(true);
    try {
      await call('plugin_settings_save', { name: plugin.name, values });
      toast(t('Saved'), 'ok');
      onSaved();
      onClose();
    } catch (e) {
      toast(t(e.message), 'error');
    }
    setSaving(false);
  };
  return html`<${Dialog} title=${plugin.title} onClose=${onClose} footer=${html`
      <${Button} label="Cancel" onClick=${onClose} />
      <${Button} kind="primary" label="Save" disabled=${saving} onClick=${save} />`}>
    <div class="stack">
      ${(plugin.settings || []).map((s) => html`<${SettingControl} key=${s.key} s=${s} value=${values[s.key]} onChange=${(v) => setValues((x) => ({ ...x, [s.key]: v }))} />`)}
    </div>
  </${Dialog}>`;
}

/** The catalog: the plugins of openOMSI-org/openOMSI-Plugins, to install, update or remove. */
function Browse({ onChanged }) {
  const [list, setList] = useState(null);
  const [error, setError] = useState('');
  const [pictures, setPictures] = useState({});
  const [q, setQ] = useState('');
  const [busy, setBusy] = useState({});
  const [ask, confirm] = useConfirm();
  const read = () => call('plugin_catalog').then((c) => (setList(c.plugins || []), setError(''))).catch((e) => setError(e.message));
  useEffect(() => {
    read();
    call('plugin_pictures').then((v) => setPictures(v || {})).catch(() => {});
  }, []);
  const source = (p) => call('open_url', { url: p.source }).catch((e) => toast(t(e.message), 'error'));
  const install = async (p) => {
    if (!p.installed) {
      const ok = await ask({ title: t('Install {name}?', { name: p.name }), text: ['Plugins run code in your game. The catalog\'s plugins are open source and read by the openOMSI maintainers before they are added; you can read the code first.'], yes: 'Install' });
      if (!ok) return;
    }
    setBusy((b) => ({ ...b, [p.id]: true }));
    try {
      await call('plugin_install', { id: p.id });
      toast(t(p.installed ? '{name} updated' : '{name} installed', { name: p.name }), 'ok');
      await read();
      onChanged();
    } catch (e) {
      toast(t(e.message), 'error');
    }
    setBusy((b) => ({ ...b, [p.id]: false }));
  };
  const remove = async (p) => {
    if (!(await ask({ title: t('Remove {name}?', { name: p.name }), text: ['Its files, settings and saved data are deleted.'], yes: 'Remove', danger: true }))) return;
    setBusy((b) => ({ ...b, [p.id]: true }));
    try {
      await call('plugin_remove', { id: p.id });
      toast(t('{name} removed', { name: p.name }), 'ok');
      await read();
      onChanged();
    } catch (e) {
      toast(t(e.message), 'error');
    }
    setBusy((b) => ({ ...b, [p.id]: false }));
  };
  const shown = (list || []).filter((p) => !q || `${p.name} ${p.author || ''} ${p.description || ''} ${(p.tags || []).join(' ')}`.toLowerCase().includes(q.toLowerCase()));
  return html`
    <${Card} title="Browse" hint="Reviewed, open source plugins of the openOMSI plugin catalog." actions=${html`<div style="width:220px;max-width:100%"><${Search} value=${q} onInput=${setQ} /></div>`}>
      ${error && html`<${Notice} kind="danger"><span class="selectable">${t(error)}</span> <${Button} small kind="ghost" icon="refresh" label="Refresh" onClick=${read} /></${Notice}>`}
      ${list == null && !error
        ? html`<div class="row muted"><${Spinner} /></div>`
        : list && shown.length === 0
          ? html`<${Empty} icon="puzzle" text="No plugin matches." />`
          : html`<div class="plugin-cards">${shown.map((p) => html`<article class="plugin-card" key=${p.id}>
              <${Picture} src=${pictures[p.id]} icon="puzzle" class="plugin-cover" />
              <div class="plugin-card-body">
                <div><div class="title">${p.name} <span class="muted small">${p.version || p.installed}</span></div>
                ${!p.removed && html`<div class="muted small">${t('by {author}', { author: p.author })}${p.official && html`<span class="official" role="img" title=${t('Official openOMSI plugin')} aria-label=${t('Official openOMSI plugin')}><${Icon} name="verified" size=${16} /></span>`}</div>`}</div>
                <p class="small dim">${p.removed ? t('This plugin was taken out of the catalog. It stays in your game until you remove it.') : p.description}</p>
                <div class="row wrap" style="gap:6px">
                  ${p.update && html`<${Tag} kind="warn">${t('Update available')}: ${p.installed} → ${p.version}</${Tag}>`}
                  ${(p.tags || []).map((x) => html`<${Tag}>${x}</${Tag}>`)}
                  ${p.license && html`<${Tag}>${p.license}</${Tag}>`}
                </div>
                <div class="row plugin-actions">
                  ${p.removed
                    ? html`<${Tag} kind="warn">${t('No longer in the catalog')}</${Tag}>`
                    : !p.installed || p.update
                      ? html`<${Button} small kind="primary" icon="download" label=${p.installed ? 'Update' : 'Install'} disabled=${!!busy[p.id]} onClick=${() => install(p)} />`
                      : html`<${Tag} kind="ok">${t('Installed')}</${Tag}>`}
                  ${busy[p.id] && html`<${Spinner} />`}
                  <div class="grow"></div>
                  ${p.source && html`<${Button} small kind="ghost" icon="external" title="Read the code" onClick=${() => source(p)} />`}
                  ${p.installed && html`<${Button} small kind="ghost" icon="trash" title="Remove" disabled=${!!busy[p.id]} onClick=${() => remove(p)} />`}
                </div>
              </div>
            </article>`)}</div>`}
    </${Card}>
    ${confirm}
  `;
}

export function PluginsPage() {
  const s = useStore();
  const [tab, setTab] = useState('installed');
  const status = s.cache.plugins ?? null;
  const [busy, setBusy] = useState({});
  const [editing, setEditing] = useState(null);
  const [ask, confirm] = useConfirm();
  const read = () => cached('plugins', 'plugins_status');
  useEffect(() => {
    read();
  }, []);
  const list = status?.plugins || [];
  const [entries, setEntries] = useState([]);
  const versions = list.filter((p) => p.catalog).map((p) => p.name + p.catalog).join('|');
  useEffect(() => {
    if (versions) call('plugin_catalog').then((c) => setEntries(c.plugins || [])).catch(() => {});
  }, [versions]);
  const update = async (p, entry) => {
    setBusy((b) => ({ ...b, [p.name]: true }));
    try {
      await call('plugin_install', { id: entry.id });
      toast(t('{name} updated', { name: p.title }), 'ok');
      await read();
    } catch (e) {
      toast(t(e.message), 'error');
    }
    setBusy((b) => ({ ...b, [p.name]: false }));
  };
  const toggle = async (p, on) => {
    setBusy((b) => ({ ...b, [p.name]: true }));
    try {
      await call('plugin_set_enabled', { name: p.name, on });
      toast(t(on ? '{name} switched on' : '{name} switched off', { name: p.title }), 'ok');
      read();
    } catch (e) {
      toast(t(e.message), 'error');
    }
    setBusy((b) => ({ ...b, [p.name]: false }));
  };
  const setAccess = async (p, on) => {
    if (on) {
      const ok = await ask({
        title: t('Give {name} full access?', { name: p.title }),
        text: [
          'With full access a plugin leaves the sandbox: it can read and change every file of your account, use the network, run programs and change anything in the game. Only allow plugins you trust as much as a program you install.',
          'The access is for the code the game checked last. If the plugin changes, the game asks again.',
          p.access?.fingerprint || '',
        ].filter(Boolean),
        yes: 'Allow full access',
        danger: true,
      });
      if (!ok) return;
    }
    setBusy((b) => ({ ...b, [p.name]: true }));
    try {
      await call('plugin_full_access', { name: p.name, on });
      toast(t(on ? '{name} has full access' : '{name} no longer has full access', { name: p.title }), 'ok');
      read();
    } catch (e) {
      toast(t(e.message), 'error');
    }
    setBusy((b) => ({ ...b, [p.name]: false }));
  };
  const known = new Set(list.map((p) => p.name.toLowerCase()));
  const orphans = (status?.trusted || []).filter((e) => !known.has(e.name));
  const dir = status?.dirs?.[0];
  return html`
    ${editing && html`<${SettingsDialog} plugin=${editing} onClose=${() => setEditing(null)} onSaved=${read} />`}
    <${PageHead} title="Plugins" text="Lua and OMSI plugins in the game's plugins folders. One switched off here is left out of the next game; its files and settings stay." />
    ${s.settings?.disable_plugins && html`<${Notice} kind="warn">${t('Plugins are disabled in Settings, so none of them runs.')}</${Notice}>`}
    <div style="margin-bottom:12px"><${Tabs} value=${tab} options=${[['installed', 'Installed'], ['browse', 'Browse']]} onChange=${setTab} /></div>
    ${tab === 'browse' ? html`<${Browse} onChanged=${read} />` : html`<${Card} title="Installed" actions=${dir && html`<${Button} small icon="folder" label="Plugins folder" onClick=${() => call('open_path', { path: dir }).catch((e) => toast(t(e.message), 'error'))} />`}>
      ${status == null
        ? html`<div class="row muted"><${Spinner} /></div>`
        : list.length === 0
          ? html`<${Empty} icon="puzzle" text="No plugin yet. Put a .lua file, a plugin folder or a .oop file into the plugins folder." />`
          : html`<div class="list" style="margin:0 -8px">${list.map((p) => {
              const state = p.enabled ? STATE[p.state] : null;
              const newer = updateOf(p, entries);
              return html`<div class="list-item" key=${p.name + p.kind}>
                <${Icon} name=${state?.[0] === 'danger' ? 'alert' : 'puzzle'} />
                <div class="grow" style="min-width:0">
                  <div class="title ellipsis" style=${p.enabled ? '' : 'opacity:.55'}>${p.title}</div>
                  <div class="sub ellipsis" title=${p.path}>${[KIND[p.kind] || p.kind, p.catalog && `v${p.catalog}`, p.path].filter(Boolean).join(' - ')}</div>
                  ${newer && html`<div class="row" style="margin-top:4px"><${Tag} kind="warn">${t('Update available')}: ${p.catalog} → ${newer.version}</${Tag}></div>`}
                  ${state && html`<div class="row" style="gap:6px;margin-top:4px;flex-wrap:wrap"><${Tag} kind=${state[0]}>${t(state[1])}</${Tag}>${p.error && html`<span class="small selectable" style="color:var(--danger);overflow-wrap:anywhere">${p.error}</span>`}</div>`}
                  ${accessTag(p.access) && html`<div class="row" style="gap:6px;margin-top:4px;flex-wrap:wrap"><${Tag} kind=${accessTag(p.access)[0]}>${t(accessTag(p.access)[1])}</${Tag}>${p.access.fingerprint && html`<span class="small dim selectable ellipsis" title=${p.access.fingerprint}>${p.access.fingerprint.slice(0, 23)}…</span>`}</div>`}
                </div>
                ${busy[p.name] && html`<${Spinner} />`}
                ${newer && html`<${Button} small kind="primary" icon="download" label="Update" disabled=${!!busy[p.name]} onClick=${() => update(p, newer)} />`}
                ${p.access && (p.access.granted
                  ? html`<${Button} small kind="ghost" icon="x" title="Take full access away" disabled=${!!busy[p.name]} onClick=${() => setAccess(p, false)} />`
                  : html`<${Button} small kind="ghost" icon="alert" title=${p.access.fingerprint ? 'Allow full access' : 'Start the game once with this plugin: it checks the plugin\'s code first'} disabled=${!!busy[p.name] || !p.access.fingerprint} onClick=${() => setAccess(p, true)} />`)}
                ${p.settings && html`<${Button} small kind="ghost" icon="sliders" title="Settings" onClick=${() => setEditing(p)} />`}
                <${Toggle} checked=${p.enabled} disabled=${!!busy[p.name]} onChange=${(on) => toggle(p, on)} />
              </div>`;
            })}</div>`}
    </${Card}>
    ${orphans.length > 0 && html`<${Card} title="Full access of plugins no longer here" hint="Plugins you gave full access to that are not in the plugins folders now. Remove what you no longer need." actions=${html`<${Button} small icon="folder" label="Open the file" onClick=${() => call('open_path', { path: status.trust_file }).catch((e) => toast(t(e.message), 'error'))} />`}>
      <div class="list" style="margin:0 -8px">${orphans.map((e) => html`<div class="list-item" key=${e.name}>
        <${Icon} name="badge" />
        <div class="grow" style="min-width:0"><div class="title ellipsis">${e.name}</div><div class="sub ellipsis selectable">${e.fingerprint}</div></div>
        <${Button} small kind="ghost" icon="x" title="Take full access away" onClick=${() => setAccess({ name: e.name, title: e.name }, false)} />
      </div>`)}</div>
    </${Card}>`}`}
    ${confirm}
  `;
}
