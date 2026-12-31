// Mods between players: the terms one agrees to before any goes from player to player, and what
// a session joined uses, what of it is missing here and what becomes of that.
import { html, useEffect, useState } from '../vendor/preact-htm.js';
import { S, set, toast, useStore } from './store.js';
import { t } from './i18n.js';
import { call } from './api.js';
import { Icon } from './icons.js';
import { Button, Dialog, Spinner, Toggle } from './ui.js';
import { saveSettings, choose, busName, mapName, cancelJoin } from './data.js';

/** The version of the terms below. A new one asks everybody again (`TERMS` of the game,
 * crates/omsi-lan/src/mods/upload/sending.rs: raise both together). */
export const MOD_TERMS = 1;
export const agreed = (settings = S.settings) => Number(settings?.mod_sharing) >= MOD_TERMS;

const HOW = 'https://github.com/openOMSI-org/openOMSI/blob/main/docs/MULTIPLAYER.md#sharing-and-paid-content';
const open = (url) => call('open_url', { url }).catch((e) => toast(t(e.message), 'error'));
const TERMS = [
  'Your bus goes to the players you meet, and theirs come to you, only where its author allows it with a file in the mod\'s folder. Paid and protected mods never go.',
  'Free to download does not mean free to pass on. You answer for what leaves this computer: never add the author\'s file to a mod that is not yours.',
  'A game you host passes no mods on. Only dedicated servers do, and an admin there approves each bus first.',
  'Your bus is encrypted on its way and sealed on the server, but the key is there too: whoever runs that server can read its files.',
  'What comes from others is checked, kept apart from your own mods and never replaces them.',
];

export function ModTerms({ onClose, onAgree }) {
  const [read, setRead] = useState(false);
  const agree = async () => {
    if (!(await saveSettings({ mod_sharing: MOD_TERMS }))) return;
    onClose();
    onAgree?.();
  };
  return html`<${Dialog} modal title="Share mods with other players" onClose=${onClose} class="mod-terms" footer=${html`
    <${Button} label="Cancel" onClick=${onClose} />
    <${Button} kind="primary" label="Turn on sharing" disabled=${!read} onClick=${agree} />`}>
    <div class="stack" style="gap:12px">
      ${TERMS.map((p) => html`<p>${t(p)}</p>`)}
      <p class="muted small">${t('You can turn this off at any time. If these terms change, you are asked again.')}</p>
      <div><${Button} small kind="ghost" icon="external" label="How authors allow it" onClick=${() => open(HOW)} /></div>
      <${Toggle} checked=${read} onChange=${setRead} label="I have read this and agree" />
    </div>
  </${Dialog}>`;
}

/** What the setting says of the chosen bus (`mod_permission`'s answer). */
export const busWord = (word) => (word.paid ? 'Your bus {bus}: it has files of a paid add-on from Steam, so it is never shared.'
  : word.share ? 'Your bus {bus}: its author allows sharing it.'
    : 'Your bus {bus}: its author has not allowed sharing it, so it stays here.');

/** The setting: turned on only through the terms. */
export function ModSharingRow() {
  const s = useStore();
  const [terms, setTerms] = useState(false);
  const [word, setWord] = useState(null);
  const bus = s.choice?.bus;
  useEffect(() => {
    setWord(null);
    if (bus) call('mod_permission', { path: bus }).then((w) => setWord({ bus, ...w }), () => {});
  }, [bus]);
  return html`<div class="setting-row">
    <div class="name">${t('Share mods with other players')}
      <small class="muted" style="display:block;font-weight:400">${t('Off: your bus stays on this computer and nothing is downloaded. On: only mods whose author allows it go from player to player. Applies from the next start of the game.')}</small>
      ${word?.bus === bus && html`<small class="muted" style="display:block;font-weight:400">${t(busWord(word), { bus: busName(bus) })}</small>`}
    </div>
    <${Toggle} checked=${agreed(s.settings)} onChange=${(on) => (on ? setTerms(true) : saveSettings({ mod_sharing: 0 }))} />
    ${terms && html`<${ModTerms} onClose=${() => setTerms(false)} />`}
  </div>`;
}

export const size = (bytes) => (bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)} GB` : `${Math.max(1, Math.round(bytes / 1e6))} MB`);
const folderName = (path) => path.split('/').pop().replace(/_/g, ' ');

/** What the session's answer comes down to: per part, how many there are, which are missing and
 * which of those can be downloaded; `bytes` of all that can. */
export function overview(mods) {
  const part = (list) => {
    const missing = (list || []).filter((m) => !m.installed);
    return { all: (list || []).length, only: list?.length === 1 ? list[0].path : '', missing: [...missing].sort((a, b) => b.share - a.share || a.path.localeCompare(b.path)) };
  };
  const map = part(mods.map ? [mods.map] : []);
  const [buses, parts, traffic] = [part(mods.buses), part(mods.parts), part(mods.traffic)];
  const offered = [map, buses, parts, traffic].flatMap((p) => p.missing).filter((m) => m.share);
  return { map, buses, parts, traffic, offered, bytes: offered.reduce((n, m) => n + m.bytes, 0) };
}

const SHOWN = 100;

function Part({ title, icon, part, name, without, take, empty, children }) {
  const { all, only, missing } = part;
  return html`<section class="session-mods-part">
    <h3 class="row" style="gap:8px"><${Icon} name=${icon} />${t(title)}<span class="grow"></span>
      <span class=${'small ' + (missing.length ? 'warn-text' : 'muted')}>${only && !missing.length ? html`${name(only)} <${Icon} name="check" size=${16} />` : all > 0 && t(missing.length ? '{n} of {all} missing' : 'All {all} installed', { n: missing.length, all })}</span></h3>
    ${children}
    ${!all && empty && html`<p class="muted small">${t(empty)}</p>`}
    ${missing.length > 0 && html`<ul class="session-mods-list">${missing.slice(0, SHOWN).map((m) => html`<li key=${m.path}>
      <span class="grow"><b>${name(m.path)}</b>${m.author && html` <span class="muted small">${m.author}</span>`}</span>
      ${m.link && !m.share && html`<${Button} small kind="ghost" icon="external" label="Mod page" title=${m.link} onClick=${() => open(m.link)} />`}
      <span class="muted small">${t(m.share && take ? 'Downloaded for this session' : without)}</span>
    </li>`)}</ul>`}
    ${missing.length > SHOWN && html`<p class="muted small">${t('and {n} more', { n: missing.length - SHOWN })}</p>`}
  </section>`;
}

/** Shown once a session is selected (`sessionMods` of the store: its gateway's address). */
export function SessionMods() {
  const s = useStore();
  const session = s.sessionMods;
  const at = session?.address;
  const [mods, setMods] = useState(null);
  const [terms, setTerms] = useState(false);
  const [take, setTake] = useState(false);
  useEffect(() => {
    setMods(null); setTake(false); setTerms(false);
    if (!at) return;
    let gone = false, tries = 0, timer;
    const ask = () => call('session_mods', { address: at }).then((m) => {
      if (gone) return;
      setMods(m);
      // (the host looks up what its map uses when it is first asked)
      if (!m.ready && ++tries < 30) timer = setTimeout(ask, 1000);
      else if (!m.ready) setMods({ ...m, late: true });
    }, () => {
      // (a host of an earlier version has no such list: nothing is downloaded from it)
      if (!gone && !tries) set({ sessionMods: null });
    });
    ask();
    return () => { gone = true; clearTimeout(timer); };
  }, [session]);
  if (!at || !mods) return null;
  const o = overview(mods);
  const can = o.offered.length > 0;
  // (offered too while nothing can be had yet: a bus an admin approves later comes only to a game
  // that was started with the player's yes)
  const wants = !!mods.sharing && take && agreed(s.settings);
  const done = () => { choose({ take_host_mods: wants }); set({ sessionMods: null }); };
  const cancel = () => { cancelJoin(); set({ sessionMods: null }); };
  return html`<${Dialog} modal wide title="Mods of this session" onClose=${cancel} class="session-mods" footer=${html`
    <${Button} label="Cancel" onClick=${cancel} />
    <${Button} kind="primary" label=${can && wants ? 'Download and continue' : 'Continue'} onClick=${done} />`}>
    <div class="stack" style="gap:16px">
      <p class="muted small">${t('What this session uses, what is missing here and what happens with it. Nothing is downloaded unless you choose it here.')}</p>
      <${Part} title="Buses of the players" icon="bus" part=${o.buses} name=${busName} take=${wants} without="Shown as another bus" empty="Nobody drives a bus yet." />
      <${Part} title="Map" icon="map" part=${o.map} name=${mapName} take=${wants} without="Install it before you join" />
      ${mods.ready ? html`
        <${Part} title="Objects and splines of the map" icon="puzzle" part=${o.parts} name=${folderName} take=${wants} without="Not shown until you install it" />
        <${Part} title="AI traffic" icon="traffic" part=${o.traffic} name=${folderName} take=${wants} without="Shown as a green box" />`
      : mods.late ? html`<p class="muted small">${t('The host could not say what its map uses.')}</p>`
      : html`<div class="row muted small" role="status"><${Spinner} />${t('Looking up what the map uses...')}</div>`}
      ${mods.sharing ? html`<${Toggle} checked=${wants} onChange=${(on) => { setTake(on); if (on && !agreed(s.settings)) setTerms(true); }}
          label=${can ? t('Download what the authors allow ({n}, {size})', { n: o.offered.length, size: size(o.bytes) }) : t('Download what the authors allow')}
          help=${can ? 'Kept apart from your own mods, for multiplayer only.' : "Nothing can be downloaded yet. A player's bus may come later, once an admin of the server approves it."} />`
      : [o.buses, o.map, o.parts, o.traffic].some((p) => p.missing.length) && html`<p class="muted small">${t('This host passes no mods on.')}</p>`}
    </div>
    ${terms && html`<${ModTerms} onClose=${() => setTerms(false)} />`}
  </${Dialog}>`;
}
