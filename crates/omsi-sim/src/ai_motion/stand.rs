//! A body put where somebody else drove the vehicle to.

use super::{AiBody, dir};
use glam::DVec3;

impl AiBody {
    /// Stand at `origin` heading `heading`, beside the way or at an angle to it as the
    /// vehicle was left there, and steer onto the way from there: `place` stands it on the way.
    /// (More than 8 m off the way it is put on it all the same, see `drive`.)
    pub fn stand(
        &mut self,
        origin: DVec3,
        heading: f64,
        speed: f32,
        way: &dyn Fn(f32) -> DVec3,
        ground: Option<&dyn Fn(f64, f64) -> Option<f64>>,
        contact: Option<&dyn crate::rigid::Ground>,
    ) {
        self.place(way, ground, contact, speed);
        self.heading = heading.rem_euclid(360.0);
        self.rear = origin.truncate() + dir(self.heading) * self.rot_long as f64;
        self.ground = None;
        self.contact_z.clear();
        self.step(0.0, speed, way, ground, contact);
    }
}

#[cfg(test)]
mod tests {
    use super::super::MotionKind;
    use super::super::tests::golf;
    use super::*;

    #[test]
    fn a_bicycle_beside_the_kerb_stands_upright_on_the_road() {
        let ground = |x: f64, _y: f64, _top: f64| crate::rigid::GroundProbe {
            below: Some(if x > 0.2 { 10.15 } else { 10.0 }),
            above: None,
        };
        let way = |d: f32| DVec3::new(0.0, d as f64, 10.0);
        // (an axle of no width in the file keeps its two wheels)
        for (width, upright) in [(0.4, true), (0.0, false)] {
            let mut def = golf();
            def.axles.iter_mut().for_each(|a| a.max_width = width);
            let mut body = AiBody::new(&def, MotionKind::Road);
            body.place(&way, None, Some(&ground), 0.0);
            body.step(1.0 / 30.0, 0.0, &way, None, Some(&ground));
            let (z, bank) = (body.position.z, body.bank_deg.abs());
            assert_eq!((z - 10.0).abs() < 0.01, upright, "{width}: {z}");
            assert_eq!(bank < 0.1, upright, "{width}: {bank}");
        }
    }

    /// A lane laid half a metre over its drawn road (a junction's paths): with no wheel
    /// near the lane's height the car comes down onto the road instead of driving in the air;
    /// a road far below (under a bridge the lane crosses) still does not pull it down.
    #[test]
    fn a_car_over_a_lower_road_comes_down_onto_it() {
        let def = golf();
        for (drop, expect) in [(0.5f64, 9.5f64), (6.0, 10.0)] {
            let ground = move |_x: f64, _y: f64, top: f64| {
                let z = 10.0 - drop;
                crate::rigid::GroundProbe {
                    below: (z <= top).then_some(z),
                    above: None,
                }
            };
            let way = |d: f32| DVec3::new(0.0, d as f64, 10.0);
            let mut body = AiBody::new(&def, MotionKind::Road);
            body.place(&way, None, Some(&ground), 0.0);
            let mut x = 0.0f32;
            for _ in 0..60 {
                x += 0.2;
                let at = x;
                body.step(1.0 / 30.0, 6.0, &|d| way(at + d), None, Some(&ground));
            }
            assert!(
                (body.position.z - expect).abs() < 0.02,
                "drop {drop}: body at {:.3}",
                body.position.z
            );
        }
    }
}
