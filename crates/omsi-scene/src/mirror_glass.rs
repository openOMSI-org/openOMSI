//! What a mirror's picture is shown on: the glass surface(s) the model analysis
//! notes per mirror (`note_mirror_aspect`, called from the vehicle upload), which
//! candidate the bus's current variant draws, and the train numbering of the
//! `reflexionN` pictures.

use super::*;

/// Where the glass that shows a mirror's picture is and how the picture lies on it, in the
/// bus's frame (x right, y forward, z up). One surface per candidate: a model may carry several
/// meshes showing the same mirror picture under mutually exclusive `[visible]` variants
/// (the Solaris cab monitors: `Monitors_Refl` against `MonitorsPixel_Refl`), of which only
/// one is drawn - `visible` holds that mesh's conditions, and `pick_mirror_glass` takes the
/// candidate the bus currently shows.
#[derive(Clone, Debug)]
pub struct MirrorGlass {
    pub centre: glam::Vec3,
    /// How the position moves with the texture's u and v.
    pub du: glam::Vec3,
    pub dv: glam::Vec3,
    /// How much of the picture the mesh uses.
    pub uv_area: f32,
    /// The mesh this glass was read from (dedupe when a vehicle is re-uploaded).
    pub mesh: String,
    /// Its material slot in that mesh.
    pub slot: u32,
    /// Which disconnected surface of the slot this is (0-based, first-appearance
    /// order): one slot may carry two glasses - a double mirror's upper and lower.
    pub part: u32,
    /// Its `[visible]` groups (`MeshDef::visible_groups`); empty: shown unconditionally.
    pub visible: Vec<Vec<omsi_model::VisibleCond>>,
}

/// The glass of a mirror that the vehicle's current state draws: among the candidates whose
/// mesh `[visible]` conditions hold (a missing variable's condition is ignored, a mesh with
/// no condition always qualifies), the one using most of the picture. If none qualifies,
/// every candidate sits on a mesh variant this bus does not draw (its picture belongs to
/// another variant): the mirror has no glass here, and `None` says so - picking the hidden
/// candidate anyway would test and redraw a surface that is not on the vehicle.
pub fn pick_mirror_glass(
    cands: &[MirrorGlass],
    var: impl Fn(&str) -> Option<f32>,
) -> Option<MirrorGlass> {
    shown_mirror_glasses(cands, var).into_iter().max_by(|a, b| {
        a.uv_area
            .partial_cmp(&b.uv_area)
            .unwrap_or(std::cmp::Ordering::Equal)
    })
}

/// Every candidate of a mirror that the vehicle's current state draws (the `shown`
/// half of `pick_mirror_glass`): a mirror may have several - both glasses of a double
/// mirror share one slot's picture, and the picture must redraw while either is in
/// view - where the pick takes the largest alone.
pub fn shown_mirror_glasses(
    cands: &[MirrorGlass],
    var: impl Fn(&str) -> Option<f32>,
) -> Vec<MirrorGlass> {
    cands
        .iter()
        .filter(|g| {
            g.visible.is_empty()
                || g.visible.iter().any(|group| {
                    group
                        .iter()
                        .all(|c| var(&c.variable).is_none_or(|x| c.holds(x)))
                })
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod own_mirror_tests {
    /// Every car's mirrors show its own cameras, a number past them stays the train's.
    #[test]
    fn a_cars_mirror_is_its_own_camera_in_the_trains_numbering() {
        assert_eq!(super::own_mirror(0, 0, 2), 0, "the head car");
        assert_eq!(
            super::own_mirror(1, 2, 2),
            3,
            "the second car's second mirror"
        );
        assert_eq!(
            super::own_mirror(5, 2, 2),
            5,
            "a screen showing another car's camera"
        );
        assert_eq!(
            super::own_mirror(0, 2, 0),
            0,
            "a car with no camera of its own"
        );
    }
}

/// `reflexionN.bmp`: the texture drawn by reflection camera N of the vehicle.
pub(super) fn mirror_index(name: &str) -> Option<usize> {
    let n = name.trim().to_ascii_lowercase();
    let rest = n.strip_prefix("reflexion")?;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

/// The train's mirror picture a car's `reflexionN.bmp` shows. The train numbers its cameras
/// on from car to car (`render_mirrors`); a number past the car's own is a screen showing
/// another car's camera.
pub(super) fn own_mirror(n: usize, base: usize, own: usize) -> usize {
    if n < own { base + n } else { n }
}

impl World {
    /// The shape of the glass that shows mirror `i`'s picture: material `slot` of `data`. How far
    /// the position moves for a step of the texture coordinates across and down, over a
    /// triangle at a time (area weighted), times the part of the picture the mesh uses.
    pub fn note_mirror_aspect(
        &self,
        i: usize,
        data: &MeshData,
        slot: usize,
        mesh_file: &str,
        visible: Vec<Vec<omsi_model::VisibleCond>>,
    ) {
        // the slot's triangles, grouped into the surfaces they lie on: one slot may
        // carry two disjoint glasses (the Neoman's double left mirror - an upper and
        // a lower glass in a single reflexion0 slot); averaging them together put
        // the centre between the glasses, in view for neither.
        let mut tris: Vec<[u32; 3]> = Vec::new();
        for &(first, count, mat) in &data.ranges {
            if mat as usize != slot {
                continue;
            }
            let end = ((first + count) as usize).min(data.indices.len());
            for tri in data.indices[(first as usize).min(end)..end].chunks_exact(3) {
                tris.push([tri[0], tri[1], tri[2]]);
            }
        }
        if tris.is_empty() {
            return;
        }
        // connected components over shared vertex indices, in first-appearance order
        let mut parent: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
        fn find(parent: &mut std::collections::HashMap<u32, u32>, mut x: u32) -> u32 {
            while parent[&x] != x {
                let n = parent[&x];
                parent.insert(x, n);
                x = n;
            }
            x
        }
        fn union(parent: &mut std::collections::HashMap<u32, u32>, a: u32, b: u32) {
            let (ra, rb) = (find(parent, a), find(parent, b));
            if ra != rb {
                parent.insert(ra, rb);
            }
        }
        for tri in &tris {
            for &v in tri {
                parent.entry(v).or_insert(v);
            }
        }
        for tri in &tris {
            union(&mut parent, tri[0], tri[1]);
            union(&mut parent, tri[1], tri[2]);
        }
        let mut groups: Vec<Vec<[u32; 3]>> = Vec::new();
        let mut group_of: std::collections::HashMap<u32, usize> = std::collections::HashMap::new();
        for tri in &tris {
            let root = find(&mut parent, tri[0]);
            match group_of.get(&root) {
                Some(&gi) => groups[gi].push(*tri),
                None => {
                    group_of.insert(root, groups.len());
                    groups.push(vec![*tri]);
                }
            }
        }
        // a triangle soup (no shared vertices) would make every triangle its own
        // group: fall back to the slot as a whole
        if groups.len() == tris.len() {
            groups = vec![std::mem::take(&mut tris)];
        }
        let mut best_aspect: Option<(f64, f32)> = None;
        for (part, group) in groups.iter().enumerate() {
            let (mut tu, mut tv, mut area) = (0.0f64, 0.0f64, 0.0f64);
            let (mut umin, mut umax, mut vmin, mut vmax) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
            // the glass's middle and the way the texture's axes lie on it, in the bus's frame
            let (mut centre, mut vertices) = (glam::Vec3::ZERO, 0.0f32);
            let (mut du, mut dv) = (glam::Vec3::ZERO, glam::Vec3::ZERO);
            for tri in group {
                let (Some(&a), Some(&b), Some(&c)) = (
                    data.positions.get(tri[0] as usize),
                    data.positions.get(tri[1] as usize),
                    data.positions.get(tri[2] as usize),
                ) else {
                    continue;
                };
                let (Some(&ua), Some(&ub), Some(&uc)) = (
                    data.uvs.get(tri[0] as usize),
                    data.uvs.get(tri[1] as usize),
                    data.uvs.get(tri[2] as usize),
                ) else {
                    continue;
                };
                for uv in [ua, ub, uc] {
                    umin = umin.min(uv.x);
                    umax = umax.max(uv.x);
                    vmin = vmin.min(uv.y);
                    vmax = vmax.max(uv.y);
                }
                let (e1, e2) = (b - a, c - a);
                let (d1, d2) = (ub - ua, uc - ua);
                let det = d1.x * d2.y - d1.y * d2.x;
                if det.abs() < 1e-9 {
                    continue;
                }
                let t = (e1 * d2.y - e2 * d1.y) / det;
                let v = (e2 * d1.x - e1 * d2.x) / det;
                let w = e1.cross(e2).length() as f64;
                // area-weighted centre: a plain vertex average follows how densely the
                // mesh is subdivided (the cab screens' centres landed above their glass,
                // off the picture while the glass itself showed) - the centroid of the
                // covered surface does not
                centre += (a + b + c) * (w / 3.0) as f32;
                vertices += w as f32;
                du += t * w as f32;
                dv += v * w as f32;
                tu += t.length() as f64 * w;
                tv += v.length() as f64 * w;
                area += w;
            }
            if area <= 0.0 || umax <= umin || vmax <= vmin || tv <= 0.0 {
                continue;
            }
            let aspect =
                ((tu / area) * (umax - umin) as f64) / ((tv / area) * (vmax - vmin) as f64);
            if !aspect.is_finite() || !(0.15..=6.0).contains(&aspect) {
                continue;
            }
            if best_aspect.is_none_or(|(a, _)| area > a) {
                best_aspect = Some((area, aspect as f32));
            }
            // (a mirror's material may also cover a bit of its housing, with the texture
            // coordinates all in one place: such a surface fails the checks above, or
            // uses next to none of the picture)
            let uv_area = (umax - umin) * (vmax - vmin);
            let cand = MirrorGlass {
                mesh: mesh_file.to_string(),
                slot: slot as u32,
                part: part as u32,
                visible: visible.clone(),
                centre: if vertices > 1e-12 {
                    centre / vertices
                } else {
                    centre
                },
                // du/dv accumulated ∂pos/∂u,∂pos/∂v weighted by triangle area: divide
                // the area back out and scale by the UV range the glass uses, so du/dv
                // are the glass's full width/height vectors (the app sizes the mirror
                // textures by the glass's footprint on screen from these)
                du: du * ((umax - umin) / area as f32),
                dv: dv * ((vmax - vmin) / area as f32),
                uv_area,
            };
            let mut g = self.mirror_glass.lock();
            if g.len() <= i {
                g.resize(i + 1, Vec::new());
            }
            // a re-uploaded vehicle notes the same mesh again: keep one candidate per
            // mesh+slot+visible conditions+part (the same file listed under two
            // variants keeps both, or the second listing would overwrite the first's
            // conditions; the two glasses of a double mirror likewise stay apart)
            if let Some(old) = g[i].iter_mut().find(|o| {
                o.mesh == cand.mesh
                    && o.slot == cand.slot
                    && o.visible == cand.visible
                    && o.part == cand.part
            }) {
                *old = cand;
            } else {
                g[i].push(cand);
            }
        }
        // the panel aspect follows the slot's largest surface
        if let Some((_, aspect)) = best_aspect {
            let mut g = self.mirror_aspect.lock();
            if g.len() <= i {
                g.resize(i + 1, 0.0);
            }
            g[i] = aspect;
        }
    }
}
