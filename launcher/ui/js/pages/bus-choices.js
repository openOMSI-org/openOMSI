// The lines and drop-downs a vehicle folder's `*.buschoices` files give the bus picker
// (docs/FORMATS.md): the buses of one line are told apart by their values.

export const CHOICE_LABELS = { type: 'Type', length: 'Length', doors: 'Doors', engine: 'Engine', power: 'Power', engine_sound: 'Engine sound', euro: 'Emission class', gearbox: 'Gearbox' };

/** The same for every bus of one line, '' for a bus no file names. */
export function rowKey(v) {
  const c = v?.choice;
  return c ? JSON.stringify([v.folder, c.group || '', c.row, c.keys]) : '';
}

export const holds = (v, file) => (v.files ? v.files.includes(file) : v.file === file);

/** `list` with the buses of each line as one entry, which stands for the first of `keep`
 * among them, else the line's default. */
export function foldRows(list, keep = []) {
  const rows = new Map();
  const out = [];
  for (const v of list) {
    const key = rowKey(v);
    if (!key) out.push(v);
    else if (rows.has(key)) rows.get(key).push(v);
    else {
      rows.set(key, [v]);
      out.push(key);
    }
  }
  return out.map((x) => {
    if (typeof x !== 'string') return x;
    const vs = [...rows.get(x)].sort((a, b) => a.choice.order - b.choice.order);
    const v = keep.map((file) => vs.find((y) => y.file === file)).find(Boolean) || vs[0];
    return { ...v, rowKey: x, rowTitle: v.choice.row, group: v.choice.group || '', files: vs.map((y) => y.file) };
  });
}

const inOrder = (all, v) => all.filter((x) => rowKey(x) === rowKey(v)).sort((a, b) => a.choice.order - b.choice.order);

const shown = (v, i) => v.choice.shown?.[i] ?? v.choice.values[i];

/** The drop-downs for bus `v`: each offers what exists with the choices above it. */
export function dropdowns(all, v) {
  if (!v?.choice) return [];
  let fit = inOrder(all, v);
  return v.choice.keys.map((key, i) => {
    const options = [];
    for (const x of fit) {
      if (!options.some(([value]) => value === x.choice.values[i])) options.push([x.choice.values[i], shown(x, i)]);
    }
    fit = fit.filter((x) => x.choice.values[i] === v.choice.values[i]);
    // A file may name any key, `constructor` too: only the table's own entries count.
    const known = Object.hasOwn(CHOICE_LABELS, key);
    return { key, known, label: known ? CHOICE_LABELS[key] : key, value: v.choice.values[i], options };
  });
}

/** The bus taken when drop-down `i` of bus `v` is set to `value`: the choices above stay,
 * those below stay where such a bus exists. */
export function pickChoice(all, v, i, value) {
  const want = [...v.choice.values];
  want[i] = value;
  let fit = inOrder(all, v).filter((x) => x.choice.values.slice(0, i + 1).every((y, k) => y === want[k]));
  for (let k = i + 1; k < want.length; k++) {
    const same = fit.filter((x) => x.choice.values[k] === want[k]);
    if (same.length) fit = same;
  }
  return fit[0]?.file ?? v.file;
}
