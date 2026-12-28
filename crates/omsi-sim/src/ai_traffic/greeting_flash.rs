//! The drivers of timetable buses flash their high beam at the bus they meet (#4092,
//! `ai_greet_flash`): at the player's, and at each other near it. It goes through `AI_Light`,
//! which the vehicles' scripts take for the high beam at 2 (day and night alike).

use super::*;
use hashbrown::HashSet;

/// How far apart two buses meeting still flash at each other (m).
const SEEN: f64 = 80.0;
/// How far to the side the other bus may be (m): on this road, not on the next street.
const BESIDE: f64 = 14.0;
/// A bus this slow stands (m/s): two of them face to face at a terminus greet nobody.
const STANDS: f32 = 0.5;
/// How far from the player buses greet each other (m): farther off nobody sees it.
const NEAR_PLAYER: f64 = 250.0;
/// The share of drivers who flash; each one makes up their mind anew at each meeting.
const GREETS: f32 = 0.9;
/// Twice on, in seconds since the greeting began.
const LIT: [(f32, f32); 2] = [(0.0, 0.25), (0.45, 0.7)];

#[derive(Default)]
pub struct GreetingFlashes {
    pub on: bool,
    /// The pairs that have met (the player's bus is 0), for as long as they are near.
    met: HashSet<(u64, u64)>,
    /// Who flashes, and since when (s; below 0: about to).
    flashing: Vec<(u64, f32)>,
}

/// A bus that may greet: the player's under 0, the way it faces, and whether it drives.
#[derive(Clone, Copy)]
struct Bus {
    id: u64,
    at: DVec3,
    way: DVec2,
    drives: bool,
}

/// Whether two buses come towards each other on one road and are near enough to greet.
fn meet(a: &Bus, b: &Bus) -> bool {
    let to = (b.at - a.at).truncate();
    (a.drives || b.drives)
        && to.length() < SEEN
        && to.dot(a.way) > 0.0
        && to.dot(b.way) < 0.0
        && a.way.dot(b.way) < -0.5
        && to.perp_dot(a.way).abs().min(to.perp_dot(b.way).abs()) < BESIDE
}

/// Two numbers from 0 to 1 for driver `id` at a meeting in the step of `dice`.
fn whim(dice: u64, id: u64) -> (f32, f32) {
    let mut x = dice ^ id.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    let part = |v: u64| (v & 0xFFFF) as f32 / 65536.0;
    (part(x), part(x >> 32))
}

fn way(heading: f64) -> DVec2 {
    let h = heading.to_radians();
    DVec2::new(h.sin(), h.cos())
}

impl GreetingFlashes {
    /// Whether vehicle `id` has its high beam on for a greeting now.
    pub fn lit(&self, id: u64) -> bool {
        self.flashing
            .iter()
            .any(|&(of, t)| of == id && LIT.iter().any(|l| t >= l.0 && t < l.1))
    }

    /// `dice`: a random number of this step.
    fn step(&mut self, dt: f32, buses: &[Bus], dice: u64) {
        for f in &mut self.flashing {
            f.1 += dt;
        }
        self.flashing.retain(|f| f.1 < LIT[1].1);
        for (k, a) in buses.iter().enumerate() {
            for b in &buses[k + 1..] {
                let pair = (a.id.min(b.id), a.id.max(b.id));
                if !meet(a, b) || !self.met.insert(pair) {
                    continue;
                }
                // (nearly every driver does, each a moment of their own later)
                for id in [a.id, b.id].into_iter().filter(|&id| id != 0) {
                    let (greets, delay) = whim(dice, id);
                    if greets < GREETS {
                        self.flashing.push((id, -0.2 - delay * 0.4));
                    }
                }
            }
        }
        self.met.retain(|(a, b)| {
            let near = |id: &u64| buses.iter().any(|x| x.id == *id);
            near(a) && near(b)
        });
    }
}

impl TrafficSim {
    pub(super) fn greeting_flashes(&mut self, dt: f32) {
        let Some(player) = self.player.filter(|_| self.greeting_flash.on) else {
            self.greeting_flash.flashing.clear();
            return;
        };
        let bus = |id, at, heading, speed: f32| Bus {
            id,
            at,
            way: way(heading),
            drives: speed.abs() > STANDS,
        };
        let mut buses = vec![bus(0, player.0, player.1, player.4)];
        for c in self.cars.iter().filter(|c| c.is_bus()) {
            let v = &c.vehicle;
            if (v.position - player.0).length_squared() < NEAR_PLAYER * NEAR_PLAYER {
                buses.push(bus(c.id, v.position, v.heading, c.state.speed));
            }
        }
        let dice = self.rand();
        self.greeting_flash.step(dt, &buses, dice);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(id: u64, y: f64, heading: f64) -> Bus {
        Bus {
            id,
            at: DVec3::new(0.0, y, 0.0),
            way: way(heading),
            drives: true,
        }
    }

    #[test]
    fn a_bus_coming_the_other_way_flashes_twice_and_once_a_meeting() {
        let mut g = GreetingFlashes::default();
        let (me, other) = (at(0, 0.0, 0.0), at(5, 60.0, 180.0));
        let greets = (0..).find(|&d| whim(d, 5).0 < GREETS).unwrap();
        let (mut lit, mut before) = (0, false);
        for _ in 0..150 {
            g.step(0.02, &[me, other], greets);
            let now = g.lit(5);
            lit += (now && !before) as i32;
            before = now;
        }
        assert_eq!(lit, 2);
        // gone and met again: greeted again
        g.step(0.02, &[me], greets);
        g.step(0.02, &[me, other], greets);
        assert_eq!(g.flashing.len(), 1);
    }

    #[test]
    fn nearly_every_driver_greets_and_none_always_or_never() {
        for id in 1..20 {
            let greeted = (0..1000).filter(|&n| {
                let mut g = GreetingFlashes::default();
                g.step(0.02, &[at(0, 0.0, 0.0), at(id, 60.0, 180.0)], n);
                !g.flashing.is_empty()
            });
            let n = greeted.count();
            assert!((850..950).contains(&n), "driver {id}: {n} of 1000");
        }
        // two who meet decide each for themselves
        let differ = (0..1000).filter(|&n| (whim(n, 5).0 < GREETS) != (whim(n, 6).0 < GREETS));
        assert!(differ.count() > 100);
    }

    #[test]
    fn a_bus_ahead_the_same_way_or_far_off_or_gone_by_does_not() {
        for other in [at(5, 60.0, 0.0), at(5, 90.0, 180.0), at(5, -20.0, 180.0)] {
            let mut g = GreetingFlashes::default();
            g.step(0.02, &[at(0, 0.0, 0.0), other], 0);
            assert!(g.flashing.is_empty());
        }
    }

    #[test]
    fn a_bus_in_the_next_street_or_two_that_stand_do_not() {
        let me = at(0, 0.0, 0.0);
        let beside = |x: f64| Bus {
            at: DVec3::new(x, 40.0, 0.0),
            ..at(5, 0.0, 180.0)
        };
        let stands = |b: Bus| Bus { drives: false, ..b };
        assert!(meet(&me, &beside(4.0)) && !meet(&me, &beside(40.0)));
        assert!(!meet(&stands(me), &stands(beside(4.0))));
        assert!(meet(&stands(me), &beside(4.0)), "one that drives past");
    }
}
