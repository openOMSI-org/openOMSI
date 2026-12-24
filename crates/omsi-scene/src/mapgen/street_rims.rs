//! The street rims' grids: hairline gaps closed and each node's distance to the outside.

use super::RIM_CELL;
use glam::Vec2;

/// The set nodes of an `n` x `n` grid with gaps of up to `2 r` nodes closed (a box dilation,
/// then a box erosion, each in two passes).
pub(super) fn seal_hairlines(m: &[bool], n: usize, r: usize) -> Vec<bool> {
    // one pass of a box filter along rows or columns, from `src` into `dst`: a node is set when
    // any node within r is (dilation, `want`), or when all are (erosion); whole rows are combined
    // at once, the window clipped at the grid's edge
    let pass = |src: &[bool], dst: &mut [bool], want: bool, horizontal: bool| {
        let join = |d: &mut [bool], s: &[bool]| {
            for (d, s) in d.iter_mut().zip(s) {
                *d = if want { *d | *s } else { *d & *s };
            }
        };
        dst.copy_from_slice(src);
        for y in 0..n {
            let row = y * n..(y + 1) * n;
            for k in 1..=r.min(n.saturating_sub(1)) {
                if horizontal {
                    let (s, d) = (&src[row.clone()], &mut dst[row.clone()]);
                    join(&mut d[..n - k], &s[k..]);
                    join(&mut d[k..], &s[..n - k]);
                } else {
                    if y + k < n {
                        join(&mut dst[row.clone()], &src[(y + k) * n..(y + k + 1) * n]);
                    }
                    if y >= k {
                        join(&mut dst[row.clone()], &src[(y - k) * n..(y - k + 1) * n]);
                    }
                }
            }
        }
    };
    // (two buffers passed back and forth: a grid of a tile is millions of nodes, and one is made
    // for every tile that is being worked on at once)
    let mut a = m.to_vec();
    let mut b = vec![false; n * n];
    for (want, horizontal) in [(true, true), (true, false), (false, true), (false, false)] {
        pass(&a, &mut b, want, horizontal);
        std::mem::swap(&mut a, &mut b);
    }
    a
}

/// Every node's distance (m, `RIM_CELL` a node) to the nearest node off the streets (exact,
/// Felzenszwalb and Huttenlocher's two passes of lower parabola envelopes).
pub(super) fn distance_to_outside(inside: &[bool], n: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; n * n];
    let on: Vec<usize> = (0..n)
        .filter(|&y| inside[y * n..(y + 1) * n].contains(&true))
        .collect();
    let (Some(&y0), Some(&y1)) = (on.first(), on.last()) else {
        return out;
    };
    let (mut x0, mut x1) = (n, 0);
    for &y in &on {
        let row = &inside[y * n..(y + 1) * n];
        x0 = x0.min(row.iter().position(|i| *i).unwrap_or(n));
        x1 = x1.max(row.iter().rposition(|i| *i).unwrap_or(0));
    }
    // (one node round the streets: no node beyond it is nearer to them)
    let (x0, y0) = (x0.saturating_sub(1), y0.saturating_sub(1));
    let (x1, y1) = ((x1 + 2).min(n), (y1 + 2).min(n));
    let w = x1 - x0;
    let part: Vec<bool> = (y0..y1)
        .flat_map(|y| inside[y * n + x0..y * n + x1].iter().copied())
        .collect();
    for (row, y) in distances(&part, w, y1 - y0).chunks_exact(w).zip(y0..) {
        out[y * n + x0..y * n + x1].copy_from_slice(row);
    }
    out
}

/// `distance_to_outside` of a `w` x `h` grid.
fn distances(inside: &[bool], w: usize, h: usize) -> Vec<f32> {
    const INF: f32 = 1e12;
    let mut f: Vec<f32> = inside.iter().map(|&i| if i { INF } else { 0.0 }).collect();
    let mut v = vec![0usize; w.max(h)];
    let mut z = vec![0.0f32; w.max(h) + 1];
    let mut src = Vec::with_capacity(w.max(h));
    let mut pass = |line: &mut [f32]| {
        let len = line.len();
        let mut k = 0usize;
        v[0] = 0;
        z[0] = f32::MIN;
        z[1] = f32::MAX;
        for q in 1..len {
            loop {
                let p = v[k];
                let s = ((line[q] + (q * q) as f32) - (line[p] + (p * p) as f32))
                    / (2.0 * (q - p) as f32);
                if s <= z[k] && k > 0 {
                    k -= 1;
                    continue;
                }
                if s <= z[k] {
                    v[0] = q;
                    z[0] = f32::MIN;
                    z[1] = f32::MAX;
                    break;
                }
                k += 1;
                v[k] = q;
                z[k] = s;
                z[k + 1] = f32::MAX;
                break;
            }
        }
        src.clear();
        src.extend_from_slice(line);
        k = 0;
        for q in 0..len {
            while z[k + 1] < q as f32 {
                k += 1;
            }
            let p = v[k];
            line[q] = (q as f32 - p as f32).powi(2) + src[p];
        }
    };
    // (along a row every node is on the streets or off: the nearest one off, from each side)
    for row in f.chunks_exact_mut(w) {
        let mut off = f32::INFINITY;
        for d in row.iter_mut() {
            off = if *d == 0.0 { 0.0 } else { off + 1.0 };
            *d = off;
        }
        off = f32::INFINITY;
        for d in row.iter_mut().rev() {
            off = if *d == 0.0 { 0.0 } else { off + 1.0 };
            *d = d.min(off).powi(2).min(INF);
        }
    }
    // (columns some at a time: one alone reads a cache line for every node)
    const COLS: usize = 16;
    let mut cols = vec![0.0f32; h * COLS];
    for x0 in (0..w).step_by(COLS) {
        let m = COLS.min(w - x0);
        for (y, row) in f.chunks_exact(w).enumerate() {
            for (c, d) in row[x0..x0 + m].iter().enumerate() {
                cols[c * h + y] = *d;
            }
        }
        for col in cols.chunks_exact_mut(h).take(m) {
            // (from one node off the streets to the next: none beyond them is nearer)
            let mut from = 0;
            while let Some(on) = col[from..].iter().position(|d| *d != 0.0) {
                let a = (from + on).saturating_sub(1);
                let b = col[from + on..]
                    .iter()
                    .position(|d| *d == 0.0)
                    .map_or(h, |z| from + on + z + 1);
                pass(&mut col[a..b]);
                from = b;
            }
        }
        for (y, row) in f.chunks_exact_mut(w).enumerate() {
            for (c, d) in row[x0..x0 + m].iter_mut().enumerate() {
                *d = cols[c * h + y];
            }
        }
    }
    f.into_iter()
        .map(|d| d.min(INF).sqrt() * RIM_CELL)
        .collect()
}

/// Set the nodes of an `n` x `n` grid from `org` that lie on `t`, up to 0.15 m past its edges.
pub(super) fn fill_nodes(t: &[Vec2; 3], org: Vec2, n: usize, mut set: impl FnMut(usize, &[bool])) {
    let sg = (t[1] - t[0]).perp_dot(t[2] - t[0]).signum();
    let (lo, hi) = (
        t[0].min(t[1]).min(t[2]) - org,
        t[0].max(t[1]).max(t[2]) - org,
    );
    let x0 = ((lo.x / RIM_CELL).floor().max(0.0) as usize).min(n);
    let y0 = ((lo.y / RIM_CELL).floor().max(0.0) as usize).min(n);
    let x1 = ((hi.x / RIM_CELL).ceil().max(0.0) as usize).min(n - 1);
    let y1 = ((hi.y / RIM_CELL).ceil().max(0.0) as usize).min(n - 1);
    let edges = [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]
        .map(|(u, v)| (u, v - u, (v - u).length().max(1e-4)));
    let mut row = vec![true; (x1 + 1).saturating_sub(x0)];
    for y in y0..=y1 {
        row.fill(true);
        for (u, d, len) in edges {
            let across = d.x * (org.y + y as f32 * RIM_CELL - u.y);
            for (on, x) in row.iter_mut().zip(x0 as i32..) {
                let along = d.y * (org.x + x as f32 * RIM_CELL - u.x);
                *on &= (across - along) * sg / len >= -0.15;
            }
        }
        set(y * n + x0, &row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_triangle_covers_the_nodes_on_it_and_just_past_its_edges() {
        let n = 24;
        let org = Vec2::new(-1.0, 2.0);
        for t in [
            [
                Vec2::new(0.0, 3.0),
                Vec2::new(3.1, 3.4),
                Vec2::new(1.2, 6.0),
            ],
            [
                Vec2::new(1.2, 6.0),
                Vec2::new(3.1, 3.4),
                Vec2::new(0.0, 3.0),
            ],
            [
                Vec2::new(-9.0, 0.0),
                Vec2::new(2.0, 2.1),
                Vec2::new(30.0, 40.0),
            ],
        ] {
            let mut got = vec![false; n * n];
            fill_nodes(&t, org, n, |at, row| {
                got[at..at + row.len()].copy_from_slice(row)
            });
            let sg = (t[1] - t[0]).perp_dot(t[2] - t[0]).signum();
            for (k, on) in got.iter().enumerate() {
                let q = org + Vec2::new((k % n) as f32, (k / n) as f32) * RIM_CELL;
                let near = |u: Vec2, v: Vec2| {
                    (v - u).perp_dot(q - u) * sg / (v - u).length().max(1e-4) >= -0.15
                };
                let boxed = |a: f32, b: f32, c: f32, q: f32| {
                    let cell = |v: f32| v / RIM_CELL;
                    cell(q) >= cell(a.min(b).min(c)).floor()
                        && cell(q) <= cell(a.max(b).max(c)).ceil()
                };
                let want = near(t[0], t[1])
                    && near(t[1], t[2])
                    && near(t[2], t[0])
                    && boxed(t[0].x, t[1].x, t[2].x, q.x)
                    && boxed(t[0].y, t[1].y, t[2].y, q.y);
                assert_eq!(*on, want, "node {k}");
            }
        }
    }

    #[test]
    fn sealing_and_distances_match_the_node_by_node_answer() {
        // grids with empty rows and columns, streets at the edges, and every gap width
        let mut seed = 7u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            seed >> 16
        };
        for n in [1usize, 2, 3, 6, 17] {
            let m: Vec<bool> = (0..n * n)
                .map(|k| k / n != n / 2 && k % n != 1 && next() % 3 != 0)
                .collect();
            for r in 0..4 {
                let mut a = m.clone();
                for (want, horizontal) in
                    [(true, true), (true, false), (false, true), (false, false)]
                {
                    a = (0..n * n)
                        .map(|k| {
                            let (y, x) = (k / n, k % n);
                            let c = if horizontal { x } else { y };
                            let mut w = c.saturating_sub(r)..=(c + r).min(n - 1);
                            let at = |i| {
                                if horizontal {
                                    a[y * n + i]
                                } else {
                                    a[i * n + x]
                                }
                            };
                            if want { w.any(at) } else { w.all(at) }
                        })
                        .collect();
                }
                assert_eq!(seal_hairlines(&m, n, r), a, "n {n} r {r}");
            }
            let d = distance_to_outside(&m, n);
            for (k, dk) in d.iter().enumerate() {
                let near = (0..n * n)
                    .filter(|&o| !m[o])
                    .map(|o| {
                        let (dx, dy) = (
                            (k % n) as f32 - (o % n) as f32,
                            (k / n) as f32 - (o / n) as f32,
                        );
                        (dx * dx + dy * dy).sqrt() * RIM_CELL
                    })
                    .fold(f32::INFINITY, f32::min);
                assert_eq!(*dk, near.min(1e12f32.sqrt() * RIM_CELL), "n {n} node {k}");
            }
        }
    }
}
