const fold = (x) => String(x).normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();
const MOST = 200;

/** The [value, label] pairs whose label has `q`, those of `items` before those of `found`. */
export function matching(items, found, q) {
  const want = fold(q);
  return [...items, ...(found || [])].filter(([, label]) => fold(label).includes(want)).slice(0, MOST);
}
