//! The layers of a bus's glass: which of them the settled snow is drawn on.

use super::{SIZE, pane_depth, pane_pixel};
use glam::{Vec2, Vec3};
use omsi_geometry::MeshData;

/// A rain film's layer for `under_layers`.
pub(super) type PaneLayer<'a> = (usize, &'a [Vec3], [f32; 4], Vec<u8>);

/// Which of the rain films' layers lie under another one. A bus's glass is often two meshes,
/// its outer face and its inner one, each with its films, and the two split the glass into
/// their slots each their own way (the EN92's windscreen: the wipers' fields on the outer
/// one, a band across on the inner). The rain drawn on both hardly showed it; the snow, a
/// layer of its own cover on each, was twice as thick where the two overlapped and showed
/// every edge where they split the glass differently - straight seams over the windscreen.
/// The snow lies once, on the outer face. A layer is under when most of its glass has
/// another layer's within five centimetres in front of it (further from the vehicle's
/// middle along the pane's depth), or at the same depth on a layer listed before it - and
/// that one is seen from every side it is seen from: a windscreen of two one-sided meshes
/// lost its snow from the street or from the cab (#5020).
/// `layers`: each one's mesh, its points on the pane's grid, their bounds
/// (`film_points_in_cab`) and the sides they are seen from (`pane_faces`).
pub(super) fn under_layers(layers: &[PaneLayer], transforms: &[glam::Mat4]) -> Vec<bool> {
    let world = |mesh: usize| {
        transforms
            .get(mesh)
            .copied()
            .unwrap_or(glam::Mat4::IDENTITY)
    };
    layers
        .iter()
        .enumerate()
        .map(|(i, (mi, pi, bi, fi))| {
            let (to_vehicle, bi) = (world(*mi), *bi);
            let axis = if bi[2] < 0.0 { Vec3::X } else { Vec3::Y };
            let others: Vec<_> = layers
                .iter()
                .enumerate()
                .filter(|(j, (_, _, bj, _))| *j != i && (bj[2] < 0.0) == (bi[2] < 0.0))
                .map(|(j, (mj, pj, bj, fj))| {
                    let to_j = world(*mj).inverse() * to_vehicle;
                    // (a mesh turned round has its sides the other way)
                    let turned = pane_depth(to_j.transform_vector3(axis), *bj) < 0.0;
                    (j, to_j, world(*mj), *pj, *bj, fj, turned)
                })
                .collect();
            if others.is_empty() {
                return false;
            }
            let (mut glass, mut covered) = (0usize, 0usize);
            // (every other point of the grid each way: a quarter of them tell it)
            for y in (0..SIZE).step_by(2) {
                for x in (0..SIZE).step_by(2) {
                    let p = pi[y * SIZE + x];
                    if !p.is_finite() {
                        continue;
                    }
                    glass += 1;
                    let depth = pane_depth(to_vehicle.transform_point3(p), bi).abs();
                    let seen = fi[y * SIZE + x];
                    let over = others.iter().any(|&(j, to_j, from_j, pj, bj, fj, turned)| {
                        let q = to_j.transform_point3(p);
                        let px = pane_pixel(q, bj).floor();
                        if px.x < 0.0 || px.y < 0.0 || px.x >= SIZE as f32 || px.y >= SIZE as f32 {
                            return false;
                        }
                        let cell = px.y as usize * SIZE + px.x as usize;
                        let faces = match fj[cell] {
                            f @ (1 | 2) if turned => 3 - f,
                            f => f,
                        };
                        if seen & !faces != 0 {
                            return false;
                        }
                        let o = pj[cell];
                        if !o.is_finite() || (pane_depth(o, bj) - pane_depth(q, bj)).abs() > 0.05 {
                            return false;
                        }
                        let other = pane_depth(from_j.transform_point3(o), bi).abs();
                        other > depth + 0.003 || (other >= depth - 0.003 && j < i)
                    });
                    covered += usize::from(over);
                }
            }
            glass > 0 && covered * 2 > glass
        })
        .collect()
}

/// From which sides each point of a pane's grid is seen: bit 1 from further along the pane's
/// depth axis, bit 2 from the other way. A content mesh shows a triangle only from the side
/// it faces (`one_sided_primitive`: clockwise, so against the cross product here). Only the
/// glass at the point counts: a bus's left and right windows share one slot and one grid.
pub(super) fn pane_faces(
    data: &MeshData,
    slot: usize,
    points: &[Vec3],
    bounds: [f32; 4],
) -> Vec<u8> {
    let mut faces = vec![0u8; SIZE * SIZE];
    for i in data
        .ranges
        .iter()
        .filter(|r| r.2 as usize == slot)
        .flat_map(|&(start, count, _)| {
            data.indices[start as usize..(start + count) as usize].chunks_exact(3)
        })
    {
        let [a, b, c] = [i[0], i[1], i[2]].map(|k| data.positions[k as usize]);
        let seen = if !data.one_sided {
            3
        } else if pane_depth((c - a).cross(b - a), bounds) > 0.0 {
            1
        } else {
            2
        };
        let depths = Vec3::from([a, b, c].map(|p| pane_depth(p, bounds)));
        let [a, b, c] = [a, b, c].map(|p| pane_pixel(p, bounds) - 0.5);
        let det = (b - a).perp_dot(c - a);
        if det.abs() < 1e-8 {
            continue;
        }
        let last = Vec2::splat((SIZE - 1) as f32);
        let lo = a.min(b).min(c).floor().clamp(Vec2::ZERO, last);
        let hi = a.max(b).max(c).ceil().clamp(Vec2::ZERO, last);
        for y in lo.y as usize..=hi.y as usize {
            for x in lo.x as usize..=hi.x as usize {
                let p = Vec2::new(x as f32, y as f32);
                let u = (p - a).perp_dot(c - a) / det;
                let v = (b - a).perp_dot(p - a) / det;
                let depth = depths.dot(Vec3::new(1.0 - u - v, u, v));
                let cell = y * SIZE + x;
                if u >= -0.001
                    && v >= -0.001
                    && u + v <= 1.001
                    && (depth - pane_depth(points[cell], bounds)).abs() < 0.003
                {
                    faces[cell] |= seen;
                }
            }
        }
    }
    faces
}
