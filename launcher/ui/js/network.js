// Every line of a map over its roads, a colour each: the lines that share a road run side by
// side on it, as on a transit map.

import { depotRun, tripOfLine } from './pages/tour-lists.js';

/** The colour of the line at place `i` of its list, and the text that reads on it. */
export function lineColor(i) {
  const h = (i * 137.508) % 360;
  const l = [0.56, 0.7, 0.45][i % 3];
  const a = 0.5 * Math.min(l, 1 - l);
  const f = (n) => l - a * Math.max(-1, Math.min((n + h / 30) % 12 - 3, 9 - ((n + h / 30) % 12), 1));
  const [r, g, b] = [f(0), f(8), f(4)];
  const css = (x) => Math.round(x * 255);
  return { color: `rgb(${css(r)},${css(g)},${css(b)})`, text: 0.3 * r + 0.59 * g + 0.11 * b > 0.55 ? '#101214' : '#ffffff' };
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
  const out = [];
  for (const { p, w } of net.pieces) {
    const on = [...new Set(w.flatMap((k) => ways[k]))].sort((a, b) => a - b);
    if (!on.length || p.length < 4) continue;
    // (one side is the first line's whichever way the road was drawn; the sides change over on
    // a slant, as many streets run due north or due east)
    const slant = p[p.length - 2] - p[0] + 0.4 * (p[p.length - 1] - p[1]);
    out.push({ p, on, side: slant >= 0 ? 1 : -1 });
  }
  return out;
}

/** How wide each of `n` lines on one road is drawn, in pixels. */
export const strandWidth = (n) => Math.min(4, 15 / n);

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
    beside(at(-1, w * s.on.length + 2.5), s.p, 0);
    s.on.forEach((line, k) => beside(at(line, w), s.p, offset(s, k) * mpp));
  }
  return [...out.values()].sort((a, b) => a[0] - b[0]);
}

/** The line drawn at the map point (x, y), or -1. */
export function strandAt(strands, x, y, mpp) {
  let best = -1;
  let bd = Infinity;
  for (const s of strands) {
    const w = strandWidth(s.on.length);
    const reach = ((s.on.length * w) / 2 + 6) * mpp;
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
