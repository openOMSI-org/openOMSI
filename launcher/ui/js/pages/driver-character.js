import { html, useState } from '../../vendor/preact-htm.js';
import { S, useStore } from '../store.js';
import { t } from '../i18n.js';
import { Button, Dialog, Search } from '../ui.js';
import { saveSettings } from '../data.js';
import { CHARACTERS, SHEET_COLUMNS, SHEET_ROWS } from '../characters.js';

const ZOOM = 1.04;
const nameOf = (c) => (c ? `${t(c.what)} ${c.n}` : t("The map's driver"));

/** A character's picture, cut from the sheet; the map's driver has none. */
function Face({ character: c }) {
  if (!c) return html`<span class="character-face none" aria-hidden="true">?</span>`;
  // (drawn a little too large: scaled to its size exactly, the next picture's edge shows)
  const at = (k, of) => `${(100 * (ZOOM * k + (ZOOM - 1) / 2)) / (ZOOM * of - 1)}%`;
  return html`<span class="character-face" aria-hidden="true" style=${`background-size:${SHEET_COLUMNS * ZOOM * 100}% ${SHEET_ROWS * ZOOM * 100}%;background-position:${at(c.column, SHEET_COLUMNS)} ${at(c.row, SHEET_ROWS)}`}></span>`;
}

/** "Driver's character": who the player is at the wheel and on foot. */
export function DriverCharacterRow({ help }) {
  useStore();
  const [open, setOpen] = useState(false);
  const [find, setFind] = useState('');
  const mine = CHARACTERS.find((c) => c.id === S.settings.driver_character);
  const pick = async (id) => {
    if (await saveSettings({ driver_character: id })) setOpen(false);
  };
  const wanted = find.trim().toLocaleLowerCase();
  const shown = [undefined, ...CHARACTERS].filter((c) => nameOf(c).toLocaleLowerCase().includes(wanted));
  return html`<div class="setting-row">
    <div class="name">${t("Driver's character")}</div>
    <button type="button" class="btn character-now" aria-haspopup="dialog" onClick=${() => setOpen(true)}><${Face} character=${mine} />${nameOf(mine)}</button>
    ${open && html`<${Dialog} title="Driver's character" wide modal onClose=${() => setOpen(false)}
      footer=${html`<${Button} label="Close" onClick=${() => setOpen(false)} />`}>
      <p class="muted character-help">${t(help)}</p>
      <${Search} value=${find} onInput=${setFind} />
      <div class="characters" role="group" aria-label=${t("Driver's character")}>
        ${shown.map((c) => html`<button type="button" class=${'character' + (c === mine ? ' on' : '')} aria-pressed=${c === mine} onClick=${() => pick(c?.id || '')}>
          <${Face} character=${c} /><b>${nameOf(c)}</b>
        </button>`)}
      </div>
      ${!shown.length && html`<p class="muted">${t('Nothing found')}</p>`}
    </${Dialog}>`}
  </div>`;
}
