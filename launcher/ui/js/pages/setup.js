// Setup: where OMSI 2 and the game program are, where the launcher keeps its files.

import { html, useState } from '../../vendor/preact-htm.js';
import { S, useStore, set, toast } from '../store.js';
import { t, bytes } from '../i18n.js';
import { call, onPhone } from '../api.js';
import { Button, Card, Field, Input, Notice, PageHead } from '../ui.js';
import { loadContent } from '../data.js';
import { SteamCard } from './steam.js';

export function SetupPage() {
  const s = useStore();
  const b = s.boot;
  const [root, setRoot] = useState(s.config?.root || b.root || '');
  const [game, setGame] = useState(s.config?.game || '');
  const [busy, setBusy] = useState(false);
  const [settingsDir, setSettingsDir] = useState(b.folders?.settings || '');
  const [contentDir, setContentDir] = useState(b.folders?.content || '');
  const [cacheDir, setCacheDir] = useState(b.folders?.cache || '');
  // (#3172: the folders of this copy, in openomsi-folders.cfg beside the program)
  const saveFolders = async () => {
    try {
      await call('folders_save', { settings: settingsDir, content: contentDir, cache: cacheDir });
      toast(t('Saved. openOMSI uses these folders from its next start.'), 'ok');
    } catch (e) {
      toast(t(e.message), 'error');
    }
  };
  const save = async () => {
    setBusy(true);
    try {
      const r = await call('config_save', { root, game });
      if (!r.saved) {
        const what = r.missing.slice(0, 6).join(', ') + (r.missing.length > 6 ? ` (+${r.missing.length - 6})` : '');
        toast(t('Not saved: {folder} is not a complete OMSI 2 installation, it lacks {what}', { folder: r.chosen, what }), 'error');
        setBusy(false);
        return;
      }
      set({ config: r.config, boot: { ...S.boot, root: r.root, root_error: r.root_error, game: r.game } });
      if (r.used_other) toast(t('Saved, but the OMSI 2 folder used is {folder}', { folder: r.used_other }), 'error');
      else if (r.root) toast(t('OMSI 2 was found.'), 'ok');
      else toast(r.root_error || t('This is not a complete OMSI 2 installation.'), 'error');
      if (r.root) loadContent();
    } catch (e) {
      toast(t(e.message), 'error');
    }
    setBusy(false);
  };
  const browse = async (cmd, title, to) => {
    const p = await call(cmd, { title: t(title) }).catch(() => null);
    if (p) to(p);
  };
  return html`
    <${PageHead} title="Setup" text="openOMSI plays the content of an OMSI 2 installation: the original game must be installed (Steam or another copy)." />
    <div class="stack" style="max-width:860px">
      ${onPhone && !b.root && html`<${PhoneCopy} free=${b.free_bytes} />`}
      ${!b.root && html`<${Notice} kind="warn">${b.root_error || t('OMSI 2 was not found. Choose its folder below.')}</${Notice}>`}
      <${SteamCard} />
      <${Card} title="Folders">
        <div class="stack">
          ${onPhone
            ? html`<${Field} label="OMSI 2 folder" help="Copy the whole OMSI 2 folder (with Omsi.exe, maps and Vehicles) from a computer into openOMSI/OMSI 2 in the phone's internal storage; it is found there by itself.">
                <${Input} value=${root} placeholder=${b.root || '/storage/emulated/0/openOMSI/OMSI 2'} onInput=${setRoot} />
              </${Field}>`
            : html`<${Field} label="OMSI 2 folder" help="The folder with Omsi.exe, maps and Vehicles. Left empty, the usual places are searched (Steam libraries, Wine bottles).">
                <div class="row"><div class="grow"><${Input} value=${root} placeholder=${b.root || 'Automatic'} onInput=${setRoot} /></div><${Button} icon="folder" label="Browse…" onClick=${() => browse('pick_folder', 'Choose the OMSI 2 folder', setRoot)} /></div>
              </${Field}>
              <${Field} label="Game program" help="The openomsi program the duties start. Left empty, the one beside the launcher.">
                <div class="row"><div class="grow"><${Input} value=${game} placeholder=${b.game || 'Automatic'} onInput=${setGame} /></div><${Button} icon="file" label="Browse…" onClick=${() => browse('pick_file', 'Choose the game program', setGame)} /></div>
              </${Field}>`}
          <div><${Button} kind="primary" icon="check" label="Save" disabled=${busy} onClick=${save} /></div>
        </div>
      </${Card}>
      ${!onPhone && html`<${Card} title="Folders of this copy">
        <div class="stack">
          <${Field} label="Settings folder" help="Settings, logs and caches of this copy of openOMSI, so that several copies keep apart. Left empty, the usual one in your user folder.">
            <div class="row"><div class="grow"><${Input} value=${settingsDir} placeholder=${b.data_dir || 'Automatic'} onInput=${setSettingsDir} /></div><${Button} icon="folder" label="Browse…" onClick=${() => browse('pick_folder', 'Choose the settings folder', setSettingsDir)} /></div>
          </${Field}>
          <${Field} label="Content folder" help="Mods, saves and screenshots of this copy of openOMSI. Left empty, the one beside the program.">
            <div class="row"><div class="grow"><${Input} value=${contentDir} placeholder=${b.content_dir || 'Automatic'} onInput=${setContentDir} /></div><${Button} icon="folder" label="Browse…" onClick=${() => browse('pick_folder', 'Choose the content folder', setContentDir)} /></div>
          </${Field}>
          <${Field} label="Cache folder" help="Textures, map pictures and the shader cache: many files that may take gigabytes. Choose a folder on another drive to keep them off the system drive. Left empty, the settings folder's.">
            <div class="row"><div class="grow"><${Input} value=${cacheDir} placeholder=${b.cache_dir || 'Automatic'} onInput=${setCacheDir} /></div><${Button} icon="folder" label="Browse…" onClick=${() => browse('pick_folder', 'Choose the cache folder', setCacheDir)} /></div>
          </${Field}>
          <div><${Button} kind="primary" icon="check" label="Save" onClick=${saveFolders} /></div>
        </div>
      </${Card}>`}
      <${Card} title="Where things are">
        <dl class="facts" style="grid-template-columns:auto 1fr">
          <dt>${t('OMSI 2')}</dt><dd class="selectable" style="text-align:left">${b.root || '-'}</dd>
          <dt>${t('Content folder (mods)')}</dt><dd class="selectable" style="text-align:left">${b.content_dir || '-'}</dd>
          <dt>${t('Settings and logs')}</dt><dd class="selectable" style="text-align:left">${b.data_dir}</dd>
          <dt>${t('Game program')}</dt><dd class="selectable" style="text-align:left">${b.game || '-'}</dd>
        </dl>
        <div class="row" style="margin-top:14px">
          ${b.content_dir && html`<${Button} small icon="folder" label="Open the content folder" onClick=${() => call('open_path', { path: b.content_dir })} />`}
          <${Button} small icon="folder" label="Open the settings folder" onClick=${() => call('open_path', { path: b.data_dir })} />
        </div>
      </${Card}>
    </div>
  `;
}

function PhoneCopy({ free }) {
  return html`
    <${Notice}>${t('openOMSI plays the content of your own copy of OMSI 2 (Steam or another copy): the game itself is not included.')}</${Notice}>
    <${Card} title="Copy OMSI 2 onto this device">
      <div class="stack">
        <div>${t('openOMSI needs the whole OMSI 2 folder of your computer: the one with Omsi.exe, maps and Vehicles in it.')}</div>
        <${Notice}>${t('On Steam: right-click OMSI 2, then Manage, then Browse local files.')}</${Notice}>
        <dl class="facts" style="grid-template-columns:auto 1fr">
          <dt>${t('OMSI 2 folder')}</dt><dd class="selectable" style="text-align:left">openOMSI/OMSI 2</dd>
          ${free > 0 && html`<dt>${t('Free space')}</dt><dd style="text-align:left">${bytes(free)}</dd>`}
        </dl>
        <b>${t('How to copy it')}</b>
        <div><b>${t('From a computer, with a USB cable')}</b><div class="muted">${t('Connect the phone with a USB cable and choose File transfer on it, then copy the OMSI 2 folder into openOMSI in its internal storage.')}</div></div>
        <div><b>${t('From a USB drive')}</b><div class="muted">${t('Or from an SD card: copy the OMSI 2 folder with a file manager into openOMSI in the internal storage.')}</div></div>
        <div class="muted">${t('Copied? Press Save below: the folder is found by itself. Still not found? It must hold Omsi.exe, maps and Vehicles; a folder elsewhere can be typed in below.')}</div>
        <div class="muted">${t('No computer? Download OMSI 2 with your Steam account below.')}</div>
      </div>
    </${Card}>
  `;
}
