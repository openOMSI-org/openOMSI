// Dictionaries supply labels and categories for variables already offered by the vehicle.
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

// Same aliases as Setvar Studio. Ignore unrecognised overrides.
const categories = [
  ['engine', '0', '引擎', '发动机'],
  ['transmission', '1', 'gearbox', 'gear', '变速箱'],
  ['fuel', '2', '燃料', '能源'],
  ['accessories', '3', 'parts', 'part', 'accessory', '配件'],
];
const sides = [['exterior', 'ext', 'outside', '外观', '车外'], ['interior', 'int', 'inside', '内饰', '车内']];
function alias(groups, value) {
  if (typeof value !== 'string' && typeof value !== 'number') return;
  const key = String(value).trim().toLowerCase();
  return groups.find(group => group.includes(key))?.[0];
}

function fallbackCategory(name) {
  if (/gear|gbx|voith|allison|transmission|getriebe|ecolife|diwa|(^|_)zf(_|$)/i.test(name)) return 'transmission';
  if (/fuel|cng|lng|hybrid|battery|diesel|hydrogen/i.test(name)) return 'fuel';
  if (/engine|motor|torque|turbo|rpm/i.test(name)) return 'engine';
  return 'accessories';
}

export function inCategory(entry, category, side) {
  if (!category) return true;
  return entry.category === category && (category !== 'accessories' || !side || entry.side === side);
}

export function describe(dictionary, bus, variable, inside) {
  const file = normal(bus), folder = file.split('/').at(-2), key = normal(variable.name);
  const out = { label: variable.name, description: '', options: Object.create(null) };
  for (const layer of [dictionary?.base?.global, dictionary?.base?.vehicles.get(folder), dictionary?.base?.vehicles.get(file),
    dictionary?.global, dictionary?.vehicles.get(folder), dictionary?.vehicles.get(file)]) {
    const e = layer?.get(key);
    if (!record(e)) continue;
    out.category = alias(categories, e.category) ?? out.category;
    out.side = alias(sides, e.side) ?? out.side;
    for (const field of ['label', 'description']) {
      if (typeof e[field] === 'string' && e[field].trim()) out[field] = e[field].trim().slice(0, field === 'label' ? 80 : 240);
    }
    if (record(e.options)) for (const [k,v] of Object.entries(e.options)) {
      if (typeof v === 'string' && v.trim()) out.options[k] = v.trim().slice(0, 80);
    }
  }
  out.category ??= out.side ? 'accessories' : fallbackCategory(variable.name);
  if (out.category === 'accessories' && !out.side) {
    out.side = (inside ?? /seat|sitz|cab_|cockpit|driver|fahrer|interior|innen|steering|lenkrad|ticket|ibis|dash|handrail|haltestange/i.test(key))
      ? 'interior' : 'exterior';
  }
  return out;
}

// The native API caps each axis at 4096. Use one scale before rounding.
export function frameSize(width, height, ratio) {
  const scale = Math.min(ratio, 4096 / Math.max(width, height));
  return { w: Math.round(width * scale), h: Math.round(height * scale) };
}

// The canvas covers its box from the centre. Also handle a previous frame
// still on screen while the window is being resized.
export function displayedPins(pins, width, height, frameWidth, frameHeight) {
  if (!width || !height || !frameWidth || !frameHeight) return [];
  const scale = Math.max(width / frameWidth, height / frameHeight);
  const sx = frameWidth * scale / width, sy = frameHeight * scale / height;
  return pins.map(([name, [x,y]]) => [name, [0.5 + (x-0.5)*sx, 0.5 + (y-0.5)*sy]])
    .filter(([, [x,y]]) => x >= 0 && x <= 1 && y >= 0 && y <= 1);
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
export function dictionaryStore(storage = () => window.localStorage, key = 'setvar-dictionary-v1') {
  const limit = 2 * 1024 * 1024;
  let current;
  let revision = 0;
  const get = () => {
    if (!current) {
      current = { dictionary: null };
      try {
        const text = storage().getItem(key);
        if (text && text.length <= limit) current = { dictionary: readDictionary(text), text };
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
    current = { dictionary, text };
    try {
      if (file) storage().setItem(key, text);
      else storage().removeItem(key);
    } catch { current.temporary = true; }
    return current;
  }
  return { get, load };
}

// Each option supplies its own value for the selected variable. Changing only
// that value cannot change any image in the strip, even mid-render.
export function thumbnailContext({ paint, values, lights }, name) {
  const others = Object.entries(values).filter(([key]) => key !== name);
  return JSON.stringify([paint, lights, others]);
}

// Paints may all use the same value even though [visible] supports another.
// Preserve the launcher's paint names and numeric spelling for existing options.
export function optionValues(paints, model = []) {
  const options = new Map(paints.map(option => [Number(option.value), option]));
  for (const value of ['0', ...model]) {
    const n = Number(value);
    if (Number.isFinite(n) && !options.has(n)) options.set(n, {value, paints:[]});
  }
  return [...options.values()].sort((a,b) => Number(a.value) - Number(b.value));
}
