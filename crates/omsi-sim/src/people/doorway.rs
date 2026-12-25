//! When a walker goes through a bus door: walking at the opening, not merely past it (#4985).

use glam::DVec2;

/// How squarely somebody has to walk at a door to go through it (the cosine of the angle
/// between their way and the door's): within 45 degrees of straight on.
const HEAD_ON: f64 = 0.7;

/// Whether somebody walking with `vel` goes through a door whose way through runs along
/// `through` (outside to inside to get in, the other way round to get out). Any step with the
/// least part of it towards the door used to do: walking along a bus with its doors open, or
/// down its aisle past one, pulled the walker through.
pub fn walks_through(through: DVec2, vel: DVec2) -> bool {
    let (through, going) = (through.normalize_or_zero(), vel.normalize_or_zero());
    through.dot(going) >= HEAD_ON
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walking(degrees: f64) -> DVec2 {
        let a = degrees.to_radians();
        DVec2::new(a.cos(), a.sin()) * 1.4
    }

    #[test]
    fn only_somebody_walking_at_the_door_goes_through() {
        // the door leads along +x
        let door = DVec2::new(0.8, 0.0);
        for at in [0.0, 30.0, -30.0, 44.0] {
            assert!(walks_through(door, walking(at)), "{at} degrees");
        }
        // along the bus's side, a little towards it, and away from it
        for past in [60.0, -60.0, 85.0, 90.0, -90.0, 135.0, 180.0] {
            assert!(!walks_through(door, walking(past)), "{past} degrees");
        }
    }

    #[test]
    fn nobody_goes_through_standing_still_or_with_no_way_given() {
        assert!(!walks_through(DVec2::X, DVec2::ZERO));
        assert!(!walks_through(DVec2::ZERO, DVec2::X));
    }
}
