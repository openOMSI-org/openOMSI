//! Where the houses stand, for the sound: what the models show, as many maps' houses have no
//! collision box.

use crate::MeshData;
use glam::{DVec2, DVec3, Mat4, Vec3};

/// Cells per tile edge, and how many more lie round it (a house stands over the tile's edge).
const CELLS: usize = 150;
const MARGIN: usize = 15;
const ACROSS: usize = CELLS + 2 * MARGIN;
/// A house: at least this tall, and this long one way (m).
const TALL: f32 = 4.0;
/// What hangs higher than this over the model's foot can be passed under (m).
const PASSED_UNDER: f32 = 2.2;
/// So many square metres at least stand on the ground: a lamp's post is no wall.
const FOOT: usize = 20;
/// Steps of the heights kept (m).
const STEP: f32 = 0.5;

/// One square metre of a model: x, y, its lowest and highest point.
pub type Column = [f32; 4];

/// The columns of a house's model, none when it is no house. `solid` says which material
/// slots of which mesh are not cut out or see-through (a tree's leaves, a fence).
pub fn house_columns<'a>(
    meshes: impl Iterator<Item = &'a MeshData> + Clone,
    solid: impl Fn(usize, u32) -> bool,
) -> Vec<Column> {
    let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
    for p in meshes.clone().flat_map(|m| &m.positions) {
        (lo, hi) = (lo.min(*p), hi.max(*p));
    }
    let size = hi - lo;
    if !size.is_finite() || size.z < TALL || size.x.max(size.y) < TALL {
        return Vec::new();
    }
    let mut columns = std::collections::HashMap::<(i32, i32), (f32, f32)>::new();
    let mut add = |p: Vec3| {
        // (the paving round it is no part of it)
        if p.z >= 1.0 {
            let c = columns
                .entry((p.x.floor() as i32, p.y.floor() as i32))
                .or_insert((p.z, p.z));
            *c = (c.0.min(p.z), c.1.max(p.z));
        }
    };
    for (k, m) in meshes.enumerate() {
        for (first, count, slot) in &m.ranges {
            if !solid(k, *slot) {
                continue;
            }
            let end = (first + count) as usize;
            let Some(range) = m.indices.get(*first as usize..end) else {
                continue;
            };
            for t in range.chunks_exact(3) {
                let at = |i: u32| m.positions.get(i as usize).copied();
                let (Some(a), Some(b), Some(c)) = (at(t[0]), at(t[1]), at(t[2])) else {
                    continue;
                };
                let (u, v) = (b - a, c - a);
                let longest = u.length().max(v.length()).max((c - b).length());
                let n = (longest.ceil() as usize).clamp(1, 400);
                for i in 0..=n {
                    for j in 0..=n - i {
                        add(a + u * (i as f32 / n as f32) + v * (j as f32 / n as f32));
                    }
                }
            }
        }
    }
    if columns.values().filter(|c| c.0 < PASSED_UNDER).count() < FOOT {
        return Vec::new();
    }
    let foot = |low: f32| if low < PASSED_UNDER { f32::MIN } else { low };
    columns
        .into_iter()
        .map(|((x, y), (low, high))| [x as f32 + 0.5, y as f32 + 0.5, foot(low), high])
        .collect()
}

/// The houses of one tile.
#[derive(Debug, Clone, Default)]
pub struct Houses {
    cell: f32,
    base: f32,
    /// Per cell the lowest and the highest point in steps over `base`: 0, 0 for none, a
    /// lowest of 0 for one that stands on the ground.
    cells: Vec<[u8; 2]>,
}

impl Houses {
    /// From each house's columns and how it is placed (tile-local).
    pub fn new<'a>(tile: f32, houses: impl Iterator<Item = (&'a [Column], Mat4)> + Clone) -> Self {
        let cell = tile / CELLS as f32;
        let placed = houses.flat_map(|(columns, at)| {
            columns.iter().map(move |c| {
                let p = at.transform_point3(Vec3::new(c[0], c[1], c[3]));
                (
                    p,
                    if c[2] == f32::MIN {
                        c[2]
                    } else {
                        p.z - (c[3] - c[2])
                    },
                )
            })
        });
        let base = placed
            .clone()
            .map(|(p, low)| if low == f32::MIN { p.z } else { low })
            .fold(f32::MAX, f32::min);
        let mut h = Houses {
            cell,
            base,
            cells: Vec::new(),
        };
        let step = |z: f32| (((z - base) / STEP) as i32 + 1).clamp(1, 255) as u8;
        for (p, low) in placed {
            let Some(k) = h.index(p.x, p.y) else { continue };
            if h.cells.is_empty() {
                h.cells = vec![[0; 2]; ACROSS * ACROSS];
            }
            let low = if low == f32::MIN { 0 } else { step(low) };
            let c = &mut h.cells[k];
            c[0] = if c[1] == 0 { low } else { c[0].min(low) };
            c[1] = c[1].max(step(p.z));
        }
        h
    }

    fn index(&self, x: f32, y: f32) -> Option<usize> {
        let k = |v: f32| {
            let k = (v / self.cell).floor() + MARGIN as f32;
            (k >= 0.0 && k < ACROSS as f32).then_some(k as usize)
        };
        Some(k(y)? * ACROSS + k(x)?)
    }

    /// The lowest and the highest point of what stands at tile-local (x, y).
    fn at(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        let [low, high] = *self.cells.get(self.index(x, y)?)?;
        let z = |k: u8| self.base + (k - 1) as f32 * STEP;
        (high > 0).then(|| (if low == 0 { f32::MIN } else { z(low) }, z(high) + STEP))
    }
}

/// The houses of the tiles around the listener.
#[derive(Default)]
pub struct HousesAround<'a>(Vec<(DVec2, &'a Houses)>);

impl<'a> HousesAround<'a> {
    /// From tiles, each with its south-west corner.
    pub fn new(tiles: impl Iterator<Item = (DVec2, &'a Houses)>) -> Self {
        HousesAround(tiles.filter(|t| !t.1.cells.is_empty()).collect())
    }

    /// What stands at `p`: whether its roof is over it, and whether it is in the way there.
    fn stands(&self, p: DVec3) -> (bool, bool) {
        let (mut under, mut inside) = (false, false);
        for (corner, h) in &self.0 {
            let l = (p.truncate() - *corner).as_vec2();
            if let Some((low, high)) = h.at(l.x, l.y) {
                let z = p.z as f32;
                under |= z < high;
                inside |= z < high && z >= low;
            }
        }
        (under, inside)
    }

    /// How far the first house is on the way from `a` to `b` (m), but for one that `a` or `b`
    /// is in.
    pub fn meets(&self, a: DVec3, b: DVec3) -> Option<f64> {
        if self.0.is_empty() {
            return None;
        }
        let long = (b - a).length();
        let n = long.ceil().max(1.0) as usize;
        let at = |k: usize| self.stands(a + (b - a) * (k as f64 / n as f64));
        let from = (0..=n).find(|k| !at(*k).0)?;
        let to = (from..=n).rev().find(|k| !at(*k).0)?;
        (from..to)
            .find(|k| at(*k).1)
            .map(|k| long * k as f64 / n as f64)
    }

    /// Whether `p` is in a house or under its roof.
    pub fn covers(&self, p: DVec3) -> bool {
        self.stands(p).0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slab(lo: Vec3, hi: Vec3, slot: u32) -> MeshData {
        let positions = (0..8)
            .map(|k| {
                let pick = |bit: usize, a: f32, b: f32| if k >> bit & 1 == 0 { a } else { b };
                Vec3::new(
                    pick(0, lo.x, hi.x),
                    pick(1, lo.y, hi.y),
                    pick(2, lo.z, hi.z),
                )
            })
            .collect();
        let sides = [
            [0, 1, 4, 5],
            [2, 3, 6, 7],
            [0, 2, 4, 6],
            [1, 3, 5, 7],
            [4, 5, 6, 7],
        ];
        let indices: Vec<u32> = sides
            .iter()
            .flat_map(|s| [s[0], s[1], s[2], s[1], s[3], s[2]])
            .collect();
        MeshData {
            positions,
            ranges: vec![(0, indices.len() as u32, slot)],
            indices,
            ..Default::default()
        }
    }

    fn columns(m: &[MeshData]) -> Vec<Column> {
        house_columns(m.iter(), |_, slot| slot == 0)
    }

    #[test]
    fn a_house_is_in_the_way_and_its_gateway_is_not() {
        let block = |lo: [f32; 3], hi: [f32; 3], slot| slab(lo.into(), hi.into(), slot);
        let house = columns(&[block([-5.0, -20.0, 0.0], [5.0, 20.0, 12.0], 0)]);
        let gate = columns(&[
            block([-5.0, -14.0, 0.0], [5.0, -8.0, 12.0], 0),
            block([-5.0, 8.0, 0.0], [5.0, 14.0, 12.0], 0),
            block([-5.0, -14.0, 4.5], [5.0, 14.0, 12.0], 0),
        ]);
        let lamp = columns(&[
            block([0.0, 0.0, 0.0], [0.2, 0.2, 10.0], 0),
            block([-4.0, 0.0, 9.8], [0.0, 0.2, 10.0], 0),
        ]);
        let tree = columns(&[block([-5.0, -5.0, 0.0], [5.0, 5.0, 9.0], 1)]);
        let kerb = columns(&[block([-5.0, -5.0, 0.0], [5.0, 5.0, 0.2], 0)]);
        assert!(!house.is_empty() && !gate.is_empty());
        assert!(lamp.is_empty() && tree.is_empty() && kerb.is_empty());
        let put = |x: f32, y: f32| Mat4::from_translation(Vec3::new(x, y, 30.0));
        let placed = [
            (&house[..], put(100.0, 100.0)),
            (&gate[..], put(200.0, 100.0)),
        ];
        let h = Houses::new(300.0, placed.into_iter());
        let corner = DVec2::new(900.0, 600.0);
        let near = HousesAround::new([(corner, &h)].into_iter());
        let p = |x: f64, y: f64, z: f64| corner.extend(30.0) + DVec3::new(x, y, z);
        let ear = p(80.0, 100.0, 2.0);
        let wall = near.meets(ear, p(120.0, 100.0, 1.0)).unwrap();
        assert!((wall - 15.0).abs() <= 2.0, "{wall}");
        assert_eq!(near.meets(ear, p(120.0, 100.0, 40.0)), None, "over it");
        assert_eq!(near.meets(ear, p(80.0, 140.0, 1.0)), None, "beside it");
        assert_eq!(near.meets(ear, p(100.0, 100.0, 1.0)), None, "in it");
        let through = |y: f64| near.meets(p(185.0, y, 2.0), p(215.0, y, 1.0));
        assert_eq!(through(100.0), None, "through the gateway");
        assert!(through(111.0).is_some(), "beside the gateway");
        assert!(near.covers(p(100.0, 100.0, 1.0)) && !near.covers(ear));
    }

    #[test]
    fn a_house_over_the_edge_of_its_tile_is_met_from_the_next() {
        let house = columns(&[slab(
            Vec3::new(-8.0, -8.0, 0.0),
            Vec3::new(8.0, 8.0, 12.0),
            0,
        )]);
        let at = Mat4::from_translation(Vec3::new(299.0, 100.0, 0.0));
        let h = Houses::new(300.0, [(&house[..], at)].into_iter());
        let near = HousesAround::new([(DVec2::ZERO, &h)].into_iter());
        let (a, b) = (DVec3::new(330.0, 100.0, 2.0), DVec3::new(280.0, 100.0, 2.0));
        assert!((near.meets(a, b).unwrap() - 23.0).abs() <= 2.0);
    }
}
