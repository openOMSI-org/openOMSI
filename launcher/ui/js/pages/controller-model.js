// What a saved controller is and how it is changed, without the page: the Apple launcher reads
// this file as it is. The functions that change a device change the one given and return it.

export const AXES = ['X axis', 'Y axis', 'Z axis', 'X rotation', 'Y rotation', 'Z rotation', 'Slider 1', 'Slider 2'];
export const FUNCS = [
  [-1, 'Not used'],
  [0, 'Steering'],
  [1, 'Throttle'],
  [2, 'Brake'],
  [3, 'Clutch'],
  [4, 'Throttle and brake'],
  [5, 'Look left / right'],
  [6, 'Look up / down'],
];
export const SHAPES = [
  [0, 'Linear'],
  [8, 'Progressive'],
  [4, 'Degressive'],
  [24, 'Bi-progressive'],
  [20, 'Bi-degressive'],
];
export const CURVE = 4 | 8 | 0x10;
export const HATS = 128;
export const LOOK = ['view_look_up', 'view_look_right', 'view_look_down', 'view_look_left'];

export const newDevice = (name) => ({ name, second: '0', axes: Array.from({ length: 8 }, () => [-1, false, 0]), buttons: [], ff_scale: null, ff_invert: null, ff_tune: null, latching: [], more: [] });
// a wheel's force feedback tuning: multipliers of the self-centring, the damping and the parking
// resistance, the minimum force (a share of full force) and the smoothing (seconds); none saved
// (null) is these
const FF_TUNE = { centring: 1, damping: 1, parking: 1, min_force: 0, smoothing: 0 };
export const tuneOf = (c) => Object.fromEntries(Object.entries(FF_TUNE).map(([k, v]) => [k, Number.isFinite(c?.ff_tune?.[k]) ? c.ff_tune[k] : v]));
/** Changes some of the tuning; all back at the defaults saves none, so the device stays as it was. */
export function setTune(c, patch) {
  const next = { ...(c.ff_tune || {}), ...tuneOf(c), ...patch };
  c.ff_tune = Object.keys(FF_TUNE).every((k) => Math.abs(next[k] - FF_TUNE[k]) < 1e-6) ? null : next;
  return c;
}

export function gameValue(v, a) {
  const [f, rev, flags] = a;
  let x = rev ? -v : v;
  if (f === 5 || f === 6) return { centre: true, x };
  if (f === 0) return { centre: true, x: shape((x + 1) / 2, flags) * 2 - 1 };
  const p = shape((x + 1) / 2, flags);
  if (f === 4) return { centre: true, x: p * 2 - 1 };
  return { centre: false, x: p };
}

export function shape(v, flags) {
  if (flags & 2) v = v * 1.25 - 0.125;
  const bi = flags & 0x10;
  if (flags & 4) v = bi ? Math.sin((v - 0.5) * Math.PI) * 0.5 + 0.5 : Math.sin((v * Math.PI) / 2);
  else if (flags & 8) {
    if (bi) {
      const d = (v - 0.5) * 2;
      v = 0.5 + Math.sign(d) * d * d * 0.5;
    } else v = v * v;
  }
  return Math.min(1, Math.max(0, v));
}

export function curves(a) {
  const now = a[2] & CURVE;
  const fit = a[0] === 0 || a[0] === 4 ? SHAPES.filter(([v]) => v === 0 || v & 0x10) : SHAPES;
  return fit.some(([v]) => v === now) ? fit : [...fit, ...SHAPES.filter(([v]) => v === now)];
}

export const actionsOf = (d, n) => [d.buttons[n]?.[0] || '', ...(d.more || []).filter(([b]) => b === n).map(([, a]) => a)].filter(Boolean);

/** Button `n` does `action`; none: the next of the actions it has takes the place. */
export function bindButton(c, n, action) {
  while (c.buttons.length <= n) c.buttons.push(['', '0']);
  let more = c.more || [];
  let next = action;
  if (!next) {
    const i = more.findIndex(([b]) => b === n);
    if (i >= 0) [next, more] = [more[i][1], more.filter((_, k) => k !== i)];
  } else more = more.filter(([b, a]) => b !== n || a.toLowerCase() !== action.toLowerCase());
  c.more = more;
  c.buttons[n] = [next, c.buttons[n][1] || '0'];
  if (!next) c.latching = c.latching.filter((b) => b !== n);
  return c;
}

/** Button `n` does `action` beside what it does already. */
export function assignButton(c, n, action) {
  const has = actionsOf(c, n);
  if (!has.length) return bindButton(c, n, action);
  if (!has.some((a) => a.toLowerCase() === action.toLowerCase())) c.more = [...(c.more || []), [n, action]];
  return c;
}

export function unbindButton(c, n, action) {
  if ((c.buttons[n]?.[0] || '').toLowerCase() === action.toLowerCase()) return bindButton(c, n, '');
  c.more = (c.more || []).filter(([b, a]) => b !== n || a.toLowerCase() !== action.toLowerCase());
  return c;
}

export function setContinuous(c, n, on) {
  while (c.buttons.length <= n) c.buttons.push(['', '0']);
  c.buttons[n][1] = on ? '1' : '0';
  return c;
}

export function setLatching(c, n, on) {
  const rest = c.latching.filter((x) => x !== n);
  c.latching = on ? [...rest, n].sort((x, y) => x - y) : rest;
  return c;
}

/** Hat `h` looks around. */
export function lookAround(c, h) {
  while (c.buttons.length < HATS + h * 4 + 4) c.buttons.push(['', '0']);
  LOOK.forEach((a, k) => {
    const n = HATS + h * 4 + k;
    c.buttons[n] = [a, '0'];
    c.more = (c.more || []).filter(([b]) => b !== n);
    c.latching = c.latching.filter((b) => b !== n);
  });
  return c;
}

export function movedMost(rest, now, exclude) {
  let best = null;
  for (let k = 0; k < 8; k++) {
    if (exclude.includes(k) || now[k] == null) continue;
    const d = now[k] - (rest[k] ?? 0);
    if (Math.abs(d) > 0.33 && (!best || Math.abs(d) > Math.abs(best[1]))) best = [k, d];
  }
  return best;
}

export function wizardResult(rest, at) {
  const axes = Array(8).fill(null);
  const steer = at[0] ? movedMost(rest, at[0], []) : null;
  if (steer) axes[steer[0]] = [0, steer[1] > 0];
  const taken = steer ? [steer[0]] : [];
  const pedal = (i, ex) => (at[i] ? movedMost(rest, at[i], ex) : null);
  const throttle = pedal(1, taken);
  const brake = pedal(2, taken);
  if (throttle && brake && throttle[0] === brake[0] && throttle[1] * brake[1] < 0) {
    axes[throttle[0]] = [4, throttle[1] < 0];
  } else {
    if (throttle) axes[throttle[0]] = [1, throttle[1] < 0];
    if (brake && (!throttle || brake[0] !== throttle[0])) axes[brake[0]] = [2, brake[1] < 0];
  }
  const ex = [...taken, ...(throttle ? [throttle[0]] : []), ...(brake ? [brake[0]] : [])];
  const clutch = pedal(3, ex);
  if (clutch) axes[clutch[0]] = [3, clutch[1] < 0];
  return axes;
}

/** The device with the axes the assistant found, and the force's direction when it was tested. */
export function wizardDone(c, axes, ffInvert) {
  c.axes = axes.map((a, k) => (a ? [a[0], a[1], c.axes[k][2] & ~1] : [-1, false, c.axes[k][2] & ~1]));
  if (ffInvert != null) c.ff_invert = ffInvert;
  return c;
}

/** A connected force feedback wheel whose direction is not saved (`d`: its set-up, if any). */
export const untestedWheel = (d, live, settings) =>
  !!live?.ff && !live.gamepad && settings?.ff_enabled !== false && d?.ff_invert == null && (!d || d.axes.some((a) => a[0] === 0));
