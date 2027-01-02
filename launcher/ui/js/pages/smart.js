// The optional AI (a tab of Settings): where its model runs, the models to download, an online
// service and its key, and what it may do for the traffic and the passengers. The commands are
// `omsi-launcher-api`'s `llm`; nothing is downloaded before the player has said yes to its size.

import { html, useEffect, useRef, useState } from '../../vendor/preact-htm.js';
import { toast } from '../store.js';
import { t } from '../i18n.js';
import { call } from '../api.js';
import { Button, Card, Field, Input, Segmented, Select, Slider, Spinner, Tag, Toggle, useConfirm } from '../ui.js';
import { BUSY, changed, downloading, fitTag, gigabytes, installed, withService, withSource } from './smart-model.js';

const LEVELS = [['low', 'Low'], ['normal', 'Normal'], ['high', 'High']];
const failed = (e) => toast(t(String(e.message || e)), 'error');

function Loading({ item }) {
  const p = item.progress;
  if (!p || ['absent', 'done'].includes(p.state)) return null;
  return html`<div class="stack" style="gap:6px">
    <div class="progress"><div style=${`width:${p.total ? (100 * p.bytes) / p.total : 0}%`}></div></div>
    <div class="muted small">${p.error ? t(p.error) : `${gigabytes(p.bytes)} / ${gigabytes(p.total)}`}</div>
  </div>`;
}

function Downloadable({ item, name, about, act }) {
  const state = item.progress?.state;
  const fit = fitTag(item.fit);
  return html`<div class="stack" style="gap:8px">
    <div class="row" style="flex-wrap:wrap">
      <div class="grow" style="min-width:200px"><b>${name}</b><div class="muted small">${about}</div></div>
      ${fit && html`<${Tag} kind=${fit[0]}>${t(fit[1])}</${Tag}>`}
      ${state === 'done' && html`<${Tag} kind="ok">${t('Installed')}</${Tag}>`}
      ${state === 'checking' && html`<${Spinner} />`}
      ${state === 'running' && html`<${Button} small label="Pause" onClick=${() => act('pause', item)} />`}
      ${state === 'absent' && html`<${Button} small label=${t('Download {size}', { size: gigabytes(item.size) })} onClick=${() => act('download', item, name)} />`}
      ${['paused', 'failed'].includes(state) && html`<${Button} small label="Resume" onClick=${() => act('resume', item)} />`}
      ${state !== 'absent' && html`<${Button} small kind="ghost" icon="trash" title=${BUSY.includes(state) ? 'Cancel' : 'Delete'} onClick=${() => act('remove', item, name)} />`}
    </div>
    <${Loading} item=${item} />
  </div>`;
}

function LocalModels({ st, put, act }) {
  const { local, machine, config } = st;
  const ready = installed(local);
  const memory = machine.ram ? `${t('Memory')}: ${gigabytes(machine.ram)}` : '';
  const card = machine.gpu ? `${t('Graphics card')}: ${machine.gpu}${machine.vram ? ` (${gigabytes(machine.vram)})` : ''}` : '';
  return html`<${Card} title="On this computer" hint="Nothing leaves your computer. The model shares the processor, the graphics card and the memory with the game.">
    <div class="stack">
      <div class="muted small">${[card, memory, `${machine.cores} × CPU`].filter(Boolean).join(', ')}</div>
      <${Downloadable} item=${{ ...local.engine, id: 'engine' }} name=${t('AI engine')} about=${`llama.cpp ${local.engine.version}, ${local.engine.licence}`} act=${act} />
      ${local.models.map((m) => html`<${Downloadable} key=${m.id} item=${m} name=${m.name} about=${`${m.publisher}, ${m.licence}, ${t('Memory')}: ${gigabytes(m.memory)}`} act=${act} />`)}
      <div class="muted small">${t('Your own models: put their .gguf files into {folder}', { folder: local.folder })}</div>
      <div class="grid-2">
        <${Field} label="Model"><${Select} raw value=${config.local.model} options=${ready} placeholder="Choose…" onChange=${(v) => put('local.model', v)} /></${Field}>
        <${Slider} label="Processor threads" value=${config.local.threads} min=${0} max=${Math.max(1, machine.cores - 1)} step=${1} format=${(v) => (v ? v : t('Automatic'))} onChange=${(v) => put('local.threads', v)} />
      </div>
      <${Toggle} label="Use the graphics card" checked=${config.local.gpu} onChange=${(v) => put('local.gpu', v)} />
    </div>
  </${Card}>`;
}

function Service({ st, put, save, setSt }) {
  const { config, services, key } = st;
  const chosen = services.find((s) => s.id === config.external.provider);
  const [typed, setTyped] = useState('');
  const [models, setModels] = useState([]);
  const run = (cmd, args) => call(cmd, args).then(setSt).then(() => setTyped(''), failed);
  const list = () => call('llm_models').then(setModels, failed);
  return html`<${Card} title="Online service" hint="What happens around your bus and what you say to the passengers is sent to this service. It may charge you for each request.">
    <div class="stack">
      <div class="grid-2">
        <${Field} label="Service"><${Select} raw value=${config.external.provider} options=${services.map((s) => [s.id, s.name])} onChange=${(v) => (setModels([]), save(withService(config, v)))} /></${Field}>
        <${Field} label="Address"><${Input} value=${config.external.endpoint} placeholder=${chosen.endpoint} maxlength="300" onInput=${(v) => put('external.endpoint', v)} /></${Field}>
      </div>
      <${Field} label="API key" help=${key === 'private_file' ? 'The key is kept in a file that only you can read. It is not encrypted.' : key ? 'The key is kept by the password store of your system.' : ''}>
        <div class="row">
          <${Input} type="password" autocomplete="off" value=${typed} placeholder=${key ? '••••••••' : ''} onInput=${setTyped} />
          <${Button} label="Save" disabled=${!typed.trim()} onClick=${() => run('llm_key_save', { key: typed })} />
          ${key && html`<${Button} kind="ghost" icon="trash" title="Delete" onClick=${() => run('llm_key_clear')} />`}
        </div>
      </${Field}>
      <${Field} label="Model">
        <div class="row">
          <${Input} value=${config.external.model} maxlength="200" onInput=${(v) => put('external.model', v)} />
          <${Button} icon="refresh" title="Refresh" onClick=${list} />
        </div>
      </${Field}>
      ${models.length > 0 && html`<${Select} raw value=${config.external.model} options=${models.map((m) => [m, m])} placeholder="Choose…" onChange=${(v) => put('external.model', v)} />`}
    </div>
  </${Card}>`;
}

function OwnModel({ st, path, value, put }) {
  if (st.config.source === 'external') {
    return html`<${Field} label="Model"><${Input} value=${value} placeholder="Same as above" maxlength="200" onInput=${(v) => put(path, v)} /></${Field}>`;
  }
  return html`<${Field} label="Model"><${Select} raw value=${value} options=${[['', t('Same as above')], ...installed(st.local)]} onChange=${(v) => put(path, v)} /></${Field}>`;
}

export function SmartPage() {
  const [st, setSt] = useState(null);
  const [testing, setTesting] = useState('');
  const [ask, dialog] = useConfirm();
  const later = useRef();
  const read = () => call('llm_state').then((fresh) => setSt((old) => (later.current ? { ...fresh, config: old.config } : fresh)), failed);
  useEffect(() => {
    read();
    return () => later.current?.now();
  }, []);
  const busy = downloading(st?.local);
  useEffect(() => {
    if (!busy) return;
    const timer = setInterval(read, 700);
    return () => clearInterval(timer);
  }, [busy]);
  if (!st) return html`<${Spinner} />`;
  const { config, local } = st;
  const save = (next) => {
    setSt((old) => ({ ...old, config: next }));
    clearTimeout(later.current?.timer);
    const now = () => {
      clearTimeout(later.current?.timer);
      later.current = null;
      return call('llm_save', { config: next }).then((fresh) => later.current || setSt(fresh), failed);
    };
    later.current = { now, timer: setTimeout(now, 400) };
  };
  const put = (path, value) => save(changed(config, path, value));
  const act = async (what, item, name) => {
    if (what === 'download' && !(await ask({ title: t('Download {name}?', { name }), text: [`${gigabytes(item.size)}. ` + t('The download can be paused, and deleted again at any time.')], yes: t('Download {size}', { size: gigabytes(item.size) }) }))) return;
    if (what === 'remove' && !(await ask({ title: t('Remove {name}?', { name }), text: [], yes: 'Delete', danger: true }))) return;
    await call(what === 'resume' ? 'llm_download' : 'llm_' + what, { id: item.id }).catch(failed);
    read();
  };
  const test = async (passengers) => {
    setTesting(passengers ? 'passengers' : 'vehicles');
    await later.current?.now();
    await call('llm_test', { passengers }).then((r) => toast(t('Answer after {seconds} s: {line}', { seconds: (r.ms / 1000).toFixed(1), line: r.line }), 'ok'), failed);
    setTesting('');
  };
  const testButton = (passengers) => html`<${Button} label="Test the connection" disabled=${!!testing} onClick=${() => test(passengers)} />`;
  const { vehicles, passengers, generation } = config;
  return html`<div class="stack smart-page">
    <${Card} title="Artificial intelligence" hint="A language model advises AI drivers and writes what passengers say. It is optional: while it is off, or does not answer, the game plays as ever. Made by BecabDev with love.">
      <div class="stack">
        <${Toggle} label="Use a language model" checked=${config.enabled} onChange=${(v) => put('enabled', v)} />
        ${local ? html`<${Segmented} value=${config.source} options=${[['local', 'On this computer'], ['external', 'Online service']]} onChange=${(v) => save(withSource(config, v))} />` : config.source === 'local' && html`<${Button} label="Online service" onClick=${() => save(withSource(config, 'external'))} />`}
      </div>
    </${Card}>
    ${config.source === 'external' ? html`<${Service} st=${st} put=${put} save=${save} setSt=${setSt} />` : local && html`<${LocalModels} st=${st} put=${put} act=${act} />`}
    <${Card} title="Smart AI vehicles" hint="The model proposes, and the simulation decides: distances, lights and right of way always come first." actions=${testButton(false)}>
      <div class="stack">
        <${Toggle} label="On" checked=${vehicles.enabled} onChange=${(v) => put('vehicles.enabled', v)} />
        <div class="grid-2">
          <${OwnModel} st=${st} path="vehicles.model" value=${vehicles.model} put=${put} />
          <${Field} label="What a driver is told"><${Segmented} value=${vehicles.detail} options=${LEVELS} onChange=${(v) => put('vehicles.detail', v)} /></${Field}>
          <${Slider} label="Seconds between two questions of a vehicle" value=${vehicles.interval_s} min=${1} max=${30} step=${1} onChange=${(v) => put('vehicles.interval_s', v)} />
          <${Slider} label="Vehicles that ask" value=${vehicles.cars} min=${1} max=${24} step=${1} onChange=${(v) => put('vehicles.cars', v)} />
          <${Slider} label="Requests at the same time" value=${vehicles.max_requests} min=${1} max=${8} step=${1} onChange=${(v) => put('vehicles.max_requests', v)} />
        </div>
      </div>
    </${Card}>
    <${Card} title="Smart passengers" hint="They react to delays, hard braking and your announcements, and talk to each other. Speak to them from the pause menu." actions=${testButton(true)}>
      <div class="stack">
        <${Toggle} label="On" checked=${passengers.enabled} onChange=${(v) => put('passengers.enabled', v)} />
        <div class="grid-2">
          <${OwnModel} st=${st} path="passengers.model" value=${passengers.model} put=${put} />
          <${Field} label="Strength of personality"><${Segmented} value=${passengers.personality} options=${LEVELS} onChange=${(v) => put('passengers.personality', v)} /></${Field}>
          <${Slider} label="Seconds between two conversations" value=${passengers.interval_s} min=${5} max=${300} step=${5} onChange=${(v) => put('passengers.interval_s', v)} />
          <${Slider} label="Lines a passenger remembers" value=${passengers.memory} min=${0} max=${12} step=${1} onChange=${(v) => put('passengers.memory', v)} />
          <${Slider} label="Requests at the same time" value=${passengers.max_requests} min=${1} max=${8} step=${1} onChange=${(v) => put('passengers.max_requests', v)} />
        </div>
      </div>
    </${Card}>
    <${Card} title="Details">
      <div class="grid-3">
        <${Slider} label="Creativity" value=${generation.temperature} min=${0} max=${1.5} step=${0.1} format=${(v) => v.toFixed(1)} onChange=${(v) => put('generation.temperature', v)} />
        <${Slider} label="Longest answer (tokens)" value=${generation.max_tokens} min=${48} max=${1024} step=${16} onChange=${(v) => put('generation.max_tokens', v)} />
        <${Slider} label="Longest wait (seconds)" value=${generation.timeout_s} min=${3} max=${120} step=${1} onChange=${(v) => put('generation.timeout_s', v)} />
      </div>
    </${Card}>
    ${dialog}
  </div>`;
}
