// Dictionaries only supply text for variables already offered by the vehicle.
// Importing one cannot change the selected bus, add options or execute a script.
const normal = (key) => key.replaceAll('\\', '/').toLowerCase();
const record = (v) => v && typeof v === 'object' && !Array.isArray(v);

export function readDictionary(text) {
  const raw = JSON.parse(text.replace(/^\uFEFF/, ''));
  if (!record(raw) || (!raw.global && !raw.vehicles) ||
      ['global', 'vehicles'].some(k => k in raw && !record(raw[k]))) throw new Error('JSON');
  const entries = (obj) => new Map(Object.entries(record(obj) ? obj : {}).map(([k,v]) => [normal(k),v]));
  return { global: entries(raw.global), vehicles: new Map([...entries(raw.vehicles)].map(([k,v]) => [k,entries(v)])) };
}

export function describe(dictionary, bus, variable) {
  const file = normal(bus), folder = file.split('/').at(-2), key = normal(variable.name);
  const out = { label: variable.name, description: '', options: Object.create(null) };
  for (const layer of [dictionary?.global, dictionary?.vehicles.get(folder), dictionary?.vehicles.get(file)]) {
    const e = layer?.get(key);
    if (!record(e)) continue;
    for (const field of ['label', 'description']) {
      if (typeof e[field] === 'string' && e[field].trim()) out[field] = e[field].trim().slice(0, field === 'label' ? 80 : 240);
    }
    if (record(e.options)) for (const [k,v] of Object.entries(e.options)) {
      if (typeof v === 'string' && v.trim()) out.options[k] = v.trim().slice(0, 80);
    }
  }
  return out;
}

// Keep the hit targets separate at the actual size of the preview. The picker
// also lists variables with no geometry, such as script-only settings.
export function pinGroups(pins, width, height) {
  const groups = [];
  for (const [name,[x,y]] of pins) {
    const other = groups.find((p) => Math.hypot((x-p.x)*width,(y-p.y)*height)<32);
    if (other) other.names.push(name);
    else groups.push({x,y,names:[name]});
  }
  return groups;
}

// One dictionary covers the entire fleet. Keep a session copy if storage is
// unavailable or full. Never replace a working dictionary on a failed import.
export function dictionaryStore(storage = () => window.localStorage) {
  const key = 'setvar-dictionary-v1';
  const limit = 2 * 1024 * 1024;
  let current;
  let revision = 0;
  const get = () => {
    if (!current) {
      current = { dictionary: null };
      try {
        const text = storage().getItem(key);
        if (text && text.length <= limit) current.dictionary = readDictionary(text);
      } catch { /* Missing storage or corrupt cached data. */ }
    }
    return current;
  };
  async function load(file) {
    const id = ++revision;
    if (file?.size > limit) return { ...get(), error: 'size' };
    let text, dictionary = null;
    if (file) {
      try { text = await file.text(); }
      catch { return { ...get(), error: 'read' }; }
      if (revision !== id) return get();
      try { dictionary = readDictionary(text); }
      catch { return { ...get(), error: 'format' }; }
    }
    current = { dictionary };
    try {
      if (file) storage().setItem(key, text);
      else storage().removeItem(key);
    } catch { current.temporary = true; }
    return current;
  }
  return { get, load };
}

export const dictionaries = dictionaryStore();
