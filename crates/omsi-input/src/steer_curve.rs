//! The steering for "Full lock at: as the bus" (#4154): the player's wheel and the cab's turn
//! alike at every angle, not only at the full lock.

/// The steering for a wheel turned `share` of the way to the bus's full lock (`lock`, the
/// axle's, radians). The axle turns by `atan(steering x tan(lock))` and the cab's wheel with
/// it, so the steering that turns the axle `share` of its lock is `tan(share x lock) /
/// tan(lock)`. Without a usable `lock`, `share` as it is.
pub fn one_to_one(share: f32, lock: f32) -> f32 {
    if !(lock > 0.01 && lock < 1.5) {
        return share;
    }
    (share.clamp(-1.0, 1.0) * lock).tan() / lock.tan()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_axle_turns_as_far_as_the_wheel_at_every_angle() {
        let lock = 0.75_f32;
        for share in [-1.0, -0.5, 0.0, 0.1, 0.25, 0.5, 0.9, 1.0_f32] {
            let axle = (one_to_one(share, lock) * lock.tan()).atan();
            assert!((axle - share * lock).abs() < 1e-5, "{share}: {axle}");
        }
        // no lock given: the share as it is
        assert_eq!(one_to_one(0.5, 0.0), 0.5);
    }
}
