//! The part of the ground that can cast a sun shadow. A ray from a point on or over the ground
//! towards the sun goes under the ground only through a face turned away from the sun, so a
//! face sloping less than the sun stands high never needs drawing into a shadow map.

use crate::MeshData;
use glam::Vec3;

/// The slopes (tangents) the ground's faces are sorted by, the steepest first.
const SLOPES: [f32; 7] = [1.0, 0.7, 0.5, 0.35, 0.25, 0.15, 0.08];

/// How many of a mesh's first indices are in faces steeper than each of `SLOPES`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SteepFaces([u32; SLOPES.len()]);

/// Sort a ground mesh's faces, the steepest first (`None`, and the mesh as it was, when it is
/// not one single range).
pub fn steepest_first(mesh: &mut MeshData) -> Option<SteepFaces> {
    let [(0, count, _)] = mesh.ranges[..] else {
        return None;
    };
    if count as usize != mesh.indices.len() {
        return None;
    }
    let class = |t: &[u32]| {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| mesh.positions[i as usize]);
        let n = (b - a).cross(c - a);
        let across = n.truncate().length();
        SLOPES
            .iter()
            .position(|s| across > s * n.z.abs())
            .unwrap_or(SLOPES.len())
    };
    let mut faces: Vec<(usize, [u32; 3])> = mesh
        .indices
        .chunks_exact(3)
        .map(|t| (class(t), [t[0], t[1], t[2]]))
        .collect();
    faces.sort_by_key(|f| f.0);
    let steep = std::array::from_fn(|k| faces.partition_point(|f| f.0 <= k) as u32 * 3);
    mesh.indices.clear();
    mesh.indices.extend(faces.iter().flat_map(|f| f.1));
    Some(SteepFaces(steep))
}

impl SteepFaces {
    /// How many of the mesh's first indices can cast a shadow with the sun in this direction
    /// (`None`: all of them may).
    pub fn casting(&self, sun: Vec3) -> Option<u32> {
        let across = sun.truncate().length();
        let k = SLOPES.iter().position(|s| s * across <= sun.z)?;
        Some(self.0[k])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_face_away_from_the_sun_is_always_among_the_casting_ones() {
        let mut mesh = MeshData::default();
        for k in 0..60u32 {
            let slope = k as f32 * 0.03;
            let turn = k as f32 * 0.7;
            let down = Vec3::new(turn.cos(), turn.sin(), -slope);
            let along = Vec3::new(-turn.sin(), turn.cos(), 0.0);
            mesh.positions.extend([Vec3::ZERO, down, along]);
            mesh.indices.extend([k * 3, k * 3 + 1, k * 3 + 2]);
        }
        mesh.ranges.push((0, 180, 0));
        let before = mesh.indices.clone();
        let steep = steepest_first(&mut mesh).unwrap();
        let mut sorted = mesh.indices.clone();
        sorted.sort();
        assert_eq!(sorted, before);
        for high in [0.03f32, 0.1, 0.2, 0.43, 0.6, 1.2] {
            for turn in 0..16 {
                let turn = turn as f32 * 0.4;
                let sun = Vec3::new(turn.cos(), turn.sin(), high).normalize();
                let casting = steep.casting(sun).unwrap_or(180) as usize;
                for t in mesh.indices[casting..].chunks_exact(3) {
                    let [a, b, c] = [t[0], t[1], t[2]].map(|i| mesh.positions[i as usize]);
                    let n = (b - a).cross(c - a);
                    assert!((n * n.z.signum()).dot(sun) >= 0.0);
                }
            }
        }
        assert_eq!(steep.casting(Vec3::new(1.0, 0.0, 0.05)), None);
        assert!(steep.casting(Vec3::new(0.6, 0.0, 0.8)).unwrap() < 90);
    }

    #[test]
    fn flat_ground_casts_nothing() {
        let mut mesh = crate::build_terrain_mesh(&omsi_map::Terrain::flat());
        let steep = steepest_first(&mut mesh).unwrap();
        assert_eq!(steep.casting(Vec3::new(0.9, 0.0, 0.43)), Some(0));
    }
}
