//! Which place in a bus a walker sits down on: the one they look at (#4984).

use super::{BusId, PeopleSim};
use glam::{DVec3, Vec3};

/// Where a walker in a bus looks from, and which way.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub eye: DVec3,
    pub dir: DVec3,
}

impl Look {
    /// From `eye`, turned `yaw` degrees (OMSI's: 0 = +y, clockwise) and `pitch` up.
    pub fn new(eye: DVec3, yaw: f64, pitch: f64) -> Self {
        let (yaw, pitch) = (yaw.to_radians(), pitch.to_radians());
        let dir = DVec3::new(
            yaw.sin() * pitch.cos(),
            yaw.cos() * pitch.cos(),
            pitch.sin(),
        );
        Self { eye, dir }
    }
}

/// A place to sit down on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// The driver's.
    Wheel,
    /// The passenger seat with this number.
    Seat(usize),
}

/// Farther than this off the middle of the view (radians) a place is not looked at.
const IN_VIEW: f64 = 0.9;
/// What a metre of distance counts against a place (radians off the middle of the view): of
/// two seats behind each other the nearer one is meant.
const PER_METRE: f64 = 0.15;
/// How far a seat's floor may be over or under the walker's feet: a step or a wheel arch, not
/// the other deck of a double-decker.
const SAME_DECK: f64 = 1.0;
/// The middle of somebody seated, over the seat's floor: what one looks at.
const SEAT_MIDDLE: f64 = 0.6;

/// The place of `places` (with the floor each stands on) that is looked at, the nearest to
/// `feet` when none is in view.
fn pick(look: Look, feet: DVec3, places: &[(Place, DVec3)]) -> Option<Place> {
    let seen = places.iter().filter_map(|(place, floor)| {
        let way = *floor + DVec3::Z * SEAT_MIDDLE - look.eye;
        let off = look.dir.angle_between(way);
        (off < IN_VIEW).then_some((*place, off + PER_METRE * way.length()))
    });
    let near = places
        .iter()
        .map(|(place, floor)| (*place, (*floor - feet).truncate().length()));
    seen.min_by(|a, b| a.1.total_cmp(&b.1))
        .or_else(|| near.min_by(|a, b| a.1.total_cmp(&b.1)))
        .map(|x| x.0)
}

impl PeopleSim {
    /// Where a walker standing at `feet` in bus `bus` sits down: a free seat of their deck
    /// within `reach`, or the driver's place, whose floor is `wheel` (None when they may not
    /// have it).
    pub fn place_looked_at(
        &self,
        bus: BusId,
        feet: DVec3,
        look: Look,
        wheel: Option<DVec3>,
        reach: f64,
    ) -> Option<Place> {
        let within = |floor: &DVec3| {
            (*floor - feet).truncate().length() < reach && (floor.z - feet.z).abs() < SAME_DECK
        };
        let mut places: Vec<(Place, DVec3)> = Vec::new();
        places.extend(wheel.filter(within).map(|floor| (Place::Wheel, floor)));
        if let Some(bn) = self.last_buses.iter().find(|b| b.id == bus) {
            let taken = self.seats.get(&bn.id);
            for (k, seat) in bn.cabin.seats.iter().enumerate() {
                if !seat.seated || taken.and_then(|t| t.get(k)).copied().unwrap_or(false) {
                    continue;
                }
                let floor = bn.world(seat.floor);
                if within(&floor) {
                    places.push((Place::Seat(k), floor));
                }
            }
        }
        pick(look, feet, &places)
    }

    /// The floor under the driver's seat of vehicle `v` (bus frame).
    pub fn driver_floor(&mut self, v: &crate::VehicleInstance) -> Option<Vec3> {
        let seat = Vec3::from(self.cabin_for(v)?.data.driver_positions.first()?.pos);
        // (the driver's position is the hip, half a metre over the cab floor)
        Some(seat - Vec3::Z * 0.5)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EYES: DVec3 = DVec3::new(0.0, 0.0, 1.62);

    /// An aisle along +y: rows of an aisle seat and a window seat to the right.
    fn rows() -> Vec<(Place, DVec3)> {
        [(0.45, 0.8), (0.9, 0.8), (0.45, 1.6), (0.9, 1.6)]
            .iter()
            .enumerate()
            .map(|(k, (x, y))| (Place::Seat(k), DVec3::new(*x, *y, 0.0)))
            .collect()
    }

    fn looking_at(at: DVec3) -> Look {
        Look {
            eye: EYES,
            dir: (at + DVec3::Z * SEAT_MIDDLE - EYES).normalize(),
        }
    }

    #[test]
    fn each_seat_can_be_picked_by_looking_at_it() {
        let rows = rows();
        for (place, floor) in &rows {
            assert_eq!(
                pick(looking_at(*floor), DVec3::ZERO, &rows),
                Some(*place),
                "{floor}"
            );
        }
    }

    #[test]
    fn the_drivers_place_is_one_among_the_others() {
        let mut places = rows();
        let wheel = DVec3::new(-0.7, 1.2, 0.0);
        places.push((Place::Wheel, wheel));
        assert_eq!(
            pick(looking_at(wheel), DVec3::ZERO, &places),
            Some(Place::Wheel)
        );
        // beside the cab, looking at the seats across the aisle
        assert_eq!(
            pick(looking_at(places[0].1), DVec3::ZERO, &places),
            Some(places[0].0)
        );
    }

    #[test]
    fn with_no_seat_in_view_the_nearest_is_taken() {
        let away = Look::new(EYES, 180.0, 0.0);
        assert_eq!(pick(away, DVec3::ZERO, &rows()), Some(Place::Seat(0)));
        assert_eq!(pick(away, DVec3::ZERO, &[]), None);
    }

    #[test]
    fn the_look_follows_omsis_headings() {
        let near = |yaw, pitch, want: DVec3| {
            let dir = Look::new(EYES, yaw, pitch).dir;
            assert!((dir - want).length() < 1e-9, "{yaw} {pitch}: {dir}");
        };
        near(0.0, 0.0, DVec3::Y);
        near(90.0, 0.0, DVec3::X);
        near(0.0, -90.0, -DVec3::Z);
    }
}
