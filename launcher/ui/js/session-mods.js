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
    const allItems = list || [];
    const missing = allItems.filter((m) => !m.installed).sort((a, b) => b.share - a.share || a.path.localeCompare(b.path));
    const mismatch = allItems.filter((m) => m.installed && m.status === 'mismatch').sort((a, b) => a.path.localeCompare(b.path));
    const checking = allItems.filter((m) => m.installed && m.status === 'checking').length;
    return { all: allItems.length, only: allItems.length === 1 ? allItems[0].path : '', missing, mismatch, issues: [...missing, ...mismatch], checking };
  };
  const map = part(mods.map ? [mods.map] : []);
  const [buses, vehicles, parts, traffic, sounds] = [part(mods.buses), part(mods.vehicles), part(mods.parts), part(mods.traffic), part(mods.sounds)];
  const sections = [map, buses, vehicles, parts, traffic, sounds];
  const offered = sections.flatMap((p) => p.missing).filter((m) => m.share);
  return {
    map, buses, vehicles, parts, traffic, sounds,
    offered,
    bytes: offered.reduce((n, m) => n + m.bytes, 0),
    issues: sections.reduce((n, p) => n + p.issues.length, 0),
    checking: sections.some((p) => p.checking > 0),
  };
}

const SHOWN = 100;

export const shortHash = (hash) => (hash || '').replace(/^f1-/, '').slice(0, 8);

export function missingReport(mods) {
  const o = overview(mods);
  const sections = [
    ['Map', o.map],
    ['Server buses', o.vehicles],
    ['Buses of the players', o.buses],
    ['Objects and splines of the map', o.parts],
    ['Sound folders', o.sounds],
    ['AI traffic', o.traffic],
  ];
  const lines = [];
  for (const [label, part] of sections) {
    if (!part.issues.length) continue;
    lines.push(`${label}:`);
    for (const m of part.issues) {
      const target = m.folder && m.folder !== m.path ? `${m.path} (${m.folder})` : m.path;
      if (!m.installed) {
        lines.push(`- [missing] ${target}${m.hash ? ` [${shortHash(m.hash)}]` : ''}`);
      } else {
        const hashes = m.hash && m.local_hash ? ` [server ${shortHash(m.hash)}, installed ${shortHash(m.local_hash)}]` : '';
        lines.push(`- [different version] ${target}${hashes}`);
      }
    }
  }
  return lines.join('\n');
}

function partBadge(part, name, late) {
  const { all, only, missing, mismatch, checking } = part;
  if (missing.length && mismatch.length) return t('{n} missing, {diff} different', { n: missing.length, diff: mismatch.length });
  if (mismatch.length) return t('{diff} of {all} different version', { diff: mismatch.length, all });
  if (missing.length) return t('{n} of {all} missing', { n: missing.length, all });
  if (checking > 0 && !late) return t('Checking versions...');
  if (only) return html`${name(only)} <${Icon} name="check" size=${16} />`;
  return all > 0 ? t('All {all} installed', { all }) : null;
}

function Part({ title, icon, part, name, late, without, take, empty, children }) {
  const { all, issues } = part;
  const bad = issues.length > 0;
  return html`<section class="session-mods-part">
    <h3 class="row" style="gap:8px"><${Icon} name=${icon} />${t(title)}<span class="grow"></span>
      <span class=${'small ' + (bad ? 'warn-text' : 'muted')}>${partBadge(part, name, late)}</span></h3>
    ${children}
    ${!all && empty && html`<p class="muted small">${t(empty)}</p>`}
    ${bad && html`<ul class="session-mods-list">${issues.slice(0, SHOWN).map((m) => {
      const diff = m.installed && m.status === 'mismatch';
      const detail = m.folder && m.folder !== m.path ? m.folder : m.path;
      return html`<li key=${m.path}>
        <span class="grow"><b>${name(m.path)}</b>${m.author && html` <span class="muted small">${m.author}</span>`}
          <span class="session-mods-path muted small selectable">${detail}</span></span>
        ${m.link && !m.share && html`<${Button} small kind="ghost" icon="external" label="Mod page" title=${m.link} onClick=${() => open(m.link)} />`}
        ${diff
          ? html`<span class="warn-text small">${t('Different version')}${m.hash && m.local_hash ? ` (${t('Server {server}, installed {local}', { server: shortHash(m.hash), local: shortHash(m.local_hash) })})` : ''}</span>`
          : html`<span class="muted small">${t(m.share && take ? 'Downloaded for this session' : without)}</span>`}
      </li>`;
    })}</ul>`}
    ${issues.length > SHOWN && html`<p class="muted small">${t('and {n} more', { n: issues.length - SHOWN })}</p>`}
  </section>`;
}

export function MissingServerBuses({ server }) {
  if (!server) return null;
  const buses = server.vehicles || [];
  const shown = buses.slice(0, 5);
  const more = buses.length - shown.length;
  return html`<div class="stack missing-buses">
    ${shown.length > 0 && html`<div class="muted small selectable">${t('Required by this server: {buses}', { buses: shown.join(', ') + (more > 0 ? ` (+${more})` : '') })}</div>`}
    ${server.reached_at && html`<div><${Button} small icon="search" label="Show missing content" onClick=${() => set({ sessionMods: { address: server.reached_at, manual: true } })} /></div>`}
  </div>`;
}

/** Shown once a session is selected (`sessionMods` of the store: its gateway's address). */
export function SessionMods() {
  const s = useStore();
  const session = s.sessionMods;
  const at = session?.address;
  const [mods, setMods] = useState(null);
  const [terms, setTerms] = useState(false);
  const [take, setTake] = useState(false);
  const [nonce, setNonce] = useState(0);
  useEffect(() => { setMods(null); setTake(false); setTerms(false); setNonce(0); }, [session]);
  useEffect(() => {
    if (!at) return;
    let gone = false, tries = 0, timer;
    const ask = (refresh) => call('session_mods', refresh ? { address: at, refresh: true } : { address: at }).then((m) => {
      if (gone) return;
      setMods(m);
      const pending = !m.ready || m.hashes_ready === false || overview(m).checking;
      // (the host looks up what its map uses and hashes folders on first ask)
      if (pending && ++tries < 60) timer = setTimeout(() => ask(false), 1000);
      else if (pending) setMods({ ...m, late: true });
    }, () => {
      if (gone) return;
      if (refresh || tries) {
        if (refresh) toast(t("Could not read the server's content list."), 'error');
        setMods((old) => old && { ...old, late: true });
        return;
      }
      if (session?.manual) toast(t("Could not read the server's content list."), 'error');
      set({ sessionMods: null });
    });
    ask(nonce > 0);
    return () => { gone = true; clearTimeout(timer); };
  }, [session, nonce]);
  if (!at || !mods) return null;
  const o = overview(mods);
  const can = o.offered.length > 0;
  // (offered too while nothing can be had yet: a bus an admin approves later comes only to a game
  // that was started with the player's yes)
  const wants = !!mods.sharing && take && agreed(s.settings);
  const done = () => { if (!session?.manual) choose({ take_host_mods: wants }); set({ sessionMods: null }); };
  const cancel = () => { if (!session?.manual) cancelJoin(); set({ sessionMods: null }); };
  const copy = () => navigator.clipboard?.writeText(missingReport(mods))
    .then(() => toast(t('Copied'), 'ok'), (e) => toast(t(e.message), 'error'));
  // (looked at without joining, there is no session to download for)
  const choice = html`${mods.sharing ? html`<${Toggle} checked=${wants} onChange=${(on) => { setTake(on); if (on && !agreed(s.settings)) setTerms(true); }}
      label=${can ? t('Download what the authors allow ({n}, {size})', { n: o.offered.length, size: size(o.bytes) }) : t('Download what the authors allow')}
      help=${can ? 'Kept apart from your own mods, for multiplayer only.' : "Nothing can be downloaded yet. A player's bus may come later, once an admin of the server approves it."} />`
  : o.issues > 0 && html`<p class="muted small">${t('This host passes no mods on.')}</p>`}`;
  return html`<${Dialog} modal wide title="Mods of this session" onClose=${cancel} class="session-mods" footer=${html`
    <${Button} kind="ghost" icon="refresh" label="Check again" onClick=${() => setNonce((n) => n + 1)} />
    ${o.issues > 0 && html`<${Button} kind="ghost" icon="copy" label="Copy list" onClick=${copy} />`}
    <${Button} label="Cancel" onClick=${cancel} />
    <${Button} kind="primary" label=${can && wants ? 'Download and continue' : 'Continue'} onClick=${done} />`}>
    <div class="stack" style="gap:16px">
      <p class="muted small">${t('What this session uses, what is missing here and what happens with it. Nothing is downloaded unless you choose it here.')}</p>
      <${Part} title="Buses of the players" icon="bus" part=${o.buses} name=${busName} late=${mods.late} take=${wants} without="Shown as another bus" empty="Nobody drives a bus yet." />
      ${o.vehicles.all > 0 && html`<${Part} title="Server buses" icon="bus" part=${o.vehicles} name=${busName} late=${mods.late} take=${false} without="Install it before you join" />`}
      <${Part} title="Map" icon="map" part=${o.map} name=${mapName} late=${mods.late} take=${wants} without="Install it before you join" />
      ${mods.ready ? html`
        <${Part} title="Objects and splines of the map" icon="puzzle" part=${o.parts} name=${folderName} late=${mods.late} take=${wants} without="Not shown until you install it" />
        ${o.sounds.all > 0 && html`<${Part} title="Sound folders" icon="folder" part=${o.sounds} name=${folderName} late=${mods.late} take=${false} without="Install it before you join" />`}
        <${Part} title="AI traffic" icon="traffic" part=${o.traffic} name=${folderName} late=${mods.late} take=${wants} without="Shown as a green box" />`
      : mods.late ? html`<p class="muted small">${t('The host could not say what its map uses.')}</p>`
      : html`<div class="row muted small" role="status"><${Spinner} />${t('Looking up what the map uses...')}</div>`}
      ${mods.ready && (mods.hashes_ready === false || o.checking) && (mods.late
        ? html`<p class="muted small" role="status">${t('Some versions could not be compared.')}</p>`
        : html`<div class="row muted small" role="status"><${Spinner} />${t('Checking installed versions...')}</div>`)}
      ${!(session.manual && mods.sharing) && choice}
    </div>
    ${terms && html`<${ModTerms} onClose=${() => setTerms(false)} />`}
  </${Dialog}>`;
}
