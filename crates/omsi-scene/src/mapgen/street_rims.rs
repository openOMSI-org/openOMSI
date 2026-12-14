//! The street rims' grids: hairline gaps closed and each node's distance to the outside.

use super::RIM_CELL;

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
    const INF: f32 = 1e12;
    let mut f: Vec<f32> = inside.iter().map(|&i| if i { INF } else { 0.0 }).collect();
    let pass = |line: &mut [f32]| {
        // (a line off the streets all along is at 0 already: most of a tile's are)
        if line.iter().all(|d| *d == 0.0) {
            return;
        }
        let len = line.len();
        let mut v = vec![0usize; len];
        let mut z = vec![0.0f32; len + 1];
        let mut k = 0usize;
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
        let src = line.to_vec();
        k = 0;
        for q in 0..len {
            while z[k + 1] < q as f32 {
                k += 1;
            }
            let p = v[k];
            line[q] = (q as f32 - p as f32).powi(2) + src[p];
        }
    };
    for y in 0..n {
        pass(&mut f[y * n..(y + 1) * n]);
    }
    let mut col = vec![0.0f32; n];
    for x in 0..n {
        for y in 0..n {
            col[y] = f[y * n + x];
        }
        pass(&mut col);
        for y in 0..n {
            f[y * n + x] = col[y];
        }
    }
    f.into_iter()
        .map(|d| d.min(INF).sqrt() * RIM_CELL)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
