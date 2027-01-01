/** A number, also of the text a select keeps ("0.65"); NaN for anything else. */
export function num(x) {
  if (typeof x === 'number') return x;
  if (typeof x === 'string' && x.trim() !== '' && isFinite(Number(x))) return Number(x);
  return NaN;
}

/** Whether a stored value is the one a preset or a choice means: 4 and "4" are. */
export function same(cur, v) {
  if (cur === v) return true;
  if (typeof cur === 'boolean' || typeof v === 'boolean') return false;
  if (typeof cur !== 'number' && typeof v !== 'number') return false;
  const a = num(cur);
  const b = num(v);
  return !isNaN(a) && !isNaN(b) && Math.abs(a - b) < 1e-6;
}

/** A choice kept in the type the setting already has (the game reads `msaa` as a number,
 * `time_speed` as text). */
export function asStored(cur, v) {
  if (typeof cur === 'boolean') return v === '1';
  if (typeof cur === 'number') {
    const f = parseFloat(v);
    return isFinite(f) ? f : v;
  }
  return v;
}

/** The step of a level (or a preset) the settings stand for, as `GraphicsLevel::at`: its own values,
 * else ones `also` names. */
export function stepNow(steps, s, also = {}) {
  const at = (loose) => steps.find((step) => Object.entries(step.settings).every(([k, v]) => same(s[k], v) || (loose && also[k]?.some((x) => same(s[k], x)))));
  return at(false) || at(true);
}

/** Whether one of a level's settings is marked as costly (`heavy` of the schema's `rows`). */
export const isLevelHeavy = (level, rows, s) => rows.some((row) => row.heavy && level.steps.some((step) => row.key in step.settings) && row.heavy(s[row.key], s));
