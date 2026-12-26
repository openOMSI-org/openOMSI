//! Which of the panes' films carry the snow while it snows.

use super::{SIZE, pane_depth, pane_pixel};
use glam::Vec3;
use omsi_geometry::MeshData;

/// A film's mesh, its points on the pane's grid and their bounds (`film_points_in_cab`), and
/// the side it is seen from (`glass_faces`).
pub(super) type Layer<'a> = (usize, &'a [Vec3], [f32; 4], f32);

/// The side the glass of a slot is drawn from: 1 from outside the vehicle, -1 from inside, 0
/// from both (nothing culled, see `culls_back_faces` in omsi-render, or faces both ways).
pub(super) fn glass_faces(data: &MeshData, slot: usize, to_vehicle: glam::Mat4, side: bool) -> f32 {
    if !data.one_sided || to_vehicle.determinant() <= 0.0 {
        return 0.0;
    }
    let (mut out, mut inward) = (0.0f32, 0.0f32);
    for &(start, count, _) in data.ranges.iter().filter(|r| r.2 as usize == slot) {
        for i in data.indices[start as usize..(start + count) as usize].chunks_exact(3) {
            let [a, b, c] =
                [i[0], i[1], i[2]].map(|k| to_vehicle.transform_point3(data.positions[k as usize]));
            let axis = if side { Vec3::X } else { Vec3::Y };
            // (clockwise is the front)
            let area = (c - a).cross(b - a).dot(axis) * (a + b + c).dot(axis).signum();
            out += area.max(0.0);
            inward -= area.min(0.0);
        }
    }
    if out.min(inward) * 4.0 > out.max(inward) {
        0.0
    } else {
        (out - inward).signum()
    }
}

/// Which of the rain films' layers lie under another one. A bus's glass is often two meshes,
/// its outer face and its inner one, each with its films, and the two split the glass into
/// their slots each their own way (the EN92's windscreen: the wipers' fields on the outer
/// one, a band across on the inner). The rain drawn on both hardly showed it; the snow, a
/// layer of its own cover on each, was twice as thick where the two overlapped and showed
/// every edge where they split the glass differently - straight seams over the windscreen.
/// The snow lies once, on the outer face. A layer is under when most of its glass has
/// another layer's within five centimetres in front of it (further from the vehicle's
/// middle along the pane's depth), or at the same depth on a layer listed before it.
/// Only a layer seen from every side this one is seen from hides it (`glass_faces`): an outer
/// face culled from the cab left the glass clear in there (#5020).
pub(super) fn under_layers(layers: &[Layer], transforms: &[glam::Mat4]) -> Vec<bool> {
    let hides = |over: f32, under: f32| over == 0.0 || over == under;
    let world = |mesh: usize| {
        transforms
            .get(mesh)
            .copied()
            .unwrap_or(glam::Mat4::IDENTITY)
    };
    layers
        .iter()
        .enumerate()
        .map(|(i, &(mi, pi, bi, fi))| {
            let to_vehicle = world(mi);
            let others: Vec<(usize, glam::Mat4, glam::Mat4, &Layer)> = layers
                .iter()
                .enumerate()
                .filter(|&(j, l)| j != i && (l.2[2] < 0.0) == (bi[2] < 0.0) && hides(l.3, fi))
                .map(|(j, l)| (j, world(l.0).inverse() * to_vehicle, world(l.0), l))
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
                    let over = others.iter().any(|&(j, to_j, from_j, &(_, pj, bj, fj))| {
                        let q = to_j.transform_point3(p);
                        let px = pane_pixel(q, bj).floor();
                        if px.x < 0.0 || px.y < 0.0 || px.x >= SIZE as f32 || px.y >= SIZE as f32 {
                            return false;
                        }
                        let o = pj[px.y as usize * SIZE + px.x as usize];
                        if !o.is_finite() || (pane_depth(o, bj) - pane_depth(q, bj)).abs() > 0.05 {
                            return false;
                        }
                        let other = pane_depth(from_j.transform_point3(o), bi).abs();
                        // (where only the other one can hide, it does so from either side)
                        !hides(fi, fj) || other > depth + 0.003 || (other >= depth - 0.003 && j < i)
                    });
                    covered += usize::from(over);
                }
            }
            glass > 0 && covered * 2 > glass
        })
        .collect()
}
