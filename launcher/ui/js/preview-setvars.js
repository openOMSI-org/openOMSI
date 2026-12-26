import { html, useRef, useState } from '../vendor/preact-htm.js';
import { t } from './i18n.js';
import { describe, pinGroups, dictionaries } from './setvar-pins.js';

const stop = (event) => event.stopPropagation();

export function PreviewSetvars({ bus, variables, values, pins, size, editor: Editor, open, toggle }) {
  const [name, select] = useState('');
  const [{ dictionary, error, temporary }, update] = useState(dictionaries.get);
  const input = useRef();
  const load = async (e) => {
    const file = e.target.files[0];
    e.target.value = '';
    if (file) update(await dictionaries.load(file));
  };
  const message = error === 'size' ? t('The file exceeds 2 MiB.')
    : error === 'read' ? t('The file could not be read.')
    : error === 'format' ? t('Expected JSON with a global or vehicles object.')
    : temporary ? t('Changes apply only to this session.') : '';
  const variable = variables.find((v) => v.name === name);
  const entry = (v) => describe(dictionary, bus, v);
  const current = variable && entry(variable);
  const groups = open ? pinGroups(pins, ...size) : [];
  const selected = groups.find((p) => p.names.includes(name));
  const click = (names) => select(names[(names.indexOf(name) + 1) % names.length]);
  return html`<div class="sv-layer" onPointerDown=${stop} onPointerUp=${stop} onWheel=${stop}
    onKeyDown=${(e) => { if (open && e.key === 'Escape') { e.stopPropagation(); toggle(); } }}>
    ${groups.map(({x,y,names}) => {
      const labels = names.map((n) => variables.find((v) => v.name === n)).filter(Boolean).map((v) => entry(v).label).join(' · ');
      const changed = names.some((n) => Object.hasOwn(values || {}, n));
      return html`<button key=${names[0]} type="button" class=${'sv-pin' + (changed ? ' changed' : '')}
        style=${{left: x*100+'%', top: y*100+'%'}} aria-label=${labels} title=${labels}
        aria-pressed=${names.includes(name)} onClick=${() => click(names)}>${names.length > 1 ? names.length : ''}</button>`;
    })}
    <div class=${'sv-tools' + (selected?.x > 0.5 ? ' left' : '')}>
      <button type="button" class="sv-toggle" aria-expanded=${open} onClick=${toggle}>
        <span aria-hidden="true">◉</span> ${t('Setvars')}
      </button>
      ${open && html`<div class="sv-card">
        <div class="sv-row">
          <select aria-label=${t('Setvars')} value=${variable?.name || ''} onChange=${(e) => select(e.target.value)}>
            <option value="">${t('Choose…')}</option>
            ${variables.map((v) => html`<option key=${v.name} value=${v.name}>${entry(v).label}</option>`)}
          </select>
        </div>
        <div class="sv-row">
          <input hidden type="file" accept=".json,application/json" ref=${input} onChange=${load} />
          <button type="button" class="sv-import" title="setvar-dictionary.json" onClick=${() => input.current.click()}>${t('Import')} JSON</button>
          ${dictionary && html`<button type="button" class="sv-import" onClick=${async () => update(await dictionaries.load(null))}>${t('Reset')} JSON</button>`}
        </div>
        ${message && html`<div role="alert">${message}</div>`}
        ${current && html`<div class="sv-detail">
          ${current.description && html`<div class="sv-description">${current.description}</div>`}
          <${Editor} key=${name} variable=${variable} labels=${current.options} />
        </div>`}
      </div>`}
    </div>
  </div>`;
}
