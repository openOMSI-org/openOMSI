//! How a pane breaks: the web of a windscreen, the crumbs of a tempered window and what
//! stays in the frame once those fell.

use super::{Layers, Pane, Rng, SLOT_BRIGHT, SLOT_DARK, SLOT_FROST, SLOT_GLINT, hash};
use crate::MeshData;
use glam::{Vec2, Vec3};
use std::f32::consts::TAU;

fn turned(angle: f32) -> Vec2 {
    Vec2::new(angle.cos(), angle.sin())
}

/// A ray of a windscreen's web: its corners from the blow outwards, evenly spaced.
struct Ray {
    corners: Vec<Vec2>,
    length: f32,
}

impl Ray {
    fn at(&self, distance: f32) -> Option<Vec2> {
        if distance > self.length {
            return None;
        }
        let x = distance / self.length * (self.corners.len() - 1) as f32;
        let i = (x as usize).min(self.corners.len() - 2);
        Some(self.corners[i].lerp(self.corners[i + 1], x - i as f32))
    }
}

pub(super) fn laminated(pane: &Pane, out: &mut Layers, rng: &mut Rng, strength: f32) {
    let radius = (strength * 0.28).clamp(0.06, 1.3).min(pane.reach);
    if radius < 0.03 {
        return;
    }
    let crushed = (0.012 + strength * 0.012).min(0.07);
    let count = (15.0 + strength * 4.0).round().clamp(15.0, 34.0) as usize;
    let rays: Vec<Ray> = (0..count)
        .map(|k| {
            let mut angle = TAU * (k as f32 + 0.75 * rng.s()) / count as f32;
            // most rays end inside the web, a few run on across the pane
            let share = rng.f();
            let length = if rng.f() < 0.18 {
                radius * (1.2 + 0.9 * share)
            } else {
                radius * (0.4 + 0.6 * share)
            };
            let steps = (length / radius * 7.0).ceil().max(2.0) as usize;
            let mut corners = vec![Vec2::ZERO];
            for _ in 0..steps {
                angle += rng.s() * 0.07;
                let last = corners[corners.len() - 1];
                corners.push(last + turned(angle) * (length / steps as f32));
            }
            Ray { corners, length }
        })
        .collect();
    for ray in &rays {
        for (i, w) in ray.corners.windows(2).enumerate() {
            let gone = i as f32 / (ray.corners.len() - 1) as f32;
            pane.push_crack(out, w[0], w[1], 0.0032 * (1.0 - 0.6 * gone), rng.f() < 0.6);
        }
        if rng.f() < 0.45 {
            let i = ray.corners.len() / 2;
            let (from, before) = (ray.corners[i], ray.corners[i - 1]);
            let turn = (0.35 + 0.35 * rng.f()) * if rng.f() < 0.5 { 1.0 } else { -1.0 };
            let way = (from - before).normalize_or_zero().rotate(turned(turn));
            let to = from + way * ray.length * (0.15 + 0.3 * rng.f());
            pane.push_crack(out, from, to, 0.0017, rng.f() < 0.6);
        }
    }
    // the arcs between the rays: close together and whole near the blow, far apart and
    // broken further out; some of the glass between them crushed white next to the blow
    let mut ring = crushed * 0.8;
    while ring < radius * 0.85 {
        let next = ring * 1.32 + 0.004;
        let out_there = ring / radius;
        for k in 0..count {
            let (a, b) = (&rays[k], &rays[(k + 1) % count]);
            let mut corner = |ray: &Ray, r: f32| ray.at(r * (1.0 + 0.09 * rng.s()));
            let (Some(pa), Some(pb)) = (corner(a, ring), corner(b, ring)) else {
                continue;
            };
            if let (Some(qa), Some(qb)) = (a.at(next), b.at(next)) {
                if rng.f() < 0.6 * (1.0 - ring / (crushed * 4.0)) {
                    pane.push_polygon(out, &[pa, pb, qb, qa], SLOT_GLINT, 0.0003);
                }
            }
            if rng.f() < 0.95 - 0.75 * out_there {
                let width = 0.0024 * (1.0 - out_there * 0.4);
                pane.push_crack(out, pa, pb, width, rng.f() < 0.6);
            }
        }
        ring = next;
    }
    // splinters, the more the nearer to the blow, and the white bloom round it
    for _ in 0..(40.0 + strength * 30.0).min(160.0) as usize {
        let from = turned(TAU * rng.f()) * radius * 0.75 * rng.f().powi(2);
        let to = from + turned(TAU * rng.f()) * (0.015 + 0.05 * rng.f());
        pane.push_crack(out, from, to, 0.0016, rng.f() < 0.7);
    }
    for wide in [1.8, 2.7, 3.8] {
        ragged_patch(pane, out, rng, crushed * wide, SLOT_GLINT);
    }
    ragged_patch(pane, out, rng, crushed, SLOT_FROST);
    // a hard blow sends long stress cracks out to the pane's edge
    if strength > 2.0 {
        let long = ((strength - 2.0) * 1.2).round().clamp(1.0, 4.0) as usize;
        for _ in 0..long {
            let mut angle = TAU * rng.f();
            let mut at = turned(angle) * radius * 0.3;
            let step = (pane.reach / 10.0).max(0.04);
            while at.length() < pane.reach {
                angle += rng.s() * 0.14;
                let next = at + turned(angle) * step;
                pane.push_crack(out, at, next, 0.0021, rng.f() < 0.6);
                at = next;
            }
        }
    }
}

/// A spot the blow crushed.
fn ragged_patch(pane: &Pane, out: &mut Layers, rng: &mut Rng, radius: f32, slot: u32) {
    let n = 18;
    let ring: Vec<Vec2> = (0..n)
        .map(|k| turned(TAU * k as f32 / n as f32) * radius * (0.7 + 0.45 * rng.f()))
        .collect();
    pane.push_polygon(out, &ring, slot, 0.0002);
}

/// The crumbs a tempered pane breaks into: a honeycomb with every corner moved, so that
/// neighbours share their edges. No more of them on a big pane than on a small one.
struct Crumbs {
    lo: Vec2,
    cell: f32,
    columns: i32,
    rows: i32,
    reach: f32,
    seed: u32,
    /// Drawn in towards the blow, where the crumbs are smaller.
    drawn_in: bool,
}

impl Crumbs {
    fn over(pane: &Pane, seed: u32, drawn_in: bool) -> Crumbs {
        let (lo, hi) = pane.tris.iter().flat_map(|t| t.flat).fold(
            (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
            |(lo, hi), p| (lo.min(p), hi.max(p)),
        );
        let size = hi - lo;
        let cell = (size.x * size.y / 1400.0).sqrt().max(0.018);
        // (drawing in pulls the far cells inwards too: some more round the outside)
        let lo = lo - Vec2::splat(cell * 2.0);
        Crumbs {
            lo,
            cell,
            columns: (size.x / cell).ceil() as i32 + 4,
            rows: (size.y / (cell * 0.866)).ceil() as i32 + 5,
            reach: pane.reach.max(1e-3),
            seed,
            drawn_in,
        }
    }

    /// 0..1, always the same for a crumb or a corner.
    fn chance(&self, a: i32, b: i32, salt: i32) -> f32 {
        hash(a, b, salt, self.seed) * 0.5 + 0.5
    }

    /// The six corners of a crumb, in order round it.
    fn corners(&self, column: i32, row: i32) -> [Vec2; 6] {
        // (corners counted in half cells across and sixths of two rows up: whole numbers, so
        // that the crumbs beside this one find the same corner)
        let (x, y) = (2 * column + (row & 1), 3 * row);
        [(0, 2), (-1, 1), (-1, -1), (0, -2), (1, -1), (1, 1)].map(|(i, j)| {
            let (i, j) = (x + i, y + j);
            let moved = Vec2::new(self.chance(i, j, 1), self.chance(i, j, 2)) - Vec2::splat(0.5);
            let p = self.lo
                + Vec2::new(i as f32 * 0.5, j as f32 * 0.2887) * self.cell
                + moved * self.cell * 0.62;
            if self.drawn_in {
                p * (0.55 + 0.45 * (p.length() / self.reach).min(1.0))
            } else {
                p
            }
        })
    }

    fn each(&self) -> impl Iterator<Item = (i32, i32)> + use<> {
        let columns = self.columns;
        (0..self.rows).flat_map(move |row| (0..columns).map(move |column| (column, row)))
    }
}

pub(super) fn tempered(pane: &Pane, out: &mut Layers, seed: u32, strength: f32) {
    // the whole pane goes milky with the crumbs' faces, some of which catch the light...
    let r = pane.reach * 1.5 + 0.1;
    let all = [(-r, -r), (r, -r), (r, r), (-r, r)].map(Vec2::from);
    pane.push_polygon(out, &all, SLOT_FROST, 0.00025);
    let crumbs = Crumbs::over(pane, seed, true);
    for (column, row) in crumbs.each() {
        let c = crumbs.corners(column, row);
        if crumbs.chance(column, row, 3) < 0.3 {
            pane.push_polygon(out, &c, SLOT_GLINT, 0.0003);
        }
        // ...and the cracks between them (three sides of each: its neighbours have the rest)
        for k in 0..3 {
            let which = crumbs.chance(column, row, 4 + k as i32);
            if which < 0.07 {
                continue;
            }
            let slot = if which < 0.3 { SLOT_DARK } else { SLOT_BRIGHT };
            pane.push_line(out, c[k], c[k + 1], 0.0016, slot, 0.0004);
        }
    }
    let crushed = (0.02 + strength * 0.01).min(0.07);
    ragged_patch(pane, out, &mut Rng::new(seed), crushed, SLOT_FROST);
}

/// What stays in the frame of a tempered pane that fell out: a ragged rim of crumbs, deeper
/// here and there, the rest open.
pub fn glass_rim_mesh(pane: &MeshData, seed: u32, point: Vec3) -> MeshData {
    let Some(pane) = Pane::around(pane, point) else {
        return MeshData::default();
    };
    let edge = pane.edge();
    let mut out = Layers::default();
    let crumbs = Crumbs::over(&pane, seed, false);
    for (column, row) in crumbs.each() {
        let c = crumbs.corners(column, row);
        let middle = c.iter().sum::<Vec2>() / 6.0;
        let Some((distance, nearest)) = edge
            .iter()
            .map(|&(a, b)| {
                let along = (middle - a).dot(b - a) / (b - a).length_squared();
                let on = a.lerp(b, along.clamp(0.0, 1.0));
                (on.distance(middle), on)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
        else {
            continue;
        };
        // (how deep the rim is: smooth along the edge, in lengths of some 15 cm)
        let q = nearest / 0.15;
        let wave = (q.x * 1.7 + q.y * 2.3 + seed as f32 % 97.0).sin()
            + (q.x * 4.1 - q.y * 3.3 + seed as f32 % 31.0).sin();
        let depth = 0.018 + 0.035 * wave.max(0.0) + 0.012 * crumbs.chance(column, row, 5);
        if distance > depth {
            continue;
        }
        pane.push_polygon(&mut out, &c, SLOT_FROST, 0.0002);
        if crumbs.chance(column, row, 3) < 0.35 {
            pane.push_polygon(&mut out, &c, SLOT_GLINT, 0.0003);
        }
        for k in 0..6 {
            pane.push_line(&mut out, c[k], c[(k + 1) % 6], 0.0016, SLOT_BRIGHT, 0.0004);
        }
    }
    out.finish()
}

/// The other half of a divided windscreen, when the blow at `impact` reached it too.
pub(super) fn other_half(mesh: &MeshData, struck: &Pane, impact: Vec3) -> Option<Pane> {
    let half = Pane::around(&super::without_pane(mesh, impact), impact)?;
    let apart = half.origin.distance(struck.origin);
    // (nearer than a frame is wide, it is the inner face of the same glass)
    ((0.03..0.4).contains(&apart) && half.normal.dot(struck.normal).abs() > 0.9).then_some(half)
}

impl Pane {
    /// The pane's outline: the sides only one of its triangles has.
    fn edge(&self) -> Vec<(Vec2, Vec2)> {
        let key = |p: Vec2| (p * 1000.0).round().as_ivec2().to_array();
        let mut sides = std::collections::BTreeMap::new();
        for t in &self.tris {
            for k in 0..3 {
                let (a, b) = (t.flat[k], t.flat[(k + 1) % 3]);
                let (ka, kb) = (key(a), key(b));
                if ka != kb {
                    sides
                        .entry((ka.min(kb), ka.max(kb)))
                        .or_insert(((a, b), 0))
                        .1 += 1;
                }
            }
        }
        // (a pane drawn from both sides has each of its triangles twice)
        let fewest = sides.values().map(|s| s.1).min().unwrap_or(0);
        sides
            .into_values()
            .filter(|s| s.1 == fewest)
            .map(|s| s.0)
            .collect()
    }
}
