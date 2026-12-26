//! How far the driver's head moving with the bus goes (#3953).

/// How far the head moving with the bus (`Player::move_head`) goes back before the seat's
/// backrest stops it, forwards, and to either side (m, #3953).
pub(super) const HEAD_BACK: f32 = 0.06;
pub(super) const HEAD_FORWARD: f32 = 0.2;
pub(super) const HEAD_SIDE: f32 = 0.15;

/// A head at `p` moving at `v` kept between `lo` and `hi`: stopped where it meets a limit
/// (it does not bounce back off the backrest), free to come away from it again.
pub(super) fn head_stop(p: f32, v: f32, lo: f32, hi: f32) -> (f32, f32) {
    if p < lo {
        (lo, v.max(0.0))
    } else if p > hi {
        (hi, v.min(0.0))
    } else {
        (p, v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (#3953) Thrown back by a hard start the head stops at the backrest, and comes
    /// forward again once the push eases; to the sides and forwards within reach.
    #[test]
    fn the_seat_stops_the_head() {
        assert_eq!(
            head_stop(-0.3, -2.0, -HEAD_BACK, HEAD_FORWARD),
            (-HEAD_BACK, 0.0)
        );
        assert_eq!(
            head_stop(-0.3, 0.5, -HEAD_BACK, HEAD_FORWARD),
            (-HEAD_BACK, 0.5)
        );
        assert_eq!(
            head_stop(0.5, 1.0, -HEAD_BACK, HEAD_FORWARD),
            (HEAD_FORWARD, 0.0)
        );
        assert_eq!(
            head_stop(-0.4, -1.0, -HEAD_SIDE, HEAD_SIDE),
            (-HEAD_SIDE, 0.0)
        );
        assert_eq!(
            head_stop(0.03, -0.2, -HEAD_BACK, HEAD_FORWARD),
            (0.03, -0.2)
        );
    }
}
