//! What stands around the listener, as the acoustics need it: walls on how many sides, and
//! buildings between the ear and a sound.

use glam::{DVec2, DVec3, Vec3};
use omsi_audio::{WALL_REACH, WALLS};
use omsi_geometry::HousesAround;

/// A way round a corner this much longer than the straight one is not heard as one (m).
const DETOUR: f64 = 40.0;
/// How far beside the straight way corners are looked for (m).
const BESIDE: [f64; 7] = [4.0, 6.5, 9.0, 12.5, 16.0, 21.0, 26.0];

/// The houses around the listener.
pub fn houses(ground: &omsi_sim::world_data::GroundTiles, ear: DVec3) -> HousesAround<'_> {
    let size = omsi_map::tile_size();
    let [x, y] = [ear.x, ear.y].map(|v| (v / size).floor() as i32);
    let tiles = (-1..=1).flat_map(|j| (-1..=1).map(move |i| (x + i, y + j)));
    HousesAround::new(tiles.filter_map(|k| {
        let t = ground.surfaces.get(&k)?;
        Some((DVec2::new(k.0 as f64, k.1 as f64) * size, &t.sound.houses))
    }))
}

/// How far the nearest wall is that way (m; 0: none in reach).
pub fn wall(c: &HousesAround, ear: DVec3, side: usize) -> f32 {
    let a = side as f64 * std::f64::consts::TAU / WALLS as f64;
    let way = DVec3::new(a.sin(), a.cos(), 0.1) * WALL_REACH as f64;
    c.meets(ear, ear + way)
        .map_or(0.0, |far| far.max(0.5) as f32)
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

/// How much of the way from the ear to a sound houses hide (0..1): the straight line, and
/// the ways a sound bends round a corner or over a roof. With the corner it comes round.
pub fn hidden(c: &HousesAround, ear: Vec3, at: Vec3) -> (f32, Option<Vec3>) {
    let (ear, at) = (omsi_audio::place::world(ear), omsi_audio::place::world(at));
    let Some(first) = c.meets(ear, at) else {
        return (0.0, None);
    };
    let along = (at - ear).truncate().normalize_or_zero();
    let side = DVec3::new(along.y, -along.x, 0.0);
    let ways = [at + side * 5.0, at - side * 5.0, at + DVec3::Z * 6.0];
    let shut = ways
        .into_iter()
        .filter(|w| c.meets(ear, *w).is_some())
        .count();
    let corner = corner(c, ear, at, first, side).map(omsi_audio::place::near);
    ((1 + shut) as f32 / 4.0, corner)
}

/// The nearest point beside the straight way that both ends see: by the first wall met from
/// the ear, or by the one met from the sound.
fn corner(c: &HousesAround, ear: DVec3, at: DVec3, first: f64, side: DVec3) -> Option<DVec3> {
    let straight = (at - ear).length();
    let last = straight - c.meets(at, ear)?;
    let mut ways: Vec<(f64, DVec3)> = [first, last]
        .into_iter()
        .flat_map(|far| BESIDE.map(|b| [(far, b), (far, -b)]).into_iter().flatten())
        .map(|(far, beside)| {
            let p = ear + (at - ear) * (far / straight) + side * beside;
            let p = p.truncate().extend(ear.z);
            ((p - ear).length() + (at - p).length(), p)
        })
        .filter(|w| w.0 < straight + DETOUR)
        .collect();
    ways.sort_by(|a, b| a.0.total_cmp(&b.0));
    let open = |p: DVec3| !c.covers(p) && c.meets(ear, p).is_none() && c.meets(p, at).is_none();
    ways.into_iter().map(|w| w.1).find(|p| open(*p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Mat4;
    use omsi_geometry::{Column, Houses};

    /// Houses of 10 m by 120 m, their middles so far east.
    fn town(east: &[f32]) -> Houses {
        let block: Vec<Column> = (0..10 * 120)
            .map(|k| {
                [
                    (k % 10) as f32 - 4.5,
                    (k / 10) as f32 - 59.5,
                    f32::MIN,
                    15.0,
                ]
            })
            .collect();
        let at = |x: &f32| Mat4::from_translation(Vec3::new(150.0 + x, 150.0, 0.0));
        Houses::new(300.0, east.iter().map(|x| (&block[..], at(x))))
    }

    fn near(h: &Houses) -> HousesAround<'_> {
        HousesAround::new([(DVec2::splat(-150.0), h)].into_iter())
    }

    #[test]
    fn a_house_hides_what_is_behind_it() {
        let h = town(&[20.0]);
        let ear = Vec3::new(0.0, 30.0, 2.0);
        let hidden = |x: f32, y: f32| hidden(&near(&h), ear, Vec3::new(x, y, 1.0));
        assert_eq!(hidden(40.0, 0.0).0, 1.0);
        assert_eq!(hidden(10.0, 0.0), (0.0, None), "before it");
        assert_eq!(hidden(20.0, 30.0), (0.0, None), "in it");
        let (share, corner) = hidden(40.0, 72.0);
        assert!((0.25..=1.0).contains(&share), "round the corner: {share}");
        let corner = corner.unwrap();
        assert!((60.0..80.0).contains(&corner.y), "{corner}");
        assert!((10.0..30.0).contains(&corner.x), "{corner}");
    }

    fn around(h: &Houses) -> [f32; WALLS] {
        std::array::from_fn(|k| wall(&near(h), DVec3::Z * 2.0, k))
    }

    #[test]
    fn a_street_is_shut_in_and_a_field_is_not() {
        assert_eq!(shut_in(&around(&town(&[]))), 0.0);
        let one = shut_in(&around(&town(&[15.0])));
        let both = shut_in(&around(&town(&[15.0, -15.0])));
        assert!(one > 0.2 && both > one, "{one} {both}");
    }

    #[test]
    fn a_front_answers_once_from_its_nearest_point() {
        let back = facing(&around(&town(&[25.0, 15.0])));
        assert!((back[3] - 10.0).abs() <= 2.0, "due east: {back:?}");
        assert_eq!(back.iter().filter(|w| **w > 0.0).count(), 1, "{back:?}");
    }
}
