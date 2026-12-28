import { html, useRef, useState } from '../vendor/preact-htm.js';
import { call } from './api.js';
import { t, language } from './i18n.js';
import { checkPack, library, dictionaryLanguage } from './dictionary-library.js';

const community = 'https://github.com/aolie454-png/Setvar-Dictionaries';
const languages = { en: 'English', zh: '简体中文', de: 'Deutsch' };

export function DictionaryPanel({ state, update }) {
  const { preference, lang, personal, pack, temporary } = state;
  const [source, change] = useState('openOMSI');
  const [pending, offer] = useState(null);
  const [busy, wait] = useState(false);
  const [message, report] = useState('');
  const input = useRef();
  const installed = pack.get().text;
  const custom = personal.get().text;
  const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args);
  const messages = {
    size: t('The file exceeds 2 MiB.'),
    format: t('Expected JSON with a global or vehicles object.'),
    read: t('The file could not be read.'),
    missing: t('Not updated') + ' · 404 · ' + t('Use bundled dictionary'),
    write: t('Not saved'),
  };

  async function run(task) {
    wait(true);
    report('');
    try { await task(); }
    catch (e) { report(messages[e] || t('Not connected')); }
    finally { wait(false); }
  }

  async function save(store, file) {
    const result = await store.load(file);
    if (result.error) throw result.error;
    offer(null);
    update(library.open(language()));
    report(file ? t('Installed') : t('{name} removed', { name: languages[lang] }));
  }

  const fetchPack = (from, check) => run(async () => {
    const text = await invoke('setvar_dictionary', { source: from, lang });
    let candidate;
    try { candidate = checkPack(text, installed); } catch { throw 'format'; }
    if (!candidate) { offer(null); report(t('Latest')); }
    else if (check) { offer(candidate); report(t('Update available')); }
    else await save(pack, new Blob([candidate]));
  });

  const exportFile = text => run(async () => {
    if (await invoke('export_dictionary', { lang, text })) report(t('Saved'));
  });
  const open = url => run(() => call('open_url', { url }));

  return html`<fieldset class="ss-dict" disabled=${busy}>
    <label>${t('Language')}
      <select value=${preference} onChange=${e => update(library.choose(e.target.value, language()))}>
        <option value="">${t('Automatic')} · ${languages[dictionaryLanguage('', language())]}</option>
        ${Object.entries(languages).map(([id,label]) => html`<option value=${id}>${label}</option>`)}
      </select>
    </label>
    <div><b>${t('Community dictionary')}</b><small>${installed ? t('Installed') : t('not installed')}</small></div>
    <label>GitHub
      <select value=${source} onChange=${e => { change(e.target.value); offer(null); report(''); }}>
        <option value="openOMSI">openOMSI · GitHub</option>
        <option value="community">Setvar-Dictionaries · GitHub</option>
      </select>
    </label>
    <div>
      <button onClick=${() => fetchPack(source, true)}>${t('Check now')}</button>
      <button class="ss-install" onClick=${() => pending ? run(() => save(pack, new Blob([pending]))) : fetchPack(source, false)}>
        ${pending ? t('Install') : t('Download')}</button>
    </div>
    <div><button onClick=${() => fetchPack('bundled', false)}>${t('Use bundled dictionary')}</button>
      ${installed && html`<button onClick=${() => exportFile(installed)}>${t('Export')} JSON</button>
        <button onClick=${() => run(() => save(pack,null))}>${t('Remove')}</button>`}
    </div>
    <hr/>
    <div><b>${t('Personal dictionary')}</b><small>${custom ? t('Installed') : t('not installed')}</small></div>
    <small>${t('Personal entries override community labels.')}</small>
    <input ref=${input} hidden type="file" accept=".json,application/json" onChange=${e => {
      const file = e.target.files[0]; e.target.value = '';
      if (file) run(() => save(personal, file));
    }} />
    <div><button onClick=${() => input.current.click()}>${custom ? t('Replace') : t('Import')} JSON</button>
      ${custom && html`<button onClick=${() => exportFile(custom)}>${t('Export')} JSON</button>
        <button onClick=${() => run(() => save(personal,null))}>${t('Reset')} JSON</button>`}
    </div>
    <div role="status">${busy ? t('Loading') : message}</div>
    ${temporary && html`<p role="alert">${t('Changes apply only to this session.')}</p>`}
    <hr/>
    <div><button onClick=${() => open(source === 'community' ? community :
      'https://github.com/openOMSI-org/openOMSI/tree/main/launcher/setvar-dictionaries')}>${t('Open on GitHub')} ↗</button>
      <button onClick=${() => open(community + '#contributing')}>${t('Contribute a dictionary')} ↗</button></div>
  </fieldset>`;
}
