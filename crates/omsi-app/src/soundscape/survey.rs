//! What stands around the listener, as the acoustics need it: walls on how many sides, and
//! buildings between the ear and a sound.

use glam::{DVec3, Vec3};
use omsi_sim::collision::CollisionWorld;

/// Walls farther than this throw no echo one hears as the street's (m).
const WALL_REACH: f64 = 30.0;
/// What counts as a building: half its width and its height (m).
const HALF: f64 = 2.5;
const HEIGHT: f64 = 3.5;

/// How shut in by walls the listener is (0 the open field, 1 a street of houses).
pub fn walls(c: &CollisionWorld, ear: DVec3) -> f32 {
    let hit = |k: usize| {
        let a = k as f64 * std::f64::consts::TAU / 12.0;
        c.ray_blocked(
            ear,
            ear + DVec3::new(a.sin(), a.cos(), 0.1) * WALL_REACH,
            HALF,
            HEIGHT,
        )
    };
    let sides = (0..12).filter(|k| hit(*k)).count() as f32 / 12.0;
    ((sides - 0.1) / 0.5).clamp(0.0, 1.0)
}

/// How much of the way from the ear to a sound buildings hide (0..1): the straight line, and
/// the ways a sound bends round a corner or over a roof.
pub fn hidden(c: &CollisionWorld, ear: Vec3, at: Vec3) -> f32 {
    let (ear, at) = (ear.as_dvec3(), at.as_dvec3());
    // (from both ends: a box one of them stands in - a depot, the shop that hums - does not count)
    let shut =
        |to: DVec3| c.ray_blocked(ear, to, HALF, HEIGHT) && c.ray_blocked(to, ear, HALF, HEIGHT);
    if !shut(at) {
        return 0.0;
    }
    let along = (at - ear).truncate().normalize_or_zero();
    let side = DVec3::new(along.y, -along.x, 0.0) * 5.0;
    let ways = [at + side, at - side, at + DVec3::Z * 6.0];
    (1 + ways.into_iter().filter(|w| shut(*w)).count()) as f32 / 4.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use omsi_sim::collision::Obb;

    fn house(x: f64, half: (f64, f64)) -> Obb {
        Obb {
            center: glam::DVec2::new(x, 0.0),
            half: glam::DVec2::new(half.0, half.1),
            heading: 0.0,
            z0: 0.0,
            z1: 15.0,
            velocity: glam::DVec2::ZERO,
            mass: 0.0,
            pole: None,
            id: -1,
        }
    }

    #[test]
    fn a_house_hides_what_is_behind_it() {
        let mut w = CollisionWorld::default();
        w.add(house(20.0, (5.0, 30.0)));
        let ear = Vec3::new(0.0, 0.0, 2.0);
        assert_eq!(hidden(&w, ear, Vec3::new(40.0, 0.0, 1.0)), 1.0);
        assert_eq!(hidden(&w, ear, Vec3::new(10.0, 0.0, 1.0)), 0.0, "before it");
        assert_eq!(hidden(&w, ear, Vec3::new(20.0, 0.0, 1.0)), 0.0, "in it");
        let corner = hidden(&w, ear, Vec3::new(40.0, 72.0, 1.0));
        assert!((0.25..1.0).contains(&corner), "round the corner: {corner}");
    }

    #[test]
    fn a_street_is_shut_in_and_a_field_is_not() {
        let mut w = CollisionWorld::default();
        assert_eq!(walls(&w, DVec3::Z * 2.0), 0.0);
        w.add(house(15.0, (5.0, 60.0)));
        let one = walls(&w, DVec3::Z * 2.0);
        w.add(house(-15.0, (5.0, 60.0)));
        assert!(one > 0.2 && walls(&w, DVec3::Z * 2.0) > one, "{one}");
    }
}
