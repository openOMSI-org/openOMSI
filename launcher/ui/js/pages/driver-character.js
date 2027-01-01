import { html, useState, useEffect } from '../../vendor/preact-htm.js';
import { S, useStore } from '../store.js';
import { call } from '../api.js';
import { t } from '../i18n.js';
import { Button, Dialog, Search } from '../ui.js';
import { saveSettings } from '../data.js';
import { CHARACTERS, SHEET_COLUMNS, SHEET_ROWS } from '../characters.js';

const ZOOM = 1.04;
const keyOf = (c) => c?.id || c?.path || '';
const fileLabel = (raw) => {
  const p = String(raw || '').trim().replace(/\\/g, '/');
  if (!/\.hum$/i.test(p)) return null;
  return p.replace(/^humans\//i, '').slice(0, -4);
};
const nameOf = (c) => (c ? (c.path ? c.label : `${t(c.what)} ${c.n}`) : t("The map's driver"));

function Face({ character: c }) {
  if (!c) return html`<span class="character-face none" aria-hidden="true">?</span>`;
  if (c.path) return html`<span class="character-face file" aria-hidden="true">${(c.label || '?').slice(0, 1).toUpperCase()}</span>`;
  // (drawn a little too large: scaled to its size exactly, the next picture's edge shows)
  const at = (k, of) => `${(100 * (ZOOM * k + (ZOOM - 1) / 2)) / (ZOOM * of - 1)}%`;
  return html`<span class="character-face" aria-hidden="true" style=${`background-size:${SHEET_COLUMNS * ZOOM * 100}% ${SHEET_ROWS * ZOOM * 100}%;background-position:${at(c.column, SHEET_COLUMNS)} ${at(c.row, SHEET_ROWS)}`}></span>`;
}

export function DriverCharacterButton({ help, map }) {
  useStore();
  const [open, setOpen] = useState(false);
  const [find, setFind] = useState('');
  const [humans, setHumans] = useState([]);
  useEffect(() => {
    if (!open) return;
    let alive = true;
    call('characters', { map: map || '' })
      .then((list) => { if (alive && Array.isArray(list)) setHumans(list); })
      .catch(() => { if (alive) setHumans([]); });
    return () => { alive = false; };
  }, [open, map]);
  const cur = S.settings?.driver_character || '';
  const avatar = CHARACTERS.find((c) => c.id === cur);
  const custom = !avatar && fileLabel(cur);
  const mine = avatar || (custom
    ? (humans.find((h) => h.path.toLowerCase() === cur.toLowerCase()) || { path: cur, label: custom, source: 'Humans' })
    : undefined);
  const pick = async (id) => {
    if (await saveSettings({ driver_character: id })) setOpen(false);
  };
  const wanted = find.trim().toLocaleLowerCase();
  const shown = [undefined, ...CHARACTERS, ...humans].filter((c) => (
    !wanted
    || nameOf(c).toLocaleLowerCase().includes(wanted)
    || (c?.source || '').toLocaleLowerCase().includes(wanted)
  ));
  return html`<span>
    <button type="button" class="btn character-now" aria-haspopup="dialog" onClick=${() => setOpen(true)}><${Face} character=${mine} />${nameOf(mine)}</button>
    ${open && html`<${Dialog} title="Driver's character" wide modal onClose=${() => setOpen(false)}
      footer=${html`<${Button} label="Close" onClick=${() => setOpen(false)} />`}>
      ${help && html`<p class="muted character-help">${t(help)}</p>`}
      <${Search} value=${find} onInput=${setFind} />
      <div class="characters" role="group" aria-label=${t("Driver's character")}>
        ${shown.map((c) => {
          const id = keyOf(c);
          const on = id.toLowerCase() === cur.toLowerCase();
          return html`<button type="button" key=${id || 'default'} class=${'character' + (on ? ' on' : '')} aria-pressed=${on} onClick=${() => pick(id)}>
            <${Face} character=${c} /><b>${nameOf(c)}</b>${c?.source && html`<span class="character-source muted small">${c.source}</span>`}
          </button>`;
        })}
      </div>
      ${!shown.length && html`<p class="muted">${t('Nothing found')}</p>`}
    </${Dialog}>`}
  </span>`;
}

export function DriverCharacterRow({ help }) {
  useStore();
  return html`<div class="setting-row">
    <div class="name">${t("Driver's character")}</div>
    <${DriverCharacterButton} help=${help} map=${S.choice?.map || ''} />
  </div>`;
}
