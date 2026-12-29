import { useState, useEffect, useRef } from '../../vendor/preact-htm.js';
import { t, language } from '../i18n.js';
import { call } from '../api.js';
import { KNOWN, H_GEARS, PAD_ACTION_GROUPS } from './action-names.js';

export { KNOWN, H_GEARS, PAD_ACTION_GROUPS };

function humanize(name) {
  const words = name
    .replace(/([a-z])([A-Z])/g, '$1 $2')
    .replace(/(\d)(\D)|(\D)(\d)/g, (m, a, b, c, d) => (a ? `${a} ${b}` : `${c} ${d}`))
    .split(/[_\-\s./\\]+/)
    .filter((w) => w && !['cp', 'kw', 'bus', 'toggle', 'mouse', 'lod'].includes(w.toLowerCase()))
    .map((w) => (w === w.toUpperCase() ? w : w.toLowerCase()));
  const s = words.join(' ') || name;
  return s ? s[0].toUpperCase() + s.slice(1) : s;
}

const names = { lang: '', labels: new Map(), asked: new Set(), version: 0 };
const listeners = new Set();

export const actionNamesVersion = () => names.version;

function namesNow() {
  if (names.lang !== language()) Object.assign(names, { lang: language(), labels: new Map(), asked: new Set(), version: names.version + 1 });
  return names;
}

export function addActionNames(labels, lang = language()) {
  const n = namesNow();
  if (n.lang !== lang) return;
  for (const [a, label] of Object.entries(labels || {})) if (label) n.labels.set(a.toLowerCase(), label);
  n.version++;
  listeners.forEach((f) => f());
}

export function useActionNames(actions) {
  const [, tick] = useState(0);
  useEffect(() => {
    const f = () => tick((x) => x + 1);
    listeners.add(f);
    return () => listeners.delete(f);
  }, []);
  const lang = language();
  const key = [...new Set((actions || []).filter((a) => a && !KNOWN[a]))].sort().join('\n');
  useEffect(() => {
    const n = namesNow();
    const want = key ? key.split('\n').filter((a) => !n.asked.has(a.toLowerCase())) : [];
    if (!want.length) return;
    want.forEach((a) => n.asked.add(a.toLowerCase()));
    call('keyboard_actions', { lang, actions: want })
      .then((r) => addActionNames(r.labels, lang))
      .catch(() => names.lang === lang && want.forEach((a) => names.asked.delete(a.toLowerCase())));
  }, [key, lang]);
}

export function useKeyCatalog(vehicles, playing) {
  const [cat, setCat] = useState(null);
  const [scan, setScan] = useState(null);
  const [failed, setFailed] = useState(false);
  const wanted = useRef(vehicles);
  wanted.current = vehicles;
  useEffect(() => {
    let alive = true;
    let timer = 0;
    let last = null;
    let misses = 0;
    const lang = language();
    setFailed(false);
    const ask = () =>
      call('keyboard_actions', { lang, vehicles: wanted.current, catalog: true, scan: !playing, have: last?.stamp || '' })
        .then((r) => {
          if (!alive) return;
          misses = 0;
          if (r.options) {
            last = r;
            addActionNames(Object.fromEntries(r.options.map((o) => [o.action, o.label])), lang);
            setCat(r);
          }
          setScan(r.scan);
          if (!r.scan?.complete && !playing) timer = setTimeout(ask, 1000);
        })
        .catch(() => {
          if (!alive) return;
          if (!last) return setFailed(true);
          if (++misses < 5) timer = setTimeout(ask, 3000 * misses);
        });
    ask();
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [playing]);
  return [cat, failed, scan];
}

export function actionText(a) {
  const gear = /^kw_s_(.+)_fest$/.exec(a);
  if (gear) return t('Gear {gear} (H-pattern)', { gear: gear[1] });
  if (KNOWN[a]) return t(KNOWN[a]);
  return namesNow().labels.get((a || '').toLowerCase()) || humanize(a);
}

export function padActions(bindings, devices) {
  const seen = new Map();
  const add = (a) => {
    if (a && !seen.has(a.toLowerCase())) seen.set(a.toLowerCase(), a);
  };
  PAD_ACTION_GROUPS.forEach(([, list]) => list.forEach(add));
  (bindings?.vehicles || []).forEach((b) => add(b.action));
  (devices || []).forEach((d) => d.buttons.forEach(([a]) => add(a)));
  return [...seen.values()];
}
