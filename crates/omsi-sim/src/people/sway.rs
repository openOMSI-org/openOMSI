//! Riders of the player's bus sway with it (`PeopleSim::sway`, the setting "Passengers sway
//! with the bus", #5342): forwards when it brakes, outwards in a bend, each a little
//! differently, those who sit only slightly. For OMSI's own walking and standing pose, which
//! stands like a post; the natural animations have a sway of their own (`Motion::lean`).

use super::*;

/// Degrees for each m/s² of the floor's acceleration, and the most.
const GIVE: f64 = 1.5;
const MOST: f64 = 9.0;
/// The share of it for somebody who sits.
const SEATED: f64 = 0.2;
/// Accelerations above this (m/s²) are no driving: a collision, a bus set down.
const HARDEST: f64 = 6.0;

/// A body on its feet, pulled by the floor: a damped spring, in m/s² of pull.
#[derive(Clone, Copy, Debug, Default)]
struct Spring {
    at: DVec2,
    speed: DVec2,
}

impl Spring {
    fn step(&mut self, dt: f64, pull: DVec2, stiff: f64, damp: f64) {
        // (in short steps: at a long one the spring swings itself up)
        let steps = (dt / 0.03).ceil().clamp(1.0, 20.0);
        let h = dt.min(0.6) / steps;
        for _ in 0..steps as usize {
            self.speed += ((pull - self.at) * stiff - self.speed * damp) * h;
            self.at += self.speed * h;
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Sway {
    /// The setting is on, and people have OMSI's own pose.
    pub on: bool,
    /// Somebody firm on their feet, and somebody loose: everybody is between the two.
    firm: Spring,
    loose: Spring,
}

/// 0 to 1, for person `id`, one number for each `k`.
fn own(id: u32, k: u64) -> f64 {
    let z = omsi_script::mix_seed((id as u64) << 3 | k);
    (z >> 11) as f64 / (1u64 << 53) as f64
}

impl Sway {
    fn step(&mut self, dt: f64, a: Vec3) {
        let pull = -a.truncate().as_dvec2();
        let pull = if pull.is_finite() { pull } else { DVec2::ZERO };
        let pull = pull.clamp_length_max(HARDEST);
        self.firm.step(dt, pull, 45.0, 10.0);
        self.loose.step(dt, pull, 22.0, 5.0);
    }

    /// Which way person `id` leans, in the bus (x right, y forward), and how far (degrees).
    fn lean(&self, id: u32, seated: bool) -> DVec2 {
        let lean = self.firm.at.lerp(self.loose.at, own(id, 0));
        let give = GIVE * (0.7 + 0.6 * own(id, 1)) * if seated { SEATED } else { 1.0 };
        (lean * give).clamp_length_max(MOST)
    }
}

/// The turn that tips somebody standing upright over by `lean` (degrees, in the axes of a bus
/// heading `heading` degrees), about their feet.
fn tip(lean: DVec2, heading: f64) -> Mat4 {
    let to = DVec2::from_angle(-heading.to_radians()).rotate(lean);
    let axis = Vec3::new(-to.y as f32, to.x as f32, 0.0);
    match axis.try_normalize() {
        Some(axis) => Mat4::from_axis_angle(axis, lean.length().to_radians() as f32),
        None => Mat4::IDENTITY,
    }
}

impl PeopleSim {
    /// Once a frame, before the riders are put where they are drawn.
    pub(super) fn sway_tick(&mut self, dt: f32, bus: Option<&PlayerBusView>) {
        match bus.filter(|_| self.sway.on) {
            Some(bus) => self.sway.step(dt as f64, bus.a_trans),
            None => (self.sway.firm, self.sway.loose) = Default::default(),
        }
    }

    /// How rider `i` of `bus` leans over with it, on top of the tilt of the floor.
    pub(super) fn sways(&self, i: usize, bus: BusId) -> Mat4 {
        let p = &self.people[i];
        let still = match self.pax(i) {
            Some(x) => x.fall.is_none() && p.carry != Carry::Wheelchair,
            None => false,
        };
        if !self.sway.on || bus != BusId::Player || !still {
            return Mat4::IDENTITY;
        }
        let seated = self.pax(i).is_some_and(|x| x.pax_state.round() >= 1.5);
        tip(self.sway.lean(p.id, seated), p.heading - p.lheading)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// After `s` seconds of the acceleration `a`.
    fn after(s: f64, a: Vec3) -> Sway {
        let mut w = Sway::default();
        (0..(s * 60.0) as usize).for_each(|_| w.step(1.0 / 60.0, a));
        w
    }

    #[test]
    fn braking_throws_them_forwards_and_a_bend_outwards() {
        let brake = after(3.0, Vec3::new(0.0, -2.0, 0.0)).lean(7, false);
        assert!(brake.y > 1.5 && brake.x.abs() < 1e-6, "{brake}");
        // (to the left: the floor is pulled left, they lean right)
        assert!(after(3.0, Vec3::new(-2.0, 0.0, 0.0)).lean(7, false).x > 1.5);
    }

    #[test]
    fn each_differently_and_nobody_over() {
        let w = after(0.3, Vec3::new(0.0, -5.0, 0.0));
        assert!((w.lean(1, false) - w.lean(2, false)).length() > 0.05);
        let hard = after(2.0, Vec3::new(300.0, 0.0, 0.0));
        assert!((0..50).all(|id| hard.lean(id, false).length() <= MOST + 1e-9));
        assert!(hard.lean(3, true).length() < 0.3 * hard.lean(3, false).length() + 0.5);
        assert_eq!(after(1.0, Vec3::NAN).lean(1, false), DVec2::ZERO);
    }

    #[test]
    fn the_head_goes_that_way() {
        // (a bus heading east: forwards is east)
        let head = tip(DVec2::new(0.0, 5.0), 90.0).transform_vector3(Vec3::Z);
        assert!(
            head.x > 0.08 && head.y.abs() < 1e-4 && head.z > 0.99,
            "{head}"
        );
        assert_eq!(tip(DVec2::ZERO, 30.0), Mat4::IDENTITY);
    }

    #[test]
    fn a_long_frame_does_not_swing_it_up() {
        let mut w = Sway::default();
        (0..100).for_each(|_| w.step(0.5, Vec3::new(0.0, 3.0, 0.0)));
        assert!(w.lean(1, false).length() < MOST);
    }
}
