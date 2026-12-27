// AI Lists: the profiles of a map (#4257). Choosing one puts its cars, depots and line rules into
// the editor as unsaved changes; Save makes the map use them, Discard leaves the map as it was.

import { html, useEffect, useState } from '../../vendor/preact-htm.js';
import { toast } from '../store.js';
import { t } from '../i18n.js';
import { call } from '../api.js';
import { Button, Dialog, Field, Input, Select, useConfirm } from '../ui.js';
import { dirty, profileOf, withProfile, profileShown } from './ai-lists-model.js';

const NONE = { groups: [], rules: [] };
// (the map's own lists, in the list of names: no name begins with a space)
const MAP = ' map';

export function ListProfiles({ a, change }) {
  const [all, setAll] = useState({});
  const [name, setName] = useState(null);
  const [ask, confirm] = useConfirm();
  const map = a.map;
  useEffect(() => {
    let left = false;
    setAll({});
    call('ai_list_profiles', { map })
      .then((p) => !left && setAll(p || {}))
      .catch((e) => !left && toast(String(e.message || e), 'error'));
    return () => (left = true);
  }, [map]);
  if (!a.data) return null;
  const names = Object.keys(all);
  const choices = { ...all, [MAP]: NONE };
  const shown = profileShown(a, choices);

  async function choose(n) {
    if (dirty(a) && shown === null && !(await ask({ title: 'Replace the unsaved changes?', text: 'The profile takes the place of the changes you have not saved.', yes: 'Replace' }))) return;
    change({ ...withProfile(a, choices[n]), ticked: null });
  }
  async function keep() {
    const n = name.trim();
    if (!n) return;
    try {
      setAll(await call('ai_list_profiles', { map, name: n, profile: profileOf(a) }));
      setName(null);
    } catch (e) {
      toast(String(e.message || e), 'error');
    }
  }
  async function remove() {
    if (!(await ask({ title: 'Delete this profile?', text: [shown], yes: 'Delete', danger: true }))) return;
    try {
      setAll(await call('ai_list_profiles', { map, name: shown }));
    } catch (e) {
      toast(String(e.message || e), 'error');
    }
  }
  return html`<div class="ail-bar">
    <span class="muted">${t('Profile')}</span>
    <div style="min-width:240px"><${Select} raw value=${shown} placeholder="Not kept as a profile" disabled=${a.busy}
      options=${[[MAP, t("The map's own lists")], ...names.map((n) => [n, n])]} onChange=${choose} /></div>
    <${Button} small icon="save" label="Save as profile" disabled=${a.busy} onClick=${() => setName(shown === MAP ? '' : shown || '')} />
    ${shown !== null && shown !== MAP && html`<${Button} small kind="ghost" icon="trash" title="Delete" disabled=${a.busy} onClick=${remove} />`}
    ${name !== null && html`<${Dialog} title="Save as profile" onClose=${() => setName(null)}
      footer=${html`<${Button} label="Cancel" onClick=${() => setName(null)} /><${Button} kind="primary" label=${all[name.trim()] ? 'Replace' : 'Save'} disabled=${!name.trim()} onClick=${keep} />`}>
      <${Field} label="Profile name" help="Keeps the cars, depots and line rules shown here under a name, to come back to them with one choice.">
        <${Input} value=${name} onInput=${setName} maxlength="40" onKeyDown=${(e) => e.key === 'Enter' && keep()} />
      </${Field}>
    </${Dialog}>`}
    ${confirm}
  </div>`;
}
