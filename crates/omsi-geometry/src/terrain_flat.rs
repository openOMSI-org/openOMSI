//! Flat ground in few triangles. A tile's ground is a grid of 60 x 60 cells, and on most maps
//! nearly all of it lies in a plane.

use crate::MeshData;
use glam::{DVec3, Vec3};

/// How far (metres) a vertex may lie off its block's plane, and its normal off the plane's.
const OFF_PLANE: f32 = 0.002;
const OFF_NORMAL: f32 = 0.01;

/// Draw the plane blocks of a ground mesh from [`crate::build_terrain_mesh`] as fans. A block's
/// side keeps all its vertices where a block that is not plane, or the next tile, meets it: no
/// vertex lies on a longer edge, which would let the sky through. A block the rim of a hole
/// passes stays whole: the ground comes down to the rim within one cell.
pub fn merge_flat_ground(mesh: &mut MeshData, rims: &[Vec<DVec3>]) {
    let samples = mesh.positions.len().isqrt();
    let cells = samples.saturating_sub(1);
    let grid = samples * samples == mesh.positions.len() && mesh.indices.len() == cells * cells * 6;
    let Some(size) = (3..=6).rev().find(|b| cells > 0 && cells % b == 0) else {
        return;
    };
    if !grid {
        return;
    }
    let blocks = cells / size;
    let at = |i: usize, j: usize| j * samples + i;
    let is_flat = |bi: usize, bj: usize| {
        let (i, j) = (bi * size, bj * size);
        let origin = mesh.positions[at(i, j)];
        let (lo, hi) = (
            origin.truncate(),
            mesh.positions[at(i + size, j + size)].truncate(),
        );
        let passed = rims.iter().any(|rim| {
            (0..rim.len()).any(|k| {
                let [a, b] = [k, (k + 1) % rim.len()].map(|k| rim[k].truncate().as_vec2());
                a.min(b).cmple(hi).all() && a.max(b).cmpge(lo).all()
            })
        });
        if passed {
            return false;
        }
        let normal = (mesh.positions[at(i + size, j)] - origin)
            .cross(mesh.positions[at(i, j + size)] - origin)
            .normalize_or(Vec3::Z);
        (0..=size).all(|dj| {
            (0..=size).all(|di| {
                let k = at(i + di, j + dj);
                (mesh.positions[k] - origin).dot(normal).abs() <= OFF_PLANE
                    && mesh.normals[k].distance(normal) <= OFF_NORMAL
            })
        })
    };
    let flat: Vec<bool> = (0..blocks * blocks)
        .map(|k| is_flat(k % blocks, k / blocks))
        .collect();
    if !flat.contains(&true) {
        return;
    }
    let bare = |bi: isize, bj: isize| {
        let inside = |b: isize| (0..blocks as isize).contains(&b);
        inside(bi) && inside(bj) && flat[bj as usize * blocks + bi as usize]
    };
    let mut indices = Vec::new();
    for (k, &flat) in flat.iter().enumerate() {
        let (bi, bj) = (k % blocks, k / blocks);
        let (i, j) = (bi * size, bj * size);
        if !flat {
            for row in j..j + size {
                let first = (row * cells + i) * 6;
                indices.extend_from_slice(&mesh.indices[first..first + size * 6]);
            }
            continue;
        }
        let (x, y) = (bi as isize, bj as isize);
        let sides = [
            (bare(x, y - 1), (i, j), (1, 0)),
            (bare(x + 1, y), (i + size, j), (0, 1)),
            (bare(x, y + 1), (i + size, j + size), (-1, 0)),
            (bare(x - 1, y), (i, j + size), (0, -1)),
        ];
        let mut rim = Vec::with_capacity(size * 4);
        for (bare, (i, j), (di, dj)) in sides {
            for step in 0..if bare { 1 } else { size as isize } {
                let (i, j) = (i as isize + di * step, j as isize + dj * step);
                rim.push(at(i as usize, j as usize) as u32);
            }
        }
        let centre = at(i + size / 2, j + size / 2) as u32;
        for (n, &a) in rim.iter().enumerate() {
            indices.extend_from_slice(&[centre, a, rim[(n + 1) % rim.len()]]);
        }
    }
    mesh.indices = indices;
    mesh.ranges = vec![(0, mesh.indices.len() as u32, mesh.ranges[0].2)];
    drop_unused_vertices(mesh);
}

fn drop_unused_vertices(mesh: &mut MeshData) {
    let mut place = vec![u32::MAX; mesh.positions.len()];
    for &i in &mesh.indices {
        place[i as usize] = 0;
    }
    let mut kept = 0;
    for (old, new) in place.iter_mut().enumerate() {
        if *new == 0 {
            *new = kept as u32;
            mesh.positions[kept] = mesh.positions[old];
            mesh.normals[kept] = mesh.normals[old];
            mesh.uvs[kept] = mesh.uvs[old];
            kept += 1;
        }
    }
    mesh.positions.truncate(kept);
    mesh.normals.truncate(kept);
    mesh.uvs.truncate(kept);
    for i in &mut mesh.indices {
        *i = place[*i as usize];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use omsi_map::Terrain;
    use std::collections::HashSet;

    fn merged(height: impl Fn(usize, usize) -> f32) -> (MeshData, MeshData) {
        let mut terrain = Terrain::flat();
        let n = terrain.cells + 1;
        terrain.heights = (0..n * n).map(|k| height(k % n, k / n)).collect();
        let full = crate::build_terrain_mesh(&terrain);
        let mut mesh = full.clone();
        merge_flat_ground(&mut mesh, &[]);
        (full, mesh)
    }

    /// Every edge is shared by two faces, or lies on the tile's rim between two neighbouring
    /// vertices of the full grid; every vertex is one of the full mesh.
    fn check(full: &MeshData, mesh: &MeshData) {
        let known: HashSet<_> = (full.positions.iter())
            .map(|p| p.to_array().map(f32::to_bits))
            .collect();
        assert!((mesh.positions.iter()).all(|p| known.contains(&p.to_array().map(f32::to_bits))));
        let (last, cell) = (full.positions.last().unwrap().x, full.positions[1].x);
        let edges: HashSet<(u32, u32)> = (mesh.indices.chunks_exact(3))
            .flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])])
            .collect();
        assert_eq!(edges.len(), mesh.indices.len(), "a face lies over another");
        for &(a, b) in &edges {
            if edges.contains(&(b, a)) {
                continue;
            }
            let [a, b] = [a, b].map(|k| mesh.positions[k as usize].truncate());
            let rim = (a.x == b.x && (a.x == 0.0 || a.x == last))
                || (a.y == b.y && (a.y == 0.0 || a.y == last));
            assert!(rim && a.distance(b) < cell * 1.01, "a gap at {a} - {b}");
        }
        let area = |m: &MeshData| -> f32 {
            (m.indices.chunks_exact(3))
                .map(|t| {
                    let [a, b, c] = [t[0], t[1], t[2]].map(|k| m.positions[k as usize].truncate());
                    let twice = (b - a).perp_dot(c - a);
                    assert!(twice > 0.0, "a face lies upside down");
                    twice / 2.0
                })
                .sum()
        };
        assert!((area(full) - area(mesh)).abs() < area(full) * 1e-4);
    }

    #[test]
    fn plane_ground_takes_a_tenth_of_the_triangles() {
        for slope in [0.0, 0.3] {
            let (full, mesh) = merged(|i, _| i as f32 * slope);
            check(&full, &mesh);
            assert!(mesh.indices.len() * 10 < full.indices.len());
            assert!(mesh.positions.len() * 8 < full.positions.len());
        }
    }

    #[test]
    fn a_hill_keeps_its_faces_and_meets_the_plane_without_a_gap() {
        let (full, mesh) = merged(|i, j| {
            let away = (i as f32 - 23.0).hypot(j as f32 - 31.0);
            (9.0 - away).max(0.0)
        });
        check(&full, &mesh);
        assert!(mesh.indices.len() * 2 < full.indices.len());
        let top = |m: &MeshData| m.positions.iter().map(|p| p.z).fold(0.0, f32::max);
        assert_eq!(top(&mesh), top(&full));
        let raised = |m: &MeshData| m.positions.iter().filter(|p| p.z > 0.01).count();
        assert_eq!(raised(&mesh), raised(&full));
    }

    #[test]
    fn uneven_ground_stays_as_it_is() {
        let (full, mesh) = merged(|i, j| ((i * 7 + j * 13) % 5) as f32 * 0.1);
        assert_eq!(mesh.indices, full.indices);
        assert_eq!(mesh.positions, full.positions);
    }
}
