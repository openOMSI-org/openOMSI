//! What a kerb leaves on a wheel that rubs along it: a short, patchy arc round the wheel.

use super::*;

/// An arc of scuff marks on the outer side of a wheel, in the wheel mesh's own frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scuff {
    /// On the wheel's axis, level with the outer face of its tyre.
    pub centre: Vec3,
    /// Along the axis, out of the vehicle.
    pub outward: Vec3,
    pub radius: f32,
    /// Where the arc starts ([`Scuff::angle`]) and how far round it goes (rad).
    pub from: f32,
    pub sweep: f32,
    /// On the metal of the rim, not on the tyre.
    pub rim: bool,
    pub seed: u32,
}

impl Scuff {
    /// The angle of `dir` round the axis `outward`.
    pub fn angle(outward: Vec3, dir: Vec3) -> f32 {
        let x = outward.any_orthonormal_vector();
        dir.dot(outward.cross(x)).atan2(dir.dot(x))
    }

    fn spoke(&self, angle: f32) -> Vec3 {
        let x = self.outward.any_orthonormal_vector();
        x * angle.cos() + self.outward.cross(x) * angle.sin()
    }
}

/// The overlay of a scuff on `wheel`: grey dust on the rubber, or fine scores in the rim.
pub fn scuff_mesh(wheel: &MeshData, s: &Scuff) -> MeshData {
    let length = s.sweep.abs() * s.radius;
    if !(length > 0.01 && length < 10.0) || !s.centre.is_finite() || !s.outward.is_normalized() {
        return MeshData::default();
    }
    let mut rng = Rng::new(s.seed);
    // (off the radius, width, slot)
    let mut lines: Vec<(f32, f32, u32)> = Vec::new();
    if s.rim {
        for k in 0..5 {
            let slot = if k == 3 { SLOT_DARK } else { SLOT_BRIGHT };
            lines.push((0.007 * rng.s(), 0.0008 + 0.0014 * rng.f(), slot));
        }
        lines.push((0.003 * rng.s(), 0.009, SLOT_FROST));
        // (the tyre beside it took the edge first)
        for _ in 0..7 {
            lines.push((0.015 + 0.05 * rng.f(), 0.0006 + 0.002 * rng.f(), SLOT_FROST));
        }
    } else {
        for _ in 0..14 {
            lines.push((0.025 * rng.s(), 0.0006 + 0.0024 * rng.f(), SLOT_FROST));
        }
    }
    let band = 0.03;
    let near: Vec<[u32; 3]> = wheel
        .indices
        .chunks_exact(3)
        .filter_map(|t| {
            let corners = tri(wheel, t)?.map(|p| {
                let r = p - s.centre;
                (r - s.outward * r.dot(s.outward)).length()
            });
            let most = corners.into_iter().fold(0.0, f32::max);
            // (a big flat face may cross the band with no corner in it)
            (most >= s.radius - band).then_some([t[0], t[1], t[2]])
        })
        .collect();
    let samples = ((length / 0.012).ceil() as usize + 1).clamp(3, 120);
    let mut out = Layers::default();
    for (k, (off, width, slot)) in lines.into_iter().enumerate() {
        let (start, end) = (0.25 * rng.f(), 1.0 - 0.25 * rng.f());
        let lift = 0.0008 + 0.00008 * k as f32;
        let patches = rng.0;
        let mut prev: Option<(Vec3, Vec3)> = None;
        for i in 0..samples {
            let t = i as f32 / (samples - 1) as f32;
            let bare = noise(Vec3::new(t * length * 22.0, k as f32 * 5.0, 0.0), patches) < -0.15;
            let spoke = s.spoke(s.from + s.sweep * t);
            let at = s.centre + spoke * (s.radius + off);
            let hit = (t >= start && t <= end && !bare)
                .then(|| {
                    let above = at + s.outward * 0.05;
                    ray_surface(wheel, &near, above, -s.outward, 0.2, s.outward)
                })
                .flatten();
            let Some((p, n)) = hit else {
                prev = None;
                continue;
            };
            let taper = ((t - start).min(end - t) / 0.12).clamp(0.2, 1.0);
            let across = (spoke - n * spoke.dot(n)).normalize_or_zero();
            let (centre, half) = (p + n * lift, across * (width * taper * 0.5));
            // (not across a step between two faces)
            if let Some((pc, ph)) = prev.filter(|(pc, _)| pc.distance(centre) < 0.03) {
                out.quad(slot, [pc - ph, centre - half, centre + half, pc + ph], n);
            }
            prev = Some((centre, half));
        }
    }
    out.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scuff_lies_on_the_outer_side_along_its_arc_only() {
        // a flat disc, half a metre in radius, that faces +x
        let mut wheel = MeshData::default();
        wheel.positions.push(Vec3::ZERO);
        for k in 0..24 {
            let a = k as f32 / 24.0 * std::f32::consts::TAU;
            wheel.positions.push(Vec3::new(0.0, a.cos(), a.sin()) * 0.5);
            wheel.indices.extend([0, 1 + k, 1 + (k + 1) % 24]);
        }
        wheel.normals = vec![Vec3::X; 25];
        wheel.ranges.push((0, wheel.indices.len() as u32, 0));
        for rim in [false, true] {
            let s = Scuff {
                centre: Vec3::ZERO,
                outward: Vec3::X,
                radius: 0.38,
                from: 1.0,
                sweep: -0.9,
                rim,
                seed: 7,
            };
            let marks = scuff_mesh(&wheel, &s);
            assert!(!marks.indices.is_empty());
            for p in &marks.positions {
                assert!(p.x > 0.0 && p.x < 0.003, "{p:?}");
                assert!((p.length() - 0.38).abs() < 0.08, "{p:?}");
                let a = Scuff::angle(Vec3::X, *p);
                assert!((0.05..=1.05).contains(&a), "{a}");
            }
            let behind = Scuff {
                outward: -Vec3::X,
                ..s
            };
            assert!(scuff_mesh(&wheel, &behind).indices.is_empty());
        }
    }
}
