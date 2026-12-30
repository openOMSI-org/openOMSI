// Every line of a map over its roads, a colour each: the lines that share a road run side by
// side on it, as on a transit map.

import { depotRun, tripOfLine } from './pages/tour-lists.js';

// blue, orange, aqua, yellow, magenta, green, violet, red: neighbours stay apart for colour-blind eyes too
const HUES = {
  dark: ['#338ced', '#e76624', '#00a888', '#d28e05', '#e24d8b', '#0aac23', '#9887ef', '#eb6263'],
  light: ['#257de0', '#f47230', '#00b894', '#f2a600', '#ee7fac', '#008a17', '#6a4ce2', '#ec4647'],
};

/** `hex` with the share `k` of white (1) or black (0) in it. */
export function mix(hex, white, k) {
  const part = (i) => Math.round(parseInt(hex.slice(i, i + 2), 16) * (1 - k) + 255 * white * k);
  return `#${[1, 3, 5].map((i) => part(i).toString(16).padStart(2, '0')).join('')}`;
}

/** The colour of the line at place `i` of its list, and the text that reads on it. */
export function lineColor(i) {
  const hues = HUES[globalThis.document?.documentElement.dataset.theme === 'light' ? 'light' : 'dark'];
  // (a ninth line takes the first hue again, lighter, then darker)
  const round = Math.floor(i / 8) % 3;
  const color = round ? mix(hues[i % 8], round === 1 ? 1 : 0, round === 1 ? 0.45 : 0.35) : hues[i % 8];
  const [r, g, b] = [1, 3, 5].map((k) => parseInt(color.slice(k, k + 2), 16));
  return { color, text: 0.3 * r + 0.59 * g + 0.11 * b > 150 ? '#101214' : '#ffffff' };
}

/** The stretches of road of `net` (`route_map` with `network`) that `lines` drive, each with the
 * places of its lines in that list. A line's depot runs count only when it has nothing else. */
export function strandsOf(net, lines) {
  const of = new Map();
  lines.forEach((line, i) => {
    const own = line.tours.flatMap((x) => x.trips).filter(tripOfLine(line));
    const service = own.filter((x) => !depotRun(x));
    for (const { name } of service.length ? service : own) {
      if (!of.has(name)) of.set(name, new Set());
      of.get(name).add(i);
    }
  });
  const ways = net.ways.map((names) => names.flatMap((n) => [...(of.get(n) || [])]));
  const shared = new Map();
  for (const { p, w } of net.pieces) {
    const on = [...new Set(w.flatMap((k) => ways[k]))].sort((a, b) => a - b);
    if (!on.length || p.length < 4) continue;
    const key = on.join();
    if (!shared.has(key)) shared.set(key, { on, pieces: [] });
    shared.get(key).pieces.push(p);
  }
  return [...shared.values()].flatMap(({ on, pieces }) => joined(pieces).flatMap((p) => sided(p).map((x) => ({ ...x, on }))));
}

/** `p` in parts that each keep to one side: the first line lies on the same side of a road
 * whichever way it is driven. The sides change over on a slant, as many streets run due north
 * or due east, and only once the road has clearly turned. */
function sided(p) {
  const out = [];
  let side = 0;
  let from = 0;
  for (let i = 0; i + 3 < p.length; i += 2) {
    let j = i + 2;
    while (j + 3 < p.length && Math.hypot(p[j] - p[i], p[j + 1] - p[i + 1]) < 25) j += 2;
    const [x, y] = [p[j] - p[i], p[j + 1] - p[i + 1]];
    const slant = (0.93 * x + 0.37 * y) / (Math.hypot(x, y) || 1);
    if (!side) side = slant >= 0 ? 1 : -1;
    else if (slant * side < -0.35) {
      out.push({ p: p.slice(from, i + 2), side });
      [side, from] = [-side, i];
    }
  }
  out.push({ p: p.slice(from), side });
  return out.filter((x) => x.p.length >= 4);
}

const turned = (p) => {
  const out = [];
  for (let i = p.length - 2; i >= 0; i -= 2) out.push(p[i], p[i + 1]);
  return out;
};

/** The direction of the segment of `p` that starts at `i`. */
function heading(p, i) {
  const [x, y] = [p[i + 2] - p[i], p[i + 3] - p[i + 1]];
  const l = Math.hypot(x, y) || 1;
  return [x / l, y / l];
}

/** Pieces of road put end to end where one goes on as the other. */
function joined(pieces) {
  const left = pieces.map((p) => ({ p, back: turned(p) }));
  const grow = (p) => {
    for (;;) {
      const [x, y] = [p[p.length - 2], p[p.length - 1]];
      const [hx, hy] = heading(p, p.length - 4);
      let best = null;
      let bd = Infinity;
      left.forEach((piece, i) => {
        for (const q of [piece.p, piece.back]) {
          const [dx, dy] = [q[0] - x, q[1] - y];
          const d = Math.hypot(dx, dy);
          if (d >= bd || d > 150) continue;
          const [qx, qy] = heading(q, 0);
          const same = hx * qx + hy * qy;
          // (farther: a crossing the map has no road for, straight ahead)
          if (d <= 20 ? same > -0.3 : same > 0.8 && hx * dx + hy * dy > 0.9 * d) [best, bd] = [{ q, i }, d];
        }
      });
      if (!best) return p;
      left.splice(best.i, 1);
      p = [...p, ...best.q];
    }
  };
  const out = [];
  while (left.length) out.push(grow(turned(grow(left.pop().p))));
  return out;
}

/** `p` without the points nearer than `min` to the one before. */
function thinned(p, min) {
  const out = [p[0], p[1]];
  for (let i = 2; i < p.length - 2; i += 2) if (Math.hypot(p[i] - out.at(-2), p[i + 1] - out.at(-1)) >= min) out.push(p[i], p[i + 1]);
  return [...out, p[p.length - 2], p[p.length - 1]];
}

/** How wide each of `n` lines on one road is drawn, in pixels. */
export const strandWidth = (n) => Math.min(3.5, 15 / n);

/** How far line `k` of a stretch lies beside the road, in pixels to the left of its points. */
const offset = (s, k) => s.side * ((s.on.length - 1) / 2 - k) * strandWidth(s.on.length);

/** `p` moved `d` metres to its left, into `path`. */
function beside(path, p, d) {
  for (let i = 0; i + 1 < p.length; i += 2) {
    const a = Math.max(i - 2, 0);
    const b = Math.min(i + 2, p.length - 2);
    const x = p[b] - p[a];
    const y = p[b + 1] - p[a + 1];
    const l = Math.hypot(x, y) || 1;
    path[i ? 'lineTo' : 'moveTo'](p[i] - (y / l) * d, p[i + 1] + (x / l) * d);
  }
}

/** The paths of `strands` in map metres for a view of `mpp` metres a pixel: `[line, width, path]`,
 * and `[-1, width, path]` for the edge under them. */
export function strandPaths(strands, mpp) {
  const out = new Map();
  const at = (line, w) => {
    const key = `${line}|${w}`;
    if (!out.has(key)) out.set(key, [line, w, new Path2D()]);
    return out.get(key)[2];
  };
  for (const s of strands) {
    const w = strandWidth(s.on.length);
    const p = thinned(s.p, 5 * mpp);
    beside(at(-1, w * s.on.length + 2), p, 0);
    s.on.forEach((line, k) => beside(at(line, w), p, offset(s, k) * mpp));
  }
  return [...out.values()].sort((a, b) => a[0] - b[0]);
}

/** The line drawn at the map point (x, y), or -1. `margin`: how many pixels beside it still count. */
export function strandAt(strands, x, y, mpp, margin = 6) {
  let best = -1;
  let bd = Infinity;
  for (const s of strands) {
    const w = strandWidth(s.on.length);
    const reach = ((s.on.length * w) / 2 + margin) * mpp;
    for (let i = 0; i + 3 < s.p.length; i += 2) {
      const [ax, ay] = [s.p[i], s.p[i + 1]];
      const vx = s.p[i + 2] - ax;
      const vy = s.p[i + 3] - ay;
      const l = Math.hypot(vx, vy);
      if (!l) continue;
      const along = Math.max(0, Math.min(l, ((x - ax) * vx + (y - ay) * vy) / l));
      const d = Math.hypot(ax + (vx / l) * along - x, ay + (vy / l) * along - y);
      if (d >= bd || d > reach) continue;
      bd = d;
      const left = (vx * (y - ay) - vy * (x - ax)) / l / mpp;
      const k = Math.round((s.on.length - 1) / 2 - (s.side * left) / w);
      best = s.on[Math.max(0, Math.min(s.on.length - 1, k))];
    }
  }
  return best;
}
