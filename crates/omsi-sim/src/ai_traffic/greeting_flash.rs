//! The drivers of timetable buses flash their high beam at the bus they meet (#4092,
//! `ai_greet_flash`): at the player's, and at each other near it. It goes through `AI_Light`,
//! which the vehicles' scripts take for the high beam at 2 (day and night alike).

use super::*;
use hashbrown::HashSet;

/// How far apart two buses meeting still flash at each other (m).
const SEEN: f64 = 80.0;
/// How far from the player buses greet each other (m): farther off nobody sees it.
const NEAR_PLAYER: f64 = 250.0;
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

/// Whether two buses drive towards each other and are near enough to greet.
fn meet(a: (DVec3, DVec2), b: (DVec3, DVec2)) -> bool {
    let to = (b.0 - a.0).truncate();
    to.length() < SEEN && to.dot(a.1) > 0.0 && to.dot(b.1) < 0.0 && a.1.dot(b.1) < -0.5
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

    /// `buses` with their place and the way they face; the player's under 0, if any.
    fn step(&mut self, dt: f32, buses: &[(u64, DVec3, DVec2)]) {
        for f in &mut self.flashing {
            f.1 += dt;
        }
        self.flashing.retain(|f| f.1 < LIT[1].1);
        for (k, a) in buses.iter().enumerate() {
            for b in &buses[k + 1..] {
                let pair = (a.0.min(b.0), a.0.max(b.0));
                if !meet((a.1, a.2), (b.1, b.2)) || !self.met.insert(pair) {
                    continue;
                }
                // (not every driver does: two in three, the same ones each time)
                for id in [a.0, b.0] {
                    if id != 0 && (pair.0 ^ pair.1) % 3 != 0 {
                        self.flashing.push((id, -0.2 - (id % 5) as f32 * 0.1));
                    }
                }
            }
        }
        self.met.retain(|(a, b)| {
            let near = |id: &u64| buses.iter().any(|x| x.0 == *id);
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
        let mut buses = vec![(0, player.0, way(player.1))];
        for c in self.cars.iter().filter(|c| c.is_bus()) {
            let v = &c.vehicle;
            if (v.position - player.0).length_squared() < NEAR_PLAYER * NEAR_PLAYER {
                buses.push((c.id, v.position, way(v.heading)));
            }
        }
        self.greeting_flash.step(dt, &buses);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(id: u64, y: f64, heading: f64) -> (u64, DVec3, DVec2) {
        (id, DVec3::new(0.0, y, 0.0), way(heading))
    }

    #[test]
    fn a_bus_coming_the_other_way_flashes_twice_and_once_a_meeting() {
        let mut g = GreetingFlashes::default();
        let (me, other) = (at(0, 0.0, 0.0), at(5, 60.0, 180.0));
        let (mut lit, mut before) = (0, false);
        for _ in 0..150 {
            g.step(0.02, &[me, other]);
            let now = g.lit(5);
            lit += (now && !before) as i32;
            before = now;
        }
        assert_eq!(lit, 2);
        // gone and met again: greeted again
        g.step(0.02, &[me]);
        g.step(0.02, &[me, other]);
        assert_eq!(g.flashing.len(), 1);
    }

    #[test]
    fn a_bus_ahead_the_same_way_or_far_off_or_gone_by_does_not() {
        for other in [at(5, 60.0, 0.0), at(5, 90.0, 180.0), at(5, -20.0, 180.0)] {
            let mut g = GreetingFlashes::default();
            g.step(0.02, &[at(0, 0.0, 0.0), other]);
            assert!(g.flashing.is_empty());
        }
    }
}
