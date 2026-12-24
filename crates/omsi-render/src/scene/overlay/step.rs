use super::{
    CENTRE_GAP, Flat, ObjectRun, flats::FLATS_PER_SLOT, lies_on, near_gap_side, normal_key,
    projected_overlap,
};
use crate::AlphaMode;
use std::sync::Arc;

impl ObjectRun {
    /// One blended material can lie on several earlier surfaces that face different ways: the
    /// cover over two angled camera monitors, or the text of the destination displays on both
    /// leaning sides of a bus (#5078). Give it a step only if every one of its planes lies on
    /// an earlier surface of the object or just off it (a text a fraction of a millimetre in
    /// front of its panel takes the panel's step as well when it has one plane), so that no
    /// plane of it is lifted off a place of its own, and none that lies behind a surface comes
    /// through it. A plane may stick out past the surface it lies on, as those texts do.
    /// Slots that may have discarded planes are ineligible.
    pub(super) fn lies_on_earlier_everywhere(
        &self,
        flats: &[&Flat],
        alpha: Option<&AlphaMode>,
    ) -> bool {
        alpha == Some(&AlphaMode::Blend)
            && (1..FLATS_PER_SLOT).contains(&flats.len())
            && flats.iter().all(|flat| self.has_earlier_base(flat))
    }

    fn has_earlier_base(&self, flat: &Flat) -> bool {
        let near = [-1, 0, 1];
        [normal_key(flat.normal), normal_key(-flat.normal)]
            .into_iter()
            .flat_map(|key| near.map(|dx| (key.0 + dx, key.1, key.2)))
            .flat_map(|key| near.map(|dy| (key.0, key.1 + dy, key.2)))
            .flat_map(|key| near.map(|dz| (key.0, key.1, key.2 + dz)))
            .filter_map(|key| self.by_normal.get(&key))
            .flatten()
            .any(|&i| {
                let base = &self.flats[i].0;
                // (the base is on the positive side of the surface: that is its back, as a
                // model's front faces are wound clockwise)
                let in_front = near_gap_side(flat, base).is_some_and(|(_, behind)| behind);
                (lies_on(flat, base) || in_front) && projected_overlap(base, flat, CENTRE_GAP)
            })
    }

    pub(super) fn remember_unstepped_flats(&mut self, flats: &[&Flat], mesh: usize) {
        for flat in flats {
            self.by_normal
                .entry(normal_key(flat.normal))
                .or_default()
                .push(self.flats.len());
            self.flats.push((**flat, 0));
            self.flat_caps.push(Arc::from([]));
            self.flat_meshes.push(mesh);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::mesh_flats;
    use super::*;
    use crate::{MeshData, scene::depth_plane};
    use glam::{Mat4, Vec3};

    #[test]
    fn blended_cover_can_step_over_both_angled_screens() {
        let left = Flat {
            slot: 0,
            normal: Vec3::Z,
            orientation: 1.0,
            offset: 0.0,
            lo: Vec3::ZERO,
            hi: Vec3::new(1.0, 1.0, 0.0),
            axis: Vec3::Y,
            half: [0.5; 2],
        };
        let right = Flat {
            slot: 1,
            normal: Vec3::X,
            offset: 2.0,
            lo: Vec3::new(2.0, 0.0, 0.0),
            hi: Vec3::new(2.0, 1.0, 1.0),
            ..left
        };
        for (cover, alpha, expected) in [
            (right, AlphaMode::Blend, 2),
            (right, AlphaMode::Opaque, 0),
            (
                Flat {
                    offset: 2.01,
                    lo: right.lo + Vec3::X * 0.01,
                    hi: right.hi + Vec3::X * 0.01,
                    ..right
                },
                AlphaMode::Blend,
                0,
            ),
        ] {
            let flats = [
                left,
                right,
                Flat { slot: 2, ..left },
                Flat { slot: 3, ..right },
                Flat { slot: 4, ..left },
                Flat { slot: 4, ..cover },
            ];
            let mut materials = [AlphaMode::Opaque; 5];
            materials[4] = alpha;
            let mut run = ObjectRun::default();
            run.begin(None);
            let (levels, _, _) = run.levels_for_materials_with_depth_planes(
                [0; 3],
                0,
                0,
                Mat4::IDENTITY,
                &flats,
                5,
                &materials,
                &[Vec3::Z, Vec3::X, Vec3::Z, Vec3::X, Vec3::ZERO],
            );
            assert_eq!(levels, [0, 0, 1, 1, expected]);
        }
    }

    /// A quad on the side wall at `x`, leaning by `lean` metres a metre, `grown` metres larger
    /// than the display panel all round, its front to the outside; appended to `mesh` as slot 0.
    fn wall_quad(mesh: &mut MeshData, x: f32, lean: f32, grown: f32, cut_other_way: bool) {
        let first = mesh.positions.len() as u32;
        let (y, z) = (-(0.8 + grown) * x.signum(), 0.15 + grown);
        for (y, z) in [(-y, -z), (y, -z), (y, z), (-y, z)] {
            mesh.positions.push(Vec3::new(x + lean * z, y, 2.5 + z));
        }
        let cut = if cut_other_way {
            [0, 1, 3, 1, 2, 3]
        } else {
            [0, 1, 2, 0, 2, 3]
        };
        mesh.indices.extend(cut.map(|i| i + first));
        mesh.ranges = vec![(0, mesh.indices.len() as u32, 0)];
    }

    /// #5078: the panels of the side displays are a mesh each, the text of both is one mesh.
    /// The walls lean towards each other, so the text has no plane of its own.
    #[test]
    fn the_text_of_both_leaning_side_displays_is_over_their_panels() {
        let add = |run: &mut ObjectRun, k: usize, mesh: &MeshData, alpha: AlphaMode| {
            run.levels_for_materials_with_depth_planes(
                [0; 3],
                k as u64,
                k,
                Mat4::IDENTITY,
                &mesh_flats(mesh),
                1,
                &[alpha],
                &depth_plane::normals(mesh),
            )
            .0[0]
        };
        let lean = 0.06;
        for (right_x, alpha, expected) in [
            (1.27, AlphaMode::Blend, 2),
            (1.27, AlphaMode::Opaque, 0),
            // (its right half stands 0.2 mm in front of the panel)
            (1.2702, AlphaMode::Blend, 2),
            // (its right half lies 0.2 mm behind the panel, which hides it)
            (1.2698, AlphaMode::Blend, 0),
            // (its right half stands a centimetre off the wall: on nothing)
            (1.28, AlphaMode::Blend, 0),
        ] {
            let mut run = ObjectRun::default();
            run.begin(None);
            let mut k = 0;
            for (grown, level) in [(0.5, 0), (0.0, 1)] {
                for side in [-1.0, 1.0] {
                    let mut wall = MeshData::default();
                    wall_quad(&mut wall, 1.27 * side, -lean * side, grown, false);
                    assert_eq!(add(&mut run, k, &wall, AlphaMode::Opaque), level);
                    k += 1;
                }
            }
            let mut text = MeshData::default();
            wall_quad(&mut text, -1.27, lean, 0.01, true);
            wall_quad(&mut text, right_x, -lean, 0.01, true);
            assert_eq!(depth_plane::normals(&text), [Vec3::ZERO]);
            assert_eq!(
                add(&mut run, k, &text, alpha),
                expected,
                "{right_x} {alpha:?}"
            );
        }
    }
}
