//! Which drops and flakes a view can see. The shaders (rain.wgsl, snow.wgsl) place every one
//! from its number; numbered by the cell of the field it lies in (`field_xy`,
//! precip_common.wgsl), those of the cells out of the picture are left out of the draw.

use glam::{DVec2, Mat4, Vec2, Vec3, Vec4};
use std::ops::Range;

/// The field's cells a side (`FIELD_CELLS` in precip_common.wgsl).
const CELLS: u32 = 12;

/// A whole number of every layer's width (m), so that going round moves no drop.
const DRIFT_WRAP: f64 = 6720.0;

/// How far the wind has carried what falls (m) and when that was (s), summed over the frames:
/// from the absolute time, a change of the wind moved every drop by the time times the change.
#[derive(Default)]
pub(crate) struct Drift(std::cell::Cell<(DVec2, f64, f32)>);

impl Drift {
    /// Carried on by `wind` until `now` (xy), for drops that take `share` of the wind, and the
    /// way the gusts run (z, radians): the wind's when it began to fall. A wave that turned with
    /// the wind would swing by its distance from the map's origin.
    pub(crate) fn step(&self, wind: Vec2, share: f64, now: f64) -> Vec3 {
        let (carried, last, gusts) = self.0.get();
        let gusts = if now - last > 1.0 || last == 0.0 {
            wind.to_angle()
        } else {
            gusts
        };
        let carried = carried + wind.as_dvec2() * (now - last).clamp(0.0, 1.0);
        self.0.set((carried, now, gusts));
        (carried * share)
            .rem_euclid(DVec2::splat(DRIFT_WRAP))
            .as_vec2()
            .extend(gusts)
    }
}

/// `n` as a whole number for every cell.
pub(crate) fn whole_cells(n: u32) -> u32 {
    n - n % (CELLS * CELLS)
}

/// A layer of the field round the camera, as the shaders have it.
pub(crate) struct Layer {
    /// The numbers its drops have.
    pub(crate) drops: Range<u32>,
    pub(crate) half: f32,
    pub(crate) bottom: f32,
    pub(crate) top: f32,
    /// How far from the camera its drops have faded out.
    pub(crate) reach: f32,
    /// How far the wind has carried it (m).
    pub(crate) drift: Vec2,
    /// How far a drop is drawn from its place in the field (m).
    pub(crate) margin: f32,
}

/// The camera: its matrix, its place in the matrix's frame, and in the world's figures the
/// shaders wrap the field in.
pub(crate) struct Eye {
    pub(crate) view_proj: Mat4,
    pub(crate) at: Vec3,
    pub(crate) world: Vec2,
}

/// The numbers of the drops in the cells `eye` can see, runs of neighbouring cells as one.
pub(crate) fn seen(eye: &Eye, layer: &Layer, mut draw: impl FnMut(Range<u32>)) {
    let per_cell = (layer.drops.end - layer.drops.start) / (CELLS * CELLS);
    if per_cell == 0 {
        return;
    }
    let size = 2.0 * layer.half;
    // where the field's first cell begins round the camera (0..1 of the field)
    let shift = ((layer.drift - eye.world) / size + 0.5).map(|v| v.rem_euclid(1.0));
    let step = 1.0 / CELLS as f32;
    let place = |c: u32, shift: f32| (c as f32 * step + shift).rem_euclid(1.0);
    let mut run: Range<u32> = 0..0;
    for c in 0..CELLS * CELLS {
        let (x, y) = (place(c % CELLS, shift.x), place(c / CELLS, shift.y));
        // (a cell across the field's edge lies on both sides of it)
        let sides = |v: f32| [Some(v), (v + step > 1.0).then_some(v - 1.0)];
        let visible = sides(x).into_iter().flatten().any(|x| {
            sides(y).into_iter().flatten().any(|y| {
                let low = (Vec2::new(x, y) - 0.5) * size - layer.margin;
                let high = low + step * size + 2.0 * layer.margin;
                in_reach(low, high, layer.reach)
                    && in_view(
                        &eye.view_proj,
                        eye.at + low.extend(layer.bottom - layer.margin),
                        eye.at + high.extend(layer.top + layer.margin),
                    )
            })
        });
        if !visible {
            continue;
        }
        let first = layer.drops.start + c * per_cell;
        if run.end != first {
            if !run.is_empty() {
                draw(run.clone());
            }
            run.start = first;
        }
        run.end = first + per_cell;
    }
    if !run.is_empty() {
        draw(run);
    }
}

fn in_reach(low: Vec2, high: Vec2, reach: f32) -> bool {
    Vec2::ZERO.clamp(low, high).length() <= reach
}

fn in_view(view_proj: &Mat4, low: Vec3, high: Vec3) -> bool {
    let corners: [Vec4; 8] = std::array::from_fn(|i| {
        let pick = |bit: usize, a: f32, b: f32| if i >> bit & 1 == 0 { a } else { b };
        *view_proj
            * Vec4::new(
                pick(0, low.x, high.x),
                pick(1, low.y, high.y),
                pick(2, low.z, high.z),
                1.0,
            )
    });
    // (a little over the picture's edge: a streak is a few pixels wide, and an upscaler moves
    // the picture by a part of one)
    const EDGE: f32 = 1.05;
    let outside: [fn(&Vec4) -> bool; 5] = [
        |p| p.w < 0.0,
        |p| p.x > EDGE * p.w,
        |p| p.x < -EDGE * p.w,
        |p| p.y > EDGE * p.w,
        |p| p.y < -EDGE * p.w,
    ];
    !outside.iter().any(|out| corners.iter().all(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every drop that lands in the picture is among those drawn, and most of the others are not.
    #[test]
    fn only_drops_out_of_the_picture_are_left_out() {
        let mut state = 7u32;
        let mut random = || {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state >> 8) as f32 / 16777216.0
        };
        let count = whole_cells(30_000);
        let (mut drawn, mut all) = (0, 0);
        for view in 0..40 {
            let at = Vec3::new(random() * 100.0, random() * 100.0, 40.0 + random() * 5.0);
            let world = at.truncate() + Vec2::new(random() * 900.0, random() * 900.0);
            let turn = random() * std::f32::consts::TAU;
            let forward = Vec3::new(turn.cos(), turn.sin(), random() * 1.2 - 0.8).normalize();
            let eye = Eye {
                view_proj: Mat4::perspective_infinite_reverse_rh(1.0, 1.78, 0.1)
                    * Mat4::look_to_rh(at, forward, Vec3::Z),
                at,
                world,
            };
            let layer = Layer {
                drops: 1000..1000 + count,
                half: [5.0, 14.0, 32.0][view % 3],
                bottom: -3.0,
                top: 12.0,
                reach: f32::MAX,
                drift: Vec2::new(3.0, -7.0) * random() * 2000.0,
                margin: 0.1,
            };
            let mut ranges = Vec::new();
            seen(&eye, &layer, |r| ranges.push(r));
            drawn += ranges.iter().map(|r| r.len()).sum::<usize>();
            all += count as usize;
            for k in layer.drops.clone() {
                let i = k - layer.drops.start;
                let cell = i / (count / (CELLS * CELLS));
                let size = 2.0 * layer.half;
                let start = (Vec2::new((cell % CELLS) as f32, (cell / CELLS) as f32)
                    + Vec2::new(random(), random()))
                    / CELLS as f32;
                let low = world - layer.half;
                let wrapped = (start * size + layer.drift - low) / size;
                let q = low + (wrapped - wrapped.floor()) * size;
                let z = layer.bottom + random() * (layer.top - layer.bottom);
                let p = eye.view_proj * (at + (q - world).extend(z)).extend(1.0);
                if p.w > 0.1 && p.x.abs() <= p.w && p.y.abs() <= p.w {
                    assert!(
                        ranges.iter().any(|r| r.contains(&k)),
                        "view {view}: drop {k} is in the picture and not drawn"
                    );
                }
            }
        }
        assert!(drawn * 2 < all, "{drawn} of {all} drops drawn");
    }

    #[test]
    fn a_change_of_wind_does_not_throw_the_drops_about() {
        let drift = Drift::default();
        let frame = 1.0 / 60.0;
        let mut now = 0.0;
        for _ in 0..3600 * 60 {
            now += frame;
            drift.step(Vec2::new(2.0, 0.0), 1.0, now);
        }
        let mut before = drift.step(Vec2::new(2.0, 0.0), 1.0, now);
        for i in 1..=600 {
            now += frame;
            let wind = Vec2::new(2.0 + 8.0 * i as f32 / 600.0, 0.0);
            let after = drift.step(wind, 1.0, now);
            let moved = (after.x - before.x).rem_euclid(DRIFT_WRAP as f32);
            assert!((moved - wind.x * frame as f32).abs() < 2e-3, "{moved} m");
            before = after;
        }
    }

    #[test]
    fn the_gusts_keep_their_way_while_the_wind_turns() {
        let drift = Drift::default();
        let way = |angle: f32, now: f64| drift.step(Vec2::from_angle(angle) * 5.0, 1.0, now).z;
        let began = way(0.5, 10.0);
        assert!((began - 0.5).abs() < 1e-6);
        for i in 1..100 {
            assert_eq!(way(0.5 + i as f32 * 0.015, 10.0 + i as f64 / 60.0), began);
        }
        assert!((way(2.0, 60.0) - 2.0).abs() < 1e-6);
    }

    #[test]
    fn the_drift_goes_round_where_every_layer_does() {
        // (the widths of the layers of rain.wgsl, classic and Enhanced, and snow.wgsl)
        for width in [10.0, 28.0, 64.0, 96.0, 8.0, 20.0, 48.0] {
            assert_eq!(DRIFT_WRAP % width, 0.0, "{width}");
        }
    }

    #[test]
    fn the_shaders_have_the_same_cells() {
        let source = include_str!("precip_common.wgsl");
        assert!(source.contains(&format!("const FIELD_CELLS: u32 = {CELLS}u;")));
    }
}
