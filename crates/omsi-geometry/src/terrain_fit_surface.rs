//! Terrain backing uses the rendered cross-section and its tangents, not a four-point V.
use super::*;
use std::collections::HashMap;

pub(super) fn profiles(def: &Spline) -> Vec<Vec<[f32; 3]>> {
    if !def.terrain_hole_profiles.is_empty() {
        return def.terrain_hole_profiles.clone();
    }
    let parts: Vec<Vec<[f32; 2]>> = def
        .profiles
        .iter()
        .map(|p| p.points.iter().map(|p| [p.x, p.z]).collect())
        .collect();
    let mut used = vec![false; parts.len()];
    let mut out = Vec::new();
    while let Some(first) = used.iter().position(|u| !u) {
        used[first] = true;
        let mut chain = parts[first].clone();
        while let Some(last) = chain.last().copied() {
            let next = parts.iter().enumerate().position(|(i, p)| {
                !used[i]
                    && p.first().is_some_and(|q| {
                        (q[0] - last[0]).abs() < 0.01 && (q[1] - last[1]).abs() < 0.01
                    })
            });
            let Some(next) = next else {
                break;
            };
            used[next] = true;
            chain.extend(parts[next].iter().copied());
        }
        chain.dedup();
        if chain.len() < 2 {
            continue;
        }
        // A projected height field cannot represent an overhanging cross-section.
        // Preserve the existing authored/fallback cutter for those unusual splines.
        if chain.windows(2).any(|p| p[1][0] < p[0][0]) {
            return terrain_hole_profiles(def);
        }
        lean_vertical_steps(&mut chain);
        let (left, right) = (chain[0][0] + 0.03, chain.last().unwrap()[0] - 0.03);
        if left >= right {
            continue;
        }
        let at = |x: f32| {
            chain.windows(2).find_map(|p| {
                let d = p[1][0] - p[0][0];
                (d > 1e-6 && x >= p[0][0] && x <= p[1][0])
                    .then(|| [x, p[0][1] + (p[1][1] - p[0][1]) * (x - p[0][0]) / d])
            })
        };
        let (Some(a), Some(b)) = (at(left), at(right)) else {
            continue;
        };
        let mut section = vec![a];
        section.extend(chain.into_iter().filter(|p| p[0] > left && p[0] < right));
        section.push(b);
        let depth =
            |p: &[f32; 2]| (a[1] + (b[1] - a[1]) * (p[0] - left) / (right - left) - p[1]).max(0.0);
        let deepest = section.iter().map(depth).fold(0.0, f32::max);
        out.push(
            section
                .iter()
                .map(|p| {
                    [
                        p[0],
                        p[1] - 0.003,
                        if deepest > 1e-6 {
                            -0.5 * depth(p) / deepest
                        } else {
                            0.0
                        },
                    ]
                })
                .collect(),
        );
    }
    out
}

/// How far the upper point of a vertical kerb leans towards its own side.
const KERB_LEAN: f32 = 0.03;

/// A vertical kerb (two points at one x) has no height of its own from above: the ground
/// vertex snapped onto the kerb line takes either side's height, and with the pavement's its
/// triangles rise through the carriageway (#4451). Leaning the upper point keeps the kerb
/// line at the lower height, and the narrow slope stays under the drawn kerb top.
pub(super) fn lean_vertical_steps(chain: &mut [[f32; 2]]) {
    for i in 0..chain.len().saturating_sub(1) {
        let (a, b) = (chain[i], chain[i + 1]);
        if (b[0] - a[0]).abs() > 1e-4 || (b[1] - a[1]).abs() < 1e-4 {
            continue;
        }
        if b[1] > a[1] {
            let room = chain.get(i + 2).map_or(0.0, |n| n[0] - b[0]);
            chain[i + 1][0] = b[0] + KERB_LEAN.min(room * 0.5).max(0.0);
        } else {
            let room = i.checked_sub(1).map_or(0.0, |p| a[0] - chain[p][0]);
            chain[i][0] = a[0] - KERB_LEAN.min(room * 0.5).max(0.0);
        }
    }
}

/// Steepest slope a rim hands to the ground (about 72 degrees): a kerb's side is nearly
/// vertical and its gradient would raise spikes.
const MAX_RIM_GRADIENT: f64 = 3.0;

fn limit_gradient(g: DVec2) -> DVec2 {
    let len = g.length();
    if len > MAX_RIM_GRADIENT {
        g * (MAX_RIM_GRADIENT / len)
    } else {
        g
    }
}

/// Each boundary edge carries the adjacent surface's horizontal gradient. This
/// lets the exterior blend match both the rim elevation and the slope at that rim.
pub(super) fn boundary(mesh: &MeshData, offset: DVec3) -> Vec<([DVec3; 2], DVec2)> {
    let mut edges = HashMap::<(u32, u32), (usize, [DVec3; 2], DVec2)>::new();
    for t in mesh.indices.chunks_exact(3) {
        let [a, b, c] = [0, 1, 2].map(|i| mesh.positions[t[i] as usize].as_dvec3() + offset);
        let (d, e) = (b - a, c - a);
        let det = d.truncate().perp_dot(e.truncate());
        if det.abs() < 1e-8 {
            continue;
        }
        let gradient =
            limit_gradient(DVec2::new(d.z * e.y - e.z * d.y, d.x * e.z - e.x * d.z) / det);
        for j in 0..3 {
            let (u, v) = (t[j], t[(j + 1) % 3]);
            let entry = edges.entry((u.min(v), u.max(v))).or_insert((
                0,
                [
                    mesh.positions[u as usize].as_dvec3() + offset,
                    mesh.positions[v as usize].as_dvec3() + offset,
                ],
                gradient,
            ));
            entry.0 += 1;
        }
    }
    let mut edges: Vec<_> = edges.into_iter().filter(|(_, v)| v.0 == 1).collect();
    edges.sort_by_key(|(k, _)| *k);
    edges
        .into_iter()
        .map(|(_, (_, points, gradient))| (points, gradient))
        .collect()
}
