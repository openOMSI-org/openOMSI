//! The order between a tile's objects: Omsi.exe draws them one after the other with LESSEQUAL,
//! so of two surfaces in one plane the one placed later is seen.

use super::{
    CENTRE_GAP, Flat, MAX_LEVEL, PLANE_GAP, boxes_overlap, canonical, facing, lies_on, mesh_flats,
    projected_overlap,
};
use crate::MeshData;
use crate::scene::RenderPhase;
use glam::{Mat4, Vec3};

/// How far (m) in front of another object's surface a step of that surface may still reach.
const FRONT_GAP: f32 = 5e-3;
/// How far (m) two surfaces have to overlap: plates laid edge to edge are not on each other.
const OVERLAP: f32 = 0.02;
/// How far (m) over a pulled surface one is still covered by it from above.
const PULLED_OVER: f32 = 0.03;
/// How high (m) an object lying on the ground is at most: a footway, a kerb, not a house.
const LOW: f32 = 0.5;
/// The surfaces kept of a model, the largest first.
const FLATS_PER_OBJECT: usize = 48;

/// `f` placed with `transform` (`normal_m`: its inverse, transposed).
pub(super) fn placed_flat(f: &Flat, transform: Mat4, normal_m: Mat4) -> Option<Flat> {
    let n = normal_m.transform_vector3(f.normal).try_normalize()?;
    let source_normal = normal_m
        .transform_vector3(f.normal * f.orientation)
        .try_normalize()?;
    let p = transform.transform_point3(f.normal * f.offset);
    let (normal, offset) = canonical(n, n.dot(p));
    let corners = (0..8).map(|c| {
        let pick = |bit: usize, lo: f32, hi: f32| if c & bit != 0 { hi } else { lo };
        transform.transform_point3(Vec3::new(
            pick(1, f.lo.x, f.hi.x),
            pick(2, f.lo.y, f.hi.y),
            pick(4, f.lo.z, f.hi.z),
        ))
    });
    let (lo, hi) = corners.fold(
        (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
        |(lo, hi), c| (lo.min(c), hi.max(c)),
    );
    let (axis, across) = (
        transform.transform_vector3(f.axis),
        transform.transform_vector3(f.normal.cross(f.axis)),
    );
    let half = [f.half[0] * axis.length(), f.half[1] * across.length()];
    Some(Flat {
        slot: f.slot,
        normal,
        orientation: if normal.dot(source_normal) < 0.0 {
            -1.0
        } else {
            1.0
        },
        offset,
        lo,
        hi,
        axis: axis.try_normalize().unwrap_or(f.axis),
        half,
    })
}

/// The larger flat surfaces of a model, in its own frame.
#[derive(Debug, Default)]
pub struct ObjectFlats(Vec<Flat>);

impl ObjectFlats {
    pub fn of<'a>(meshes: impl Iterator<Item = &'a MeshData>) -> Self {
        let mut flats = Vec::new();
        for (i, mesh) in meshes.enumerate() {
            flats.extend(mesh_flats(mesh).into_iter().map(|f| Flat {
                // (one number for the mesh and its slot: they only have to be told apart)
                slot: ((i as u32) << 12) | (f.slot & 0xfff),
                ..f
            }));
        }
        let size = |f: &Flat| f.half[0] * f.half[1];
        flats.sort_by(|a, b| size(b).total_cmp(&size(a)));
        flats.truncate(FLATS_PER_OBJECT);
        flats.shrink_to_fit();
        Self(flats)
    }
}

/// An object of a tile for `object_layers`.
pub struct LayerObject<'a> {
    pub flats: &'a ObjectFlats,
    /// Its place in the tile.
    pub transform: Mat4,
    pub phase: RenderPhase,
    /// Lies on the ground: pulled towards the eye, and no steps between its own surfaces.
    pub surface: bool,
    /// Pulled towards the eye as well, with its own steps.
    pub paint: bool,
}

/// How an object of a tile is drawn over the ones it lies on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ObjectLayer {
    /// Its depth step, at most `MAX_LEVEL`.
    pub step: u8,
    /// Low, and lying on a pulled object: pulled as that one is.
    pub pulled: bool,
}

struct Placed {
    flats: Vec<Flat>,
    lo: Vec3,
    hi: Vec3,
    order: (u8, usize),
    pulled: bool,
    surface: bool,
}

/// The steps the surfaces of `object` lying in `flat`'s plane under `over` may take themselves.
fn own_steps(object: &Placed, flat: &Flat, over: &Flat) -> u8 {
    if object.surface {
        return 0;
    }
    let mut slots: Vec<u32> = object
        .flats
        .iter()
        .filter(|g| lies_on(g, flat) && boxes_overlap(g, over, FRONT_GAP))
        .map(|g| g.slot)
        .collect();
    slots.sort_unstable();
    slots.dedup();
    (slots.len().saturating_sub(1)).min(MAX_LEVEL as usize) as u8
}

/// Calls `f` with each two objects (in the order of their lowest x) whose boxes are within `gap`.
fn near_pairs(placed: &[Placed], gap: f32, mut f: impl FnMut(usize, usize)) {
    for (i, a) in placed.iter().enumerate() {
        for (j, b) in placed.iter().enumerate().skip(i + 1) {
            if b.lo.x > a.hi.x + gap {
                break;
            }
            let gap = Vec3::splat(gap);
            if (a.lo - gap).cmple(b.hi).all() && (b.lo - gap).cmple(a.hi).all() {
                f(i, j);
            }
        }
    }
}

/// The signed distance of `f`'s middle in front of `g`, seen from the side `g` faces.
fn ahead_of(f: &Flat, g: &Flat) -> f32 {
    let centre = (f.lo + f.hi) * 0.5;
    (g.normal.dot(centre) - g.offset) * g.orientation
}

/// `facing` for two surfaces of different objects that are seen from the same side.
fn over_each_other(f: &Flat, g: &Flat, gap: f32) -> Option<(f32, f32)> {
    facing(f, g, gap).filter(|&(_, tilt)| {
        tilt < PLANE_GAP
            && f.normal.dot(g.normal) * f.orientation * g.orientation > 0.0
            && projected_overlap(f, g, OVERLAP)
    })
}

/// Whether the low object `a` lies on `ground`.
fn lies_on_ground(a: &Placed, ground: &Placed) -> bool {
    a.hi.z - a.lo.z <= LOW
        && a.flats
            .iter()
            .filter(|f| f.normal.z * f.orientation > 0.9)
            .any(|f| {
                ground.flats.iter().any(|g| {
                    over_each_other(f, g, PULLED_OVER).is_some()
                        && (-CENTRE_GAP..=PULLED_OVER).contains(&ahead_of(f, g))
                })
            })
}

/// How each object of a tile (in the tile's order) is drawn over the ones it lies on.
pub fn object_layers(objects: &[LayerObject]) -> Vec<ObjectLayer> {
    let mut placed: Vec<Placed> = objects
        .iter()
        .enumerate()
        .filter_map(|(i, o)| {
            let normals = o.transform.inverse().transpose();
            let flats: Vec<Flat> = (o.flats.0.iter())
                .filter_map(|f| placed_flat(f, o.transform, normals))
                .collect();
            let first = flats.first()?;
            let (lo, hi) = (flats.iter()).fold((first.lo, first.hi), |(lo, hi), f| {
                (lo.min(f.lo), hi.max(f.hi))
            });
            Some(Placed {
                flats,
                lo,
                hi,
                order: (o.phase as u8, i),
                pulled: o.surface || o.paint,
                surface: o.surface,
            })
        })
        .collect();
    placed.sort_by(|a, b| a.lo.x.total_cmp(&b.lo.x));
    let mut layers = vec![ObjectLayer::default(); objects.len()];
    // (what lies on an object that has just been pulled is pulled as well)
    loop {
        let mut pulled = Vec::new();
        near_pairs(&placed, PULLED_OVER, |i, j| {
            for (a, ground) in [(i, j), (j, i)] {
                let (low, under) = (&placed[a], &placed[ground]);
                if !low.pulled && under.pulled && lies_on_ground(low, under) {
                    pulled.push(a);
                }
            }
        });
        if pulled.is_empty() {
            break;
        }
        for a in pulled {
            placed[a].pulled = true;
            layers[placed[a].order.1].pulled = true;
        }
    }
    // (which object has to be at least how many steps over which other)
    let mut over: Vec<(usize, usize, u8)> = Vec::new();
    near_pairs(&placed, FRONT_GAP, |i, j| {
        let (a, b) = (&placed[i], &placed[j]);
        if a.pulled != b.pulled {
            return;
        }
        let (first, later) = if a.order < b.order { (a, b) } else { (b, a) };
        for f in &later.flats {
            for g in &first.flats {
                let Some((gap, tilt)) = over_each_other(f, g, FRONT_GAP) else {
                    continue;
                };
                if gap < CENTRE_GAP + tilt {
                    over.push((later.order.1, first.order.1, own_steps(first, g, f) + 1));
                } else if gap < FRONT_GAP {
                    let (front, back, steps) = if ahead_of(f, g) > 0.0 {
                        (later, first, own_steps(first, g, f))
                    } else {
                        (first, later, own_steps(later, f, g))
                    };
                    over.push((front.order.1, back.order.1, steps));
                }
            }
        }
    });
    over.sort_unstable();
    over.dedup();
    for _ in 0..=MAX_LEVEL {
        for &(front, back, steps) in &over {
            let step = (layers[back].step + steps).min(MAX_LEVEL);
            layers[front].step = layers[front].step.max(step);
        }
    }
    layers
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plate(half: f32) -> MeshData {
        MeshData {
            positions: vec![
                Vec3::new(-half, -half, 0.0),
                Vec3::new(half, -half, 0.0),
                Vec3::new(half, half, 0.0),
                Vec3::new(-half, half, 0.0),
            ],
            normals: vec![Vec3::Z; 4],
            uvs: vec![glam::Vec2::ZERO; 4],
            ranges: vec![(0, 6, 0)],
            indices: vec![0, 1, 2, 0, 2, 3],
            one_sided: true,
        }
    }

    fn layers(objects: &[(&ObjectFlats, Mat4, RenderPhase, bool)]) -> Vec<u8> {
        let objects: Vec<_> = objects
            .iter()
            .map(|&(flats, transform, phase, surface)| LayerObject {
                flats,
                transform,
                phase,
                surface,
                paint: false,
            })
            .collect();
        let layers = object_layers(&objects);
        assert!(layers.iter().all(|l| !l.pulled));
        layers.iter().map(|l| l.step).collect()
    }

    #[test]
    fn a_plate_laid_later_on_another_takes_a_step() {
        use RenderPhase::{Normal, Surface};
        let flats = ObjectFlats::of([plate(2.0)].iter());
        let at = |x, y, z| Mat4::from_translation(Vec3::new(x, y, z));
        let turned = at(101.5, 50.0, 30.0) * Mat4::from_rotation_z(0.4);
        let got = layers(&[
            (&flats, at(100.0, 50.0, 30.0), Surface, true),
            (&flats, turned, Surface, true),
            // edge to edge with the first, and a kerb over it
            (&flats, at(96.0, 50.0, 30.0), Surface, true),
            (&flats, at(100.0, 50.0, 30.12), Surface, true),
        ]);
        assert_eq!(got, [0, 1, 0, 0]);
        // the phase comes before the order in the tile
        let got = layers(&[
            (&flats, at(0.0, 0.0, 0.0), Normal, true),
            (&flats, at(1.0, 0.0, 0.0), Surface, true),
        ]);
        assert_eq!(got, [1, 0]);
    }

    #[test]
    fn a_footway_on_a_surface_plate_is_pulled_as_the_plate_is() {
        let flats = ObjectFlats::of([plate(2.0)].iter());
        let box_of = |height: f32| {
            let mut lid = plate(1.0);
            lid.positions.iter_mut().for_each(|p| p.z = height);
            ObjectFlats::of([plate(1.0), lid].iter())
        };
        let (kerb, house) = (box_of(0.12), box_of(4.0));
        let pulled = |flats_of: &ObjectFlats, z: f32| {
            let object = |flats, z, surface| LayerObject {
                flats,
                transform: Mat4::from_translation(Vec3::new(0.0, 0.0, z)),
                phase: RenderPhase::Normal,
                surface,
                paint: false,
            };
            object_layers(&[object(&flats, 0.0, true), object(flats_of, z, false)])[1]
        };
        assert!(pulled(&flats, 0.01).pulled);
        assert!(pulled(&kerb, 0.01).pulled);
        // in the plate's own plane, placed later: over it as well
        assert_eq!(
            pulled(&flats, 0.0),
            ObjectLayer {
                step: 1,
                pulled: true
            }
        );
        // under it, well over it, and a house on it
        for (object, z) in [(&flats, -0.01), (&flats, 0.1), (&house, 0.01)] {
            assert_eq!(pulled(object, z), ObjectLayer::default());
        }
    }

    #[test]
    fn what_lies_on_a_pulled_footway_is_pulled_as_well() {
        let flats = ObjectFlats::of([plate(2.0)].iter());
        let printed = ObjectFlats::of([plate(2.0), plate(1.0)].iter());
        let object = |flats, x, z, surface| LayerObject {
            flats,
            transform: Mat4::from_translation(Vec3::new(x, 0.0, z)),
            phase: RenderPhase::Normal,
            surface,
            paint: false,
        };
        let pulled = |step| ObjectLayer { step, pulled: true };
        // a cover on a footway on a plate, whatever their order in the tile
        let cover = [
            object(&flats, 0.0, 0.04, false),
            object(&flats, 0.0, 0.02, false),
            object(&flats, 0.0, 0.0, true),
        ];
        assert_eq!(
            object_layers(&cover),
            [pulled(0), pulled(0), ObjectLayer::default()]
        );
        // two footways in one plane, only the first over the plate
        let footways = [
            object(&flats, 0.0, 0.0, true),
            object(&flats, 3.0, 0.01, false),
            object(&flats, 6.0, 0.01, false),
        ];
        assert_eq!(object_layers(&footways)[1..], [pulled(0), pulled(1)]);
        // a pulled footway keeps the step of its own print, and a plate on it goes over that
        let print = [
            object(&flats, 0.0, 0.0, true),
            object(&printed, 0.0, 0.01, false),
            object(&flats, 0.0, 0.01, false),
        ];
        assert_eq!(object_layers(&print)[1..], [pulled(0), pulled(2)]);
    }

    #[test]
    fn a_sticker_just_in_front_of_a_printed_sign_keeps_up_with_its_steps() {
        let sign = ObjectFlats::of([plate(1.0), plate(0.8), plate(0.6)].iter());
        let plain = ObjectFlats::of([plate(1.0)].iter());
        let sticker = ObjectFlats::of([plate(0.2)].iter());
        let at = |z| Mat4::from_translation(Vec3::new(0.0, 0.0, z));
        let normal = RenderPhase::Normal;
        // whichever of the two was placed first
        assert_eq!(
            layers(&[
                (&sign, at(0.0), normal, false),
                (&sticker, at(1e-3), normal, false)
            ]),
            [0, 2]
        );
        assert_eq!(
            layers(&[
                (&sticker, at(1e-3), normal, false),
                (&sign, at(0.0), normal, false)
            ]),
            [2, 0]
        );
        // on the sign's face; in front of a sign that takes no step; on the back of one
        assert_eq!(
            layers(&[
                (&sign, at(0.0), normal, false),
                (&sticker, at(0.0), normal, false)
            ]),
            [0, 3]
        );
        assert_eq!(
            layers(&[
                (&plain, at(0.0), normal, false),
                (&sticker, at(1e-3), normal, false)
            ]),
            [0, 0]
        );
        let back = Mat4::from_rotation_x(std::f32::consts::PI);
        assert_eq!(
            layers(&[
                (&plain, at(0.0), normal, false),
                (&sticker, back, normal, false)
            ]),
            [0, 0]
        );
    }
}
