//! Potholes (edited build, setting `potholes`): small dips scattered over the road surface
//! that the wheels drop into. The road itself stays where it is - only the holes go down.
//!
//! They are not stored anywhere: the road is cut into cells of `CELL` metres and a hash of
//! each cell's coordinates decides whether it has a hole, where in the cell, how wide and how
//! deep. The same place on the map always has the same hole, the next drive too, for every
//! vehicle. The setting (0 - 100 %) is how many cells have one: none at 0, few at 1 %, many
//! at 100 % (about one every 6 m of each lane).

use std::sync::atomic::{AtomicU32, Ordering};

/// The cell the road is cut into (m).
const CELL: f64 = 2.5;
/// The share of the cells with a hole at 100 %.
const FULL_SHARE: f32 = 0.35;
/// A hole's radius (m) and depth (m), each from a range.
const RADIUS: (f32, f32) = (0.2, 0.55);
const DEPTH: (f32, f32) = (0.015, 0.055);

/// The setting, 0..1 (the f32's bits).
static DENSITY: AtomicU32 = AtomicU32::new(0);

/// Sets how many holes there are (0..1).
pub fn set_density(d: f32) {
    let d = if d.is_finite() {
        d.clamp(0.0, 1.0)
    } else {
        0.0
    };
    DENSITY.store(d.to_bits(), Ordering::Relaxed);
}

pub fn density() -> f32 {
    f32::from_bits(DENSITY.load(Ordering::Relaxed))
}

fn hash(i: i64, j: i64, salt: u64) -> u64 {
    let mut h = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (j as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ salt.wrapping_mul(0x1656_67B1_9E37_79F9);
    h ^= h >> 33;
    h = h.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    h ^= h >> 33;
    h = h.wrapping_mul(0xC4CE_B9FE_1A85_EC53);
    h ^ (h >> 33)
}

fn unit(h: u64) -> f32 {
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// How far the road goes down at world (x, y) (m, 0 or more), with `density` of the cells
/// holed.
pub fn depth_with(density: f32, x: f64, y: f64) -> f32 {
    if density <= 0.0 {
        return 0.0;
    }
    let share = density * FULL_SHARE;
    let (ci, cj) = ((x / CELL).floor() as i64, (y / CELL).floor() as i64);
    let mut deepest = 0.0f32;
    for i in ci - 1..=ci + 1 {
        for j in cj - 1..=cj + 1 {
            if unit(hash(i, j, 1)) >= share {
                continue;
            }
            let cx = (i as f64 + unit(hash(i, j, 2)) as f64) * CELL;
            let cy = (j as f64 + unit(hash(i, j, 3)) as f64) * CELL;
            // a little oval, turned any way
            let r = RADIUS.0 + (RADIUS.1 - RADIUS.0) * unit(hash(i, j, 4));
            let stretch = 1.0 + 0.6 * unit(hash(i, j, 5));
            let a = unit(hash(i, j, 6)) * std::f32::consts::TAU;
            let (dx, dy) = ((x - cx) as f32, (y - cy) as f32);
            let (u, v) = (dx * a.cos() + dy * a.sin(), -dx * a.sin() + dy * a.cos());
            let d = ((u / stretch).powi(2) + v * v).sqrt() / r;
            if d >= 1.0 {
                continue;
            }
            // a broken edge (steep in the outer fifth), a flat-ish bottom
            let edge = ((1.0 - d) / 0.2).clamp(0.0, 1.0);
            let edge = edge * edge * (3.0 - 2.0 * edge);
            let depth = DEPTH.0 + (DEPTH.1 - DEPTH.0) * unit(hash(i, j, 7));
            deepest = deepest.max(depth * edge);
        }
    }
    deepest
}

/// [`depth_with`] at the setting.
pub fn depth(x: f64, y: f64) -> f32 {
    depth_with(density(), x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holed_share(density: f32) -> f32 {
        let (mut holed, mut n) = (0, 0);
        for i in 0..400 {
            for j in 0..400 {
                n += 1;
                if depth_with(density, i as f64 * 0.37 + 0.11, j as f64 * 0.37 + 0.07) > 0.002 {
                    holed += 1;
                }
            }
        }
        holed as f32 / n as f32
    }

    #[test]
    fn none_at_zero_few_at_one_percent_many_at_full() {
        assert_eq!(holed_share(0.0), 0.0);
        let few = holed_share(0.01);
        let many = holed_share(1.0);
        assert!(few > 0.0 && few < 0.005, "{few}");
        assert!(many > 0.03 && many < 0.25, "{many}");
        assert!(many > few * 30.0);
    }

    #[test]
    fn the_road_between_the_holes_stays_where_it_is_and_holes_are_shallow() {
        let mut flat = 0;
        for i in 0..2000 {
            let d = depth_with(1.0, i as f64 * 0.13, 7.3);
            assert!((0.0..=DEPTH.1 + 1e-6).contains(&d));
            if d == 0.0 {
                flat += 1;
            }
        }
        assert!(flat > 1000, "{flat}");
    }

    #[test]
    fn the_same_place_has_the_same_hole() {
        for k in 0..50 {
            let (x, y) = (1234.5 + k as f64 * 0.21, -876.25);
            assert_eq!(depth_with(0.7, x, y), depth_with(0.7, x, y));
        }
        // and a hole at a lower setting is still there at a higher one
        for i in 0..3000 {
            let (x, y) = (i as f64 * 0.17, 3.0);
            if depth_with(0.2, x, y) > 0.0 {
                assert!(depth_with(0.9, x, y) >= depth_with(0.2, x, y));
            }
        }
    }
}
