// How a company with several players shows itself: its picture, its colour and a few words.

import { html, useEffect, useState } from '../../vendor/preact-htm.js';
import { toast } from '../store.js';
import { t } from '../i18n.js';
import { call } from '../api.js';
import { Button, Dialog, Field, Picture } from '../ui.js';
import { logoUrl } from '../company-model.js';
import { LogoPicker } from './companies.js';
import { Report } from './shared-report.js';

const ABOUT_MAX = 300;
const COLOUR = '#2f6fde';

function Edit({ c, logo, act, onClose }) {
  const [about, setAbout] = useState(c.about || '');
  const [color, setColor] = useState(c.color || COLOUR);
  const save = async () => (await act({ do: 'profile', about, color })) && onClose();
  return html`<${Dialog} title="About the company" onClose=${onClose} footer=${html`
      <${Button} label="Cancel" onClick=${onClose} /><${Button} kind="primary" label="Save" onClick=${save} />`}><div class="stack">
    <${LogoPicker} logo=${logo} color=${color} onLogo=${(picture) => act({ do: 'logo', logo: picture || '' })} />
    <${Field} label="Colour"><input class="input company-colour" type="color" value=${color} onChange=${(e) => setColor(e.currentTarget.value)} /></${Field}>
    <${Field} label="Description"><textarea class="input" rows="4" maxlength=${ABOUT_MAX} value=${about} onInput=${(e) => setAbout(e.currentTarget.value)}></textarea></${Field}>
  </div></${Dialog}>`;
}

export function Profile({ told, act, role, children }) {
  const c = told.company;
  const [logo, setLogo] = useState('');
  const [editing, setEditing] = useState(false);
  const no = c.logo_no || 0;
  useEffect(() => {
    let here = true;
    if (no) call('shared_company_logo', { id: told.id }).then((l) => here && setLogo(l || ''), (e) => toast(t(e.message), 'error'));
    return () => (here = false);
  }, [no]);
  const others = c.members.length > 1;
  return html`<div class="stack" style="gap:8px">
    <div class="row wrap">
      ${(logo || c.color) && html`<${Picture} class="company-thumb" src=${logoUrl(logo)} icon="building" style=${logo ? '' : `color:${c.color}`} />`}
      <h2 class="grow ellipsis" style="margin:0">${c.name}</h2>
      ${role === 'director' && html`<${Button} small kind="ghost" icon="edit" title="About the company" onClick=${() => setEditing(true)} />`}
      ${others && html`<${Report} told=${told} name=${c.name} />`}${children}
    </div>
    ${c.about && html`<div class="dim selectable" style="overflow-wrap:anywhere">${c.about}</div>`}
    ${editing && html`<${Edit} c=${c} logo=${logo} act=${act} onClose=${() => setEditing(false)} />`}
  </div>`;
}
