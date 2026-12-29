// Full-screen Drive editor. Only choose() changes the duty. The showroom
// switches below affect the preview request alone.
import { html, useEffect, useMemo, useRef, useState } from '../vendor/preact-htm.js';
import { inTauri } from './api.js';
import { library } from './dictionary-library.js';
import { DictionaryPanel } from './dictionary-panel.js';
import { t, language } from './i18n.js';
import { choose, selectableVehicles, canPreviewBus } from './data.js';
import { describe, inCategory, thumbnailContext, optionValues } from './setvar-pins.js';
import { icon } from './studio-icons.js';

const categories = [['engine','Engine','engine'],['transmission','Transmission','gear'],
  ['fuel','Fuel','fuel'],['accessories','Accessories','parts']];
const stop = e => e.stopPropagation();
const glyph = name => /wheel|radkappe/i.test(name) ? 'wheel' : /door|tuer/i.test(name) ? 'door'
  : /seat|sitz/i.test(name) ? 'seat' : /display|matrix/i.test(name) ? 'display'
  : /glass|window/i.test(name) ? 'glass' : /light|lamp/i.test(name) ? 'light' : 'parts';
const select = (label, value, options, change) => html`<select aria-label=${label} value=${value}
  onChange=${e => change(e.target.value)}>${options.map(([key,text]) =>
    html`<option key=${key} value=${key}>${text}</option>`)}</select>`;

export function SetvarStudio({ bus, choice, close, preview: Preview }) {
  const [category, group] = useState('accessories');
  const [side, area] = useState('exterior');
  const [all, showAll] = useState(false);
  const [changed, onlyChanged] = useState(false);
  const [query, search] = useState('');
  const [name, selectPart] = useState('');
  const [selection, clicked] = useState(0);
  const [location, locate] = useState(null);
  const angle = useRef(0);
  const [nearby, related] = useState([]);
  const [auto, focus] = useState(true);
  const [fallback, native] = useState(!inTauri);
  const [preview, ready] = useState(null);
  const [revision, rendered] = useState(0);
  const [images, thumbnails] = useState({});
  const host = useRef(), pins = useRef(), point = useRef();
  const [dots, showDots] = useState(true);
  const [spin, rotate] = useState(false);
  // A new request also resets a manually moved camera on a repeated click.
  const [camera, requestView] = useState(null);
  const view = camera?.id || 'studio-home';
  const [night, dark] = useState(false);
  const [doors, openDoors] = useState(false);
  const [lights, light] = useState(false);
  const [menu, setMenu] = useState(false);
  const [collection, update] = useState(() => library.open(language()));
  const { dictionary } = collection;
  const key = 'studio-presets:' + JSON.stringify([bus.file, choice.paint]);
  const values = choice.setvars || {};
  const variables = useMemo(() => (bus.variables || []).filter(v => !v.onboard_computer), [bus]);
  const entries = useMemo(() => new Map(variables.map(v => [v.name, describe(dictionary, bus.file, v, preview?.inside(v.name))])), [dictionary, variables, preview, revision]);
  const current = entries.get(name);
  const variable = variables.find(v => v.name === name);
  const options = variable && optionValues(variable.values, preview?.options(name));
  const edited = n => Object.hasOwn(values,n);
  const label = n => edited(n) ? entries.get(n).options[values[n]] || values[n] : t('Automatic');
  const rows = variables.filter(v => {
    const e = entries.get(v.name);
    if (changed && !edited(v.name)) return false;
    if (!all && !inCategory(e, category, side)) return false;
    return [v.name,e.label,e.description].join(' ').toLowerCase().includes(query.trim().toLowerCase());
  });
  const pick = (names, position) => {
    point.current = position;
    clicked(x => x + 1);
    const next = names[(names.indexOf(name)+1)%names.length];
    const e = entries.get(next);
    if (!e) return;
    rotate(false);
    group(e.category);
    if (e.side) area(e.side);
    selectPart(next);
    related(names);
  };
  const back = () => { selectPart(''); related([]); };
  const switchGroup = id => { group(id); showAll(false); search(''); back(); };
  const setPart = value => {
    if ((values[name] ?? '') === value) return;
    const next = {...values};
    if (value === '') delete next[name];
    else next[name] = value;
    choose({setvars:next});
  };
  const restore = preset => {
    const next = {...values};
    for (const v of variables) {
      const n = v.name;
      delete next[n];
      if (preset && Object.hasOwn(preset,n) && typeof preset[n] === 'string' && Number.isFinite(Number(preset[n]))) next[n] = preset[n];
    }
    choose({setvars:next});
    setMenu(false);
  };
  const fleet = useMemo(() => selectableVehicles(choice), [choice.lan_server, choice.lan_mode, bus]);
  const makers = [...new Set(fleet.map(v => v.manufacturer))];
  const changeBus = file => {
    if (file && file !== bus.file) choose({bus:file, paint:'', number:'', hof_manual:false});
  };
  const paints = [['',bus.default_paint || t('Standard')], ...bus.paints.map(p => [p,p])];
  const index = Math.max(0,paints.findIndex(([p]) => p === choice.paint));
  const step = n => choose({paint:paints[(index+n+paints.length)%paints.length][0]});
  const allowed = canPreviewBus(bus,choice.paint);
  const settings = JSON.stringify(values);
  useEffect(() => {
    if (preview && camera && !fallback && allowed) preview.turn(camera.id);
  }, [preview, camera, fallback, allowed]);
  useEffect(() => {
    if (fallback || !allowed) return;
    const controller = new AbortController();
    const {signal} = controller;
    import('./studio/preview.js').then(module => {
      if (!signal.aborted) return module.load(host.current, pins.current, bus, () => rotate(false), signal);
    }).then(session => {
      if (!signal.aborted) ready(session);
    }).catch(error => {
      if (!signal.aborted) { console.warn('Using the native showroom', error); native(true); }
    });
    return () => { controller.abort(); ready(null); rendered(0); thumbnails({}); };
  }, [bus.file, fallback, allowed]);
  useEffect(() => {
    if (!preview || fallback || !allowed) return;
    let valid = true;
    preview.update(choice.paint, values, lights).then(version => {
      if (valid && version) rendered({ paint: choice.paint, values, lights });
    }).catch(error => {
      if (valid) { console.warn('Using the native showroom', error); native(true); }
    });
    return () => { valid = false; };
  }, [preview, choice.paint, settings, lights, fallback, allowed]);
  useEffect(() => {
    if (preview && allowed && !fallback) preview.controls(doors, night, spin);
  }, [preview, doors, night, spin, fallback, allowed]);
  useEffect(() => {
    if (!preview || !revision || fallback || !allowed) return;
    angle.current = 0;
    locate(preview.select(name, point.current, auto));
    point.current = null;
  }, [preview, !!revision, name, selection, auto, fallback, allowed]);
  useEffect(() => {
    if (!preview || !revision || fallback || !allowed) return;
    const pins = new Map([...entries].filter(([n,e]) =>
      (all || e.category === 'accessories') && (!changed || edited(n)) &&
      [n,e.label,e.description].join(' ').toLowerCase().includes(query.trim().toLowerCase())));
    preview.pins(pins, dots && !name && category === 'accessories', values, pick, all);
  }, [preview, revision, name, selection, auto, dots, view, entries, fallback, allowed, category, query, changed, all]);
  const jump = step => {
    const {points,index} = location;
    point.current = points[(index + step + points.length) % points.length];
    rotate(false);
    clicked(x => x + 1);
  };
  const pictures = revision && thumbnailContext(revision, name);
  useEffect(() => {
    thumbnails({});
    if (!preview || !revision || fallback || !allowed) return;
    if (!variable) return preview.cancelPictures();
    let valid = true;
    preview.thumbnails(name, options.map(x => x.value), (value, src) => {
      if (valid) thumbnails(prev => ({...prev, [value]:src}));
    }).catch(error => console.warn('Option preview unavailable', error));
    return () => { valid = false; };
  }, [preview, name, selection, pictures, night, doors, fallback, allowed]);

  const previewVars = {...values};
  if (doors) for (let i=0;i<8;i++) previewVars['door_'+i] = '1';
  if (lights) for (const n of ['lights_stand','lights_abbl','lights_innen','lights_innen_hell']) previewVars[n] = '1';
  const look = {bus:bus.file, paint:choice.paint, setvars:previewVars, map:choice.map,
    weather:choice.weather, time:choice.time, date:choice.date};
  const tools = (turn, now, available) => html`<div class="ss-hud" onPointerDown=${stop} onWheel=${stop}>
    <div class="ss-caption"><b>${bus.name}</b><span>${paints[index][1]}</span></div>
    <div class="ss-views">
      <nav>${[['studio-home','Outside view'],['studio-rear','Rear view'],['studio-roof','Roof view'],
        ['passenger','Passenger view'],['driver',"Driver's view"]].map(([id,text]) =>
        html`<button aria-pressed=${id === view} disabled=${!id.startsWith('studio-') && !available.includes(id)}
          onClick=${() => turn(id)}>${t(text)}</button>`)}</nav>
      <nav>
        <button aria-pressed=${doors} onClick=${() => openDoors(!doors)}>${icon('door')}${t('Doors')}</button>
        <button aria-pressed=${lights} onClick=${() => light(!lights)}>${icon('light')}${t('Headlights')}</button>
        <button aria-pressed=${night} onClick=${() => dark(!night)}>${icon('moon')}${t('Night')}</button>
      </nav>
    </div>
    <div class="ss-foot">
      <span>${icon('mouse')}${t('Drag to turn, scroll to zoom')}</span>
      <nav>
        ${!fallback && html`<button aria-pressed=${auto} onClick=${() => focus(!auto)}>${icon('focus')}${t('Auto focus')}</button>`}
        <button aria-pressed=${dots} onClick=${() => showDots(!dots)}>${icon('pin')}${t('Show pins')}</button>
        <button onClick=${() => turn('studio-home')}>${icon('home')}${t('Reset view')}</button>
        <button aria-pressed=${spin} disabled=${now !== 'outside'} onClick=${() => rotate(!spin)}>${icon('rotate')}${t('Rotate bus')}</button>
      </nav>
    </div>
  </div>`;
  const onView = id => {
    rotate(false);
    requestView({id});
    if (!current && category === 'accessories') area(id.startsWith('studio-') ? 'exterior' : 'interior');
  };
  const studio = {name, entries, pick, tools, spin, dots, night, camera, onView, stop:() => rotate(false)};
  return html`<div class="ss" onKeyDown=${e => {
    if (e.key === 'Escape' && (menu || current)) { e.stopPropagation(); if (menu) setMenu(false); else back(); }
  }}>
    <header>
      <strong>${icon('bus')}Setvars</strong>
      ${select(t('Manufacturer'),bus.manufacturer,makers.map(m => [m,m]),m => changeBus(fleet.find(v => v.manufacturer === m)?.file))}
      ${select(t('Bus'),bus.file,fleet.filter(v => v.manufacturer === bus.manufacturer).map(v => [v.file,v.name]),changeBus)}
      <div class="ss-paint">
        <button aria-label=${t('Preview previous livery')} disabled=${paints.length < 2} onClick=${() => step(-1)}>${icon('left')}</button>
        ${select(t('Livery'),choice.paint,paints,paint => choose({paint}))}
        <button aria-label=${t('Preview next livery')} disabled=${paints.length < 2} onClick=${() => step(1)}>${icon('right')}</button>
      </div>
      <button class="ss-dictionaries" aria-expanded=${menu === 'dictionary'} onClick=${() => setMenu(menu === 'dictionary' ? false : 'dictionary')}>${t('Dictionaries')}</button>
      <button aria-expanded=${menu === true} onClick=${() => setMenu(menu === true ? false : true)}>${icon('preset')}${t('Setvar presets')}</button>
      <button class="ss-primary" onClick=${close}>${icon('check')}${t('Done')}</button>
    </header>
    <aside>
      <nav class="ss-cats">${categories.map(([id,text,i]) => html`<button aria-pressed=${category === id}
        onClick=${() => switchGroup(id)}>${icon(i)}${t(text)}</button>`)}</nav>
      <div class="ss-heading">
        ${current && html`<button onClick=${back}>${icon('left')}${t('Back')}</button>`}
        <b>${t(categories.find(([id]) => id === category)[1])}</b>
        ${current && !fallback && location?.points.length ? html`
          ${location.points.length > 1 && html`
            <button onClick=${() => jump(-1)} aria-label=${t('Previous')}>${icon('left')}</button>
            <span>${location.index+1}/${location.points.length}</span>
            <button onClick=${() => jump(1)} aria-label=${t('Next')}>${icon('right')}</button>`}
          <button title=${t('Rotate')} onClick=${() => {
            rotate(false);
            const angles = [0,.46,-.46,.87,-.87];
            angle.current = (angle.current + 1) % angles.length;
            preview.angle(angles[angle.current]);
          }}>${icon('rotate')}</button>` : html`<span>${current ? t('Options') : rows.length}</span>`}
        <button class="ss-info" title=${bus.file} onClick=${() => setMenu(!menu)}>${icon('info')}</button>
      </div>
      ${current ? html`<${Details} key=${name} images=${images} entry=${current} variable=${variable} options=${options} value=${values[name] ?? ''}
        setPart=${setPart} related=${nearby.length > 1 && select(t('Options'),name,nearby.map(n => [n,entries.get(n)?.label || n]),n => {
          point.current = preview?.position();
          selectPart(n);
        })} />`
      : html`<div class="ss-filters">
        ${category === 'accessories' && html`<nav>${[['exterior','Exterior'],['interior','Interior']].map(([id,text]) =>
          html`<button aria-pressed=${side === id && !all} onClick=${() => { showAll(false); onView(id === 'interior' ? 'passenger' : 'studio-home'); }}>${t(text)}</button>`)}</nav>`}
        <label class="ss-search">${icon('search')}<input type="search" placeholder=${t('Search')} value=${query} onInput=${e => search(e.target.value)} /></label>
        <div><label><input type="checkbox" checked=${changed} onChange=${() => onlyChanged(!changed)} />${t('Changed')}</label>
        <label><input type="checkbox" checked=${all} onChange=${() => showAll(!all)} />${t('All')}</label></div>
      </div>
      <div class="ss-list">
        ${!rows.length && html`<p>${t('No matching settings')}</p>`}
        ${rows.map(v => html`<button key=${v.name} class=${edited(v.name)?'modified':''} title=${v.name} onClick=${() => pick([v.name])}>
          ${icon(glyph(v.name))}<span><b>${entries.get(v.name).label}</b><small>${label(v.name)}</small></span>${icon('right')}</button>`)}
      </div>`}
      <footer><button onClick=${() => restore(null)}>${icon('undo')}${t('Reset to defaults')}</button>
        <button onClick=${() => setMenu(true)}>${icon('save')}${t('Save preset')}</button></footer>
    </aside>
    <section class="ss-stage">
      ${!allowed ? t('Server bus: preview is available after verified download')
        : fallback ? html`<${Preview} expanded studio=${studio} variables=${variables} look=${look} />`
        : html`<div class="ss-webgl" ref=${host}></div><div class="ss-pins" ref=${pins}></div>
          ${!revision && html`<div class="ss-loading">${t('Preparing the preview…')}</div>`}
          ${tools(onView, view.startsWith('studio-') ? 'outside' : view, ['driver','passenger'])}`}
    </section>
    ${menu === 'dictionary' && html`<div class="ss-menu ss-library">
      <div><b>${t('Dictionaries')}</b><button aria-label=${t('Close')} onClick=${() => setMenu(false)}>${icon('close')}</button></div>
      <${DictionaryPanel} key=${collection.preference} state=${collection} update=${update} />
    </div>`}
    ${menu === true && html`<${PresetMenu} key=${key} storageKey=${key} bus=${bus} paint=${paints[index][1]}
      variables=${variables} values=${values} restore=${restore} setMenu=${setMenu} />`}
  </div>`;
}

function Details({entry,variable,value,setPart,related,images,options:list}) {
  const [custom, edit] = useState('');
  const number = custom.trim().replace(',', '.');
  return html`<div class="ss-detail">
    ${related}
    <h3>${entry.label}</h3>
    <small>${variable.name}</small>
    ${entry.description && html`<p>${entry.description}</p>`}
    <div class="ss-options">
      ${list.map(x => html`<button key=${x.value} aria-pressed=${value === x.value} onClick=${() => setPart(x.value)}>
        ${images[x.value] && html`<img src=${images[x.value]} alt="" />`}
        <b>${entry.options[x.value] || x.paints.slice(0,2).join(', ') || x.value}</b>
        <small>${variable.name} · ${x.value}</small>${value === x.value && icon('check')}
      </button>`)}
    </div>
    <div class="ss-custom">
      <input placeholder=${value || t('Custom')} value=${custom} onInput=${e => edit(e.target.value)} />
      <button disabled=${!number || !Number.isFinite(Number(number))} onClick=${() => {setPart(String(Number(number))); edit('');}}>${t('OK')}</button>
      <button aria-pressed=${value === ''} onClick=${() => setPart('')}>${t('Automatic')}</button>
    </div>
  </div>`;
}

// Remount just the menu on a livery change so reads and writes always share a key.
function PresetMenu({storageKey, bus, paint, variables, values, restore, setMenu}) {
  const [title, setTitle] = useState('');
  const read = () => {
    try {
      const raw = localStorage.getItem(storageKey);
      if (raw === null) return [];
      const list = JSON.parse(raw);
      const names = new Set();
      if (!Array.isArray(list)) return null;
      for (const p of list) {
        if (typeof p?.name !== 'string' || names.has(p.name) || !p.values ||
            typeof p.values !== 'object' || Array.isArray(p.values)) return null;
        names.add(p.name);
      }
      return list;
    } catch { return null; }
  };
  const [presets, save] = useState(read);
  const [storageError, warn] = useState(false);
  const [busy, writing] = useState(false);
  const store = async (name, selection) => {
    if (!name || busy || !presets) return;
    const update = () => {
      const latest = read();
      if (!latest) { warn(true); return; }
      // Keep unrelated edits from other windows. Require a fresh click if
      // someone else changed this very preset since the menu was opened.
      const previous = list => JSON.stringify(list.find(p => p.name === name));
      if (previous(latest) !== previous(presets)) {
        save(latest);
        warn(true);
        return;
      }
      const next = latest.filter(p => p.name !== name);
      if (selection) next.unshift({name, values:selection});
      localStorage.setItem(storageKey, JSON.stringify(next));
      save(next);
      if (selection) setTitle('');
      warn(false);
    };
    writing(true);
    try {
      if (navigator.locks) await navigator.locks.request(storageKey, update);
      else update();
    } catch { warn(true); }
    finally { writing(false); }
  };
  const savePreset = () => store(title.trim(), Object.fromEntries(
    variables.filter(v => Object.hasOwn(values,v.name)).map(v => [v.name,values[v.name]])));
  return html`<div class="ss-menu">
      <div><b>${t('Setvar presets')}</b><button aria-label=${t('Close')} onClick=${() => setMenu(false)}>${icon('close')}</button></div>
      <small>${bus.name} · ${paint}</small>
      <div><input disabled=${busy} value=${title} maxlength="80" placeholder=${t('Name')} onInput=${e => setTitle(e.target.value)} />
        <button disabled=${!presets || busy || !title.trim()} onClick=${savePreset}>${t(presets?.some(p => p.name === title.trim()) ? 'Replace' : 'Save')}</button></div>
      ${presets?.map(p => html`<div><button onClick=${() => restore(p.values)}>${p.name}</button>
        <button disabled=${busy} onClick=${() => store(p.name)}>${t('Delete')}</button></div>`)}
      <hr/>
      <div><button onClick=${() => setMenu('dictionary')}>${t('Dictionaries')} · ${t('Import')} JSON</button></div>
      ${(!presets || storageError) && html`<p role="alert">${t('Not saved')}</p>`}
    </div>`;
}
