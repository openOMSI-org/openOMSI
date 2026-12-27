// PBR maps for a map or a bus (the Mods page): the game makes normal and roughness maps, and
// sharper textures, into a mod folder of their own (`Mods/PBR - <name>`), used from the
// game's next start. See crates/omsi-launcher-api/src/pbr.rs.
import { html, useState, useEffect } from '../../vendor/preact-htm.js';
import { useStore, toast } from '../store.js';
import { t, bytes } from '../i18n.js';
import { call } from '../api.js';
import { Button, Card, Segmented, Select, Spinner, Notice, useConfirm } from '../ui.js';

const SIZES = [['', 'Automatic'], ['1024', '1024 px'], ['2048', '2048 px'], ['4096', '4096 px']];

const last = (p) => String(p || '').replace(/\\/g, '/').split('/').filter(Boolean).pop() || p;

/** The buses, one per folder (a run is for the folder: every bus and paint in it). */
function busFolders(vehicles) {
  const seen = new Map();
  for (const v of vehicles || []) {
    const f = v.folder || v.file.replace(/\\/g, '/').split('/').slice(0, 2).join('/');
    if (!seen.has(f)) seen.set(f, [v.file, `${last(f)} - ${[v.manufacturer, v.name].filter(Boolean).join(' ')}`]);
  }
  return [...seen.values()].sort((a, b) => a[1].localeCompare(b[1]));
}

export function PbrCard() {
  const s = useStore();
  const [st, setSt] = useState(null);
  const [kind, setKind] = useState('map');
  const [target, setTarget] = useState({ map: '', vehicle: '' });
  const [size, setSize] = useState('');
  const [quality, setQuality] = useState('fast');
  const [busy, setBusy] = useState(false);
  const [ask, confirm] = useConfirm();
  const running = st?.job?.state === 'running';
  useEffect(() => {
    let gone = false;
    const load = () => call('pbr_status').then((x) => !gone && setSt(x)).catch(() => !gone && setSt({}));
    load();
    const every = setInterval(load, running ? 1500 : 8000);
    return () => {
      gone = true;
      clearInterval(every);
    };
  }, [running]);
  const act = async (cmd, args) => {
    setBusy(true);
    try {
      setSt(await call(cmd, args));
    } catch (e) {
      toast(t(e.message), 'error');
    }
    setBusy(false);
  };
  const options = kind === 'map' ? (s.maps || []).map((m) => [m.file, m.friendly || m.name || last(m.file.replace(/\/global\.cfg$/i, ''))]).sort((a, b) => a[1].localeCompare(b[1])) : busFolders(s.vehicles);
  const chosen = target[kind];
  const make = () => act('pbr_make', { kind, target: chosen, size: size ? Number(size) : null, fine: !!st?.fine && quality === 'best' });
  const remove = async (f) => {
    const ok = await ask({ title: 'Delete these PBR maps?', text: [t('{name} ({size}) is deleted; the textures go back to how they were at the next start of the game.', { name: f.name, size: bytes(f.bytes) })], yes: 'Delete', danger: true });
    if (ok) act('pbr_remove', { name: f.name });
  };
  const job = st?.job;
  const pct = job?.total ? (100 * job.done) / job.total : 0;
  return html`<${Card} title="PBR maps">
    ${confirm}
    <div class="stack">
      <p class="muted small" style="margin:0">${t('Makes relief (normal) and roughness maps for the textures of a map or a bus, and sharper textures up to four times the size, on this computer. They go into a mod folder of their own and are used from the next start of the game. Buses get no relief, only their sharper textures and roughness.')}</p>
      ${st && !st.models && html`<${Notice} kind="warn">${t('The PBRify models are not here (they come with openOMSI for Windows x64; elsewhere, a pbr-models folder beside the game): the maps are made the simple way, without AI and without sharper textures.')}</${Notice}>`}
      <${Segmented} full value=${kind} options=${[['map', 'Map'], ['vehicle', 'Bus']]} onChange=${setKind} />
      <${Select} raw value=${chosen} options=${options} placeholder=${kind === 'map' ? 'Choose a map' : 'Choose a bus'} disabled=${running} onChange=${(v) => setTarget({ ...target, [kind]: v })} />
      <div class="field"><span class="label">${t('Largest texture')}</span>
        <${Select} value=${size} options=${SIZES} disabled=${running} onChange=${setSize} />
        <span class="muted small">${t('Automatic: 4096 px for a bus and for roads and paths, 2048 px for buildings and objects. A large map at 4096 px can take 5 GB and more on the disk and in the graphics card.')}</span>
      </div>
      ${st?.fine && html`<div class="field"><span class="label">${t('Sharper textures')}</span>
        <${Segmented} full value=${quality} options=${[['fast', 'Fast'], ['best', 'Best']]} onChange=${setQuality} />
        <span class="muted small">${t('Best: truer stone, brick and window frames, but slow - a large map takes a few hours on the graphics card. Fast: about twenty times quicker, with blotchier walls.')}</span>
      </div>`}
      ${running
        ? html`<div class="grid-2"><${Button} kind="primary" disabled label="Making maps..." /><${Button} icon="x" label="Cancel" disabled=${busy} onClick=${() => act('pbr_cancel')} /></div>`
        : html`<${Button} kind="primary" icon="star" label="Make PBR maps" disabled=${busy || !st || !chosen || st.game === false} onClick=${make} />`}
      ${job && html`<div class="stack" style="gap:4px">
        <div class="small"><b>${last(job.target.replace(/\/global\.cfg$/i, ''))}</b> - ${t({ running: 'Running', done: 'Done', failed: 'Failed', cancelled: 'Cancelled' }[job.state] || job.state)}${job.total ? ` - ${t('{done} of {total} textures', { done: job.done, total: job.total })}` : ''} - ${Math.round(job.seconds)} s</div>
        ${running && html`<div class="progress"><div style=${`width:${pct.toFixed(1)}%`}></div></div>`}
        ${running && !job.total && html`<div class="row muted small"><${Spinner} /> ${t('Listing the textures...')}</div>`}
        ${job.message && !running && html`<div class=${'small selectable ' + (job.state === 'failed' ? '' : 'muted')} style=${job.state === 'failed' ? 'color:var(--danger)' : ''}>${job.message}</div>`}
        ${job.state === 'cancelled' && html`<div class="muted small">${t('What was made so far is kept: making them again goes on from there.')}</div>`}
      </div>`}
      ${st?.folders?.length > 0 && html`<div class="list" style="margin:0 -8px">
        ${st.folders.map((f) => html`<div class="list-item">
          <div class="grow" style="min-width:0">
            <div class="title ellipsis">${f.name}</div>
            <div class="sub">${[t(f.kind === 'vehicle' ? 'Bus' : 'Map'), t('{n} files', { n: f.files }), bytes(f.bytes), f.ai ? 'PBRify' : t('simple')].join(' - ')}</div>
          </div>
          <${Button} small kind="ghost" icon="folder" title="Open" onClick=${() => call('open_path', { path: f.path }).catch((e) => toast(t(e.message), 'error'))} />
          <${Button} small kind="ghost" icon="trash" title="Delete these PBR maps (asks first)" disabled=${busy || running} onClick=${() => remove(f)} />
        </div>`)}
      </div>`}
    </div>
  </${Card}>`;
}
