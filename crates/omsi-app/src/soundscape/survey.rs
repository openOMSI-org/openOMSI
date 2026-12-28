//! What stands around the listener, as the acoustics need it: walls on how many sides, and
//! buildings between the ear and a sound.

use glam::{DVec3, Vec3};
use omsi_audio::{WALL_REACH, WALLS};
use omsi_sim::collision::{CollisionWorld, Obb};

/// What counts as a building: half its width and its height (m).
const HALF: f64 = 2.5;
const HEIGHT: f64 = 3.5;
/// A way round a corner this much longer than the straight one is not heard as one (m).
const DETOUR: f64 = 40.0;

/// How far the nearest wall is that way (m; 0: none in reach).
pub fn wall(c: &CollisionWorld, ear: DVec3, side: usize) -> f32 {
    let a = side as f64 * std::f64::consts::TAU / WALLS as f64;
    let way = DVec3::new(a.sin(), a.cos(), 0.1);
    let mut far = None;
    // (the box found first need not be the nearest)
    for _ in 0..4 {
        let to = far.unwrap_or(WALL_REACH as f64);
        let Some(o) = c.ray_blocker(ear, ear + way * to, HALF, HEIGHT) else {
            break;
        };
        let at = to * entered(&o, ear, ear + way * to);
        if far.is_some_and(|f| at > f - 0.05) {
            break;
        }
        far = Some(at.max(0.5));
    }
    far.map_or(0.0, |f| f as f32)
}

/// How far along the way from `a` to `b` the box begins (0..1).
fn entered(o: &Obb, a: DVec3, b: DVec3) -> f64 {
    let rel = a.truncate() - o.center;
    let way = (b - a).truncate();
    o.axes()
        .into_iter()
        .zip([o.half.x, o.half.y])
        .filter(|(axis, _)| way.dot(*axis).abs() > 1e-9)
        .map(|(axis, half)| {
            let (p, d) = (rel.dot(axis), way.dot(axis));
            ((-half - p) / d).min((half - p) / d)
        })
        .fold(0.0, f64::max)
}

/// How shut in by walls the listener is (0 the open field, 1 a street of houses).
pub fn shut_in(walls: &[f32; WALLS]) -> f32 {
    let sides = walls.iter().filter(|w| **w > 0.0).count() as f32 / WALLS as f32;
    ((sides - 0.1) / 0.5).clamp(0.0, 1.0)
}

/// The walls a sound comes straight back from: a long front is met by several of the ways, and
/// answers from the nearest only.
pub fn facing(walls: &[f32; WALLS]) -> [f32; WALLS] {
    let far = |k: usize| match walls[k % WALLS] {
        w if w > 0.0 => w,
        _ => f32::MAX,
    };
    std::array::from_fn(|k| {
        let nearest = far(k) < far(k + WALLS - 1) && far(k) <= far(k + 1);
        if nearest { walls[k] } else { 0.0 }
    })
}

/// How much of the way from the ear to a sound buildings hide (0..1): the straight line, and
/// the ways a sound bends round a corner or over a roof. With the corner it comes round.
pub fn hidden(c: &CollisionWorld, ear: Vec3, at: Vec3) -> (f32, Option<Vec3>) {
    let (ear, at) = (ear.as_dvec3(), at.as_dvec3());
    // (from both ends: a box one of them stands in - a depot, the shop that hums - does not count)
    let shut =
        |to: DVec3| c.ray_blocked(ear, to, HALF, HEIGHT) && c.ray_blocked(to, ear, HALF, HEIGHT);
    if !shut(at) {
        return (0.0, None);
    }
    let along = (at - ear).truncate().normalize_or_zero();
    let side = DVec3::new(along.y, -along.x, 0.0) * 5.0;
    let ways = [at + side, at - side, at + DVec3::Z * 6.0];
    let share = (1 + ways.into_iter().filter(|w| shut(*w)).count()) as f32 / 4.0;
    (share, corner(c, ear, at).map(|c| c.as_vec3()))
}

/// The corner with the shortest way round, of the first buildings met from both ends.
fn corner(c: &CollisionWorld, ear: DVec3, at: DVec3) -> Option<DVec3> {
    let straight = (at - ear).length();
    let met = [(ear, at), (at, ear)].map(|(a, b)| c.ray_blocker(a, b, HALF, HEIGHT));
    let mut ways: Vec<(f64, DVec3)> = met
        .into_iter()
        .flatten()
        .flat_map(|o| {
            o.corners().map(|p| {
                let out = p + (p - o.center).normalize_or_zero();
                let p = out.extend(ear.z);
                ((p - ear).length() + (at - p).length(), p)
            })
        })
        .filter(|w| w.0 < straight + DETOUR)
        .collect();
    ways.sort_by(|a, b| a.0.total_cmp(&b.0));
    let open =
        |p: DVec3| !c.ray_blocked(ear, p, HALF, HEIGHT) && !c.ray_blocked(at, p, HALF, HEIGHT);
    ways.into_iter().map(|w| w.1).find(|p| open(*p))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(hidden(&w, ear, Vec3::new(40.0, 0.0, 1.0)).0, 1.0);
        assert_eq!(
            hidden(&w, ear, Vec3::new(10.0, 0.0, 1.0)).0,
            0.0,
            "before it"
        );
        assert_eq!(hidden(&w, ear, Vec3::new(20.0, 0.0, 1.0)).0, 0.0, "in it");
        let (share, corner) = hidden(&w, ear, Vec3::new(40.0, 72.0, 1.0));
        assert!((0.25..1.0).contains(&share), "round the corner: {share}");
        let corner = corner.unwrap();
        assert!(
            (corner - Vec3::new(15.0, 30.0, 2.0)).length() < 2.0,
            "{corner}"
        );
    }

    fn around(w: &CollisionWorld) -> [f32; WALLS] {
        std::array::from_fn(|k| wall(w, DVec3::Z * 2.0, k))
    }

    #[test]
    fn a_street_is_shut_in_and_a_field_is_not() {
        let mut w = CollisionWorld::default();
        assert_eq!(shut_in(&around(&w)), 0.0);
        w.add(house(15.0, (5.0, 60.0)));
        let one = shut_in(&around(&w));
        w.add(house(-15.0, (5.0, 60.0)));
        assert!(one > 0.2 && shut_in(&around(&w)) > one, "{one}");
    }

    #[test]
    fn a_front_answers_once_from_its_nearest_point() {
        let mut w = CollisionWorld::default();
        w.add(house(25.0, (5.0, 60.0)));
        w.add(house(15.0, (5.0, 60.0)));
        let back = facing(&around(&w));
        assert!((back[3] - 10.0).abs() < 0.1, "due east: {back:?}");
        assert_eq!(back.iter().filter(|w| **w > 0.0).count(), 1, "{back:?}");
    }
}
