use super::*;

pub const FLASH_MAX: f32 = 1.5;
pub const WAVE_SECS: f32 = 6.0;
pub const WAVE_MAX_SPEED: f32 = 3.0;

impl TrafficSim {
    pub fn note_high_beam(&mut self, on: bool, dt: f32) {
        let slow = self.player.is_none_or(|p| p.4.abs() < WAVE_MAX_SPEED);
        self.player_waved = if slow {
            (self.player_waved - dt).max(0.0)
        } else {
            0.0
        };
        if on {
            self.player_beam_on += dt;
            return;
        }
        if slow && self.player_beam_on > 0.0 && self.player_beam_on <= FLASH_MAX {
            self.player_waved = WAVE_SECS;
        }
        self.player_beam_on = 0.0;
    }

    pub fn player_waving(&self) -> bool {
        self.player_waved > 0.0
    }

    /// The thanks of the cars the player let go (#3437): while the player waves, the cars
    /// near the bus and not yet in front of it are noted; one that pulls in front of the bus
    /// within `THANKS_WITHIN` s flashes its hazards one to three times, with chance
    /// `THANKS_CHANCE`. Called each frame after `note_high_beam`.
    pub fn note_thanks(&mut self, dt: f32) {
        let Some(player) = self.player else {
            // (no bus: the thanks end, and a car already flashing stops at once)
            for t in std::mem::take(&mut self.thanks.0) {
                if let Some(car) = self.cars.iter_mut().find(|c| c.id == t.id) {
                    car.state.thanks = 0.0;
                }
            }
            return;
        };
        let mut list = std::mem::take(&mut self.thanks.0);
        if self.player_waving() {
            for car in &self.cars {
                let near = (car.vehicle.position - player.0).truncate().length() < THANKS_NEAR;
                if near
                    && !car.is_bus()
                    && !self.in_front(car, &player)
                    && !list.iter().any(|t| t.id == car.id)
                {
                    list.push(Thank {
                        id: car.id,
                        age: 0.0,
                        left: None,
                    });
                }
            }
        }
        list.retain_mut(|t| {
            t.age += dt;
            let Some(i) = self.cars.iter().position(|c| c.id == t.id) else {
                return false;
            };
            match t.left {
                None if t.age > THANKS_WITHIN => false,
                None => {
                    if !self.in_front(&self.cars[i], &player) {
                        return true;
                    }
                    let roll = thanks_roll(t.id, self.time);
                    if roll >= THANKS_CHANCE {
                        return false;
                    }
                    let flashes = 1 + (roll / THANKS_CHANCE * 3.0).min(2.0) as u32;
                    t.left = Some(flashes as f32 * FLASH_SECS);
                    true
                }
                Some(left) => {
                    let left = left - dt;
                    self.cars[i].state.thanks = left.max(0.0);
                    t.left = Some(left);
                    left > 0.0
                }
            }
        });
        self.thanks.0 = list;
    }

    /// Whether `car` is in front of the player's bus, on its way and heading its way.
    fn in_front(&self, car: &AiCar, player: &PlayerBox) -> bool {
        let (centre, heading, half_len, _, _) = *player;
        let h = heading.to_radians();
        let fwd = DVec2::new(h.sin(), h.cos());
        let rel = (car.vehicle.position - centre).truncate();
        let along = rel.dot(fwd);
        let side = rel.perp_dot(fwd).abs();
        let dir = (car.state.way_point(&self.net, 3.0) - car.state.way_point(&self.net, 0.0))
            .truncate()
            .normalize_or_zero();
        along > half_len as f64 + 1.0
            && along < half_len as f64 + THANKS_NEAR
            && side < 2.5
            && dir.dot(fwd) > 0.85
    }
}

/// How near the bus (m) a car the player waves at is, to thank for it.
const THANKS_NEAR: f64 = 30.0;
/// How long after the wave (s) a car still thanks once in front of the bus.
const THANKS_WITHIN: f32 = 20.0;
/// The chance that a car let go thanks at all.
const THANKS_CHANCE: f32 = 0.6;
/// One flash of the hazards (s): on and off.
const FLASH_SECS: f32 = 0.8;

/// A car the player let go: since when, and the seconds of hazards it has left once it thanks.
#[derive(Clone, Copy, Debug)]
pub struct Thank {
    id: u64,
    age: f32,
    left: Option<f32>,
}

/// The cars that may thank the player (`TrafficSim::note_thanks`).
#[derive(Clone, Debug, Default)]
pub struct Thanks(Vec<Thank>);

/// A number in [0, 1) from the car and the time, the same for the same car at the same time.
fn thanks_roll(id: u64, time: f32) -> f32 {
    let mut h = (id.rotate_left(32) ^ time.to_bits() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^= h >> 31;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

#[cfg(test)]
mod tests {
    use super::super::scenario_tests::{Fixture, add_car, traffic};
    use super::*;

    fn beam(t: &mut TrafficSim, on: bool, secs: f32) {
        for _ in 0..(secs / 0.05).round() as usize {
            t.note_high_beam(on, 0.05);
        }
    }

    #[test]
    fn a_short_flash_waves_the_traffic_on_for_a_while() {
        let f = Fixture::new();
        let mut t = traffic(&f, Network::default());
        beam(&mut t, true, 0.4);
        assert!(!t.player_waving());
        beam(&mut t, false, 0.05);
        assert!(t.player_waving());
        beam(&mut t, false, WAVE_SECS - 0.5);
        assert!(t.player_waving());
        beam(&mut t, false, 1.0);
        assert!(!t.player_waving());
    }

    fn side_car_across(flash: bool, x0: f64, v: f32) -> Option<f32> {
        let f = Fixture::new();
        let mut t = traffic(&f, super::super::scenario_tests::side_road());
        let me = add_car(&mut t, &f, 3, 80.0, 0x99, Some(0.0));
        let mut x = x0;
        let mut time = 0.0f32;
        while time < 14.0 {
            let beam_on = flash && (time % 5.0) < 0.3;
            t.note_high_beam(beam_on, 0.05);
            x += v as f64 * 0.05;
            t.tick(0.05, Some((DVec3::new(x, 0.0, 0.0), 90.0, 6.0, 1.25, v)));
            time += 0.05;
            if t.cars
                .iter()
                .find(|c| c.id == me)
                .is_none_or(|c| c.state.lane == 5 || (c.state.lane == 4 && c.state.s > 15.0))
            {
                return Some(time);
            }
        }
        None
    }

    #[test]
    fn a_side_road_car_waiting_for_the_bus_goes_when_waved_on() {
        let waited = side_car_across(false, -20.0, 0.3);
        let waved = side_car_across(true, -20.0, 0.3);
        assert!(
            waited.is_none(),
            "the car waits for the creeping bus: {waited:?}"
        );
        assert!(waved.is_some(), "waved on, it goes");
    }

    #[test]
    fn a_moving_bus_waves_nobody_on() {
        let f = Fixture::new();
        let mut t = traffic(&f, Network::default());
        t.player = Some((DVec3::ZERO, 0.0, 6.0, 1.25, 10.0));
        beam(&mut t, true, 0.4);
        beam(&mut t, false, 0.05);
        assert!(!t.player_waving(), "at 36 km/h a flash is no invitation");
        t.player = Some((DVec3::ZERO, 0.0, 6.0, 1.25, 0.5));
        beam(&mut t, true, 0.4);
        beam(&mut t, false, 0.05);
        assert!(t.player_waving());
        t.player = Some((DVec3::ZERO, 0.0, 6.0, 1.25, 8.0));
        beam(&mut t, false, 0.05);
        assert!(!t.player_waving(), "driving off ends it");
    }

    #[test]
    fn the_high_beam_left_on_is_no_flash() {
        let f = Fixture::new();
        let mut t = traffic(&f, Network::default());
        beam(&mut t, true, 5.0);
        beam(&mut t, false, 0.05);
        assert!(!t.player_waving());
    }
}
