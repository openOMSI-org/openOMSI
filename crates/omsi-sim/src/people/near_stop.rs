use glam::DVec3;

/// How far before their stop riders ring and get up with `stand_near_stop` (m).
const REACH: f64 = 500.0;

/// The bus as a rider takes it when choosing where to ring: never farther than `REACH`, so
/// that a long leg is chosen from like a short one (#5120).
pub(super) fn seen_from(bus: DVec3, stop: DVec3) -> DVec3 {
    stop + (bus - stop).clamp_length_max(REACH)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::people::pax::*;

    #[test]
    fn riders_wait_for_the_last_stretch_of_a_long_leg() {
        let stop = RequestStop {
            id: 1,
            name: "Far".into(),
            alias: String::new(),
            pos: DVec3::ZERO,
        };
        // with *Passengers ask for their stop early* as without it
        for early in [false, true] {
            let mut rider = Pax::new(1.1, 0.999);
            rider.dest = Some("Far".into());
            let mut asks =
                |m: f64| rider.wants_stop_at(&stop, seen_from(DVec3::Y * m, stop.pos), true, early);
            assert!(!asks(17_000.0));
            assert!(!asks(501.0));
            assert!(asks(499.0));
        }
        // the last one to ring on a long leg: half of the 500 m early, else 100 m
        for (early, last) in [(false, 100.0), (true, 250.0)] {
            let mut rider = Pax::new(1.1, 0.0);
            rider.dest = Some("Far".into());
            let mut asks =
                |m: f64| rider.wants_stop_at(&stop, seen_from(DVec3::Y * m, stop.pos), true, early);
            assert!(!asks(17_000.0));
            assert!(!asks(last + 1.0));
            assert!(asks(last - 1.0));
        }
    }
}
