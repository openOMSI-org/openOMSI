//! The eco driving meter (setting `eco_meter`): a card at the bottom of the screen with the
//! drive's eco score (0 - 100), the engine's speed on a bar with its eco band, its amber and
//! its red zone, and lamps for what moves the score: coasting (good), and a hard start, a
//! hard pull, the red zone, hard braking and a long idle (each counted).
//!
//! The score starts at 100 and is worked out afresh from the drive so far: each event costs
//! points, weighed down by the square root of the distance driven (one hard start in the
//! first kilometre costs more than one in the twentieth), and so does too little coasting -
//! rolling on with neither pedal is how a bus saves fuel, and a quarter of the time on the
//! move is its share here.
//!
//! An electric bus has no engine speed to read: its bar shows the pedal instead, and it has
//! no red zone.

/// rpm: the top of the eco band, the red zone and the bar's end (a city bus's diesel or gas
/// engine pulls best between 1000 and 1800).
pub(crate) const ECO_TOP: f32 = 1800.0;
pub(crate) const RED: f32 = 2200.0;
pub(crate) const BAR_MAX: f32 = 2800.0;

/// m/s²: a pull harder than this is a hard one; under `START_KMH` it is a hard start.
const HARD_PULL: f32 = 1.6;
const START_KMH: f32 = 25.0;
/// m/s² of braking that wastes what the bus had gathered.
const HARD_BRAKE: f32 = 2.8;
/// Seconds standing with the engine on before the idling counts (a stop's boarding is no
/// idle), and how often it counts again after.
const IDLE_AFTER: f32 = 120.0;
const IDLE_EVERY: f32 = 60.0;
/// Seconds in the red zone before it counts as one time.
const RED_AFTER: f32 = 1.0;
/// Seconds an event's lamp stays lit.
const LIT: f32 = 2.5;
/// The share of the time on the move spent coasting that costs nothing.
const COAST_TARGET: f32 = 0.25;

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct Counts {
    pub hard_starts: u32,
    pub hard_pulls: u32,
    pub red_zone: u32,
    pub hard_brakes: u32,
    pub idles: u32,
}

#[derive(Debug, Default)]
pub(crate) struct Eco {
    last_speed: Option<f32>,
    acc: f32,
    pub counts: Counts,
    metres: f64,
    moving_s: f32,
    coast_s: f32,
    idle_s: f32,
    red_s: f32,
    in_pull: bool,
    in_brake: bool,
    /// Seconds each lamp has yet to stay lit: start, pull, red, brake, idle.
    lit: [f32; 5],
    coasting: bool,
    bar: f32,
    electric: bool,
}

/// One frame of the bus as the meter reads it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Reading {
    pub dt: f32,
    /// m/s along its way.
    pub speed: f32,
    pub rpm: Option<f32>,
    pub throttle: f32,
    pub brake: f32,
    pub engine_on: bool,
}

/// What the HUD draws.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct EcoView {
    pub score: u32,
    /// 0..1 along the bar.
    pub bar: f32,
    /// Where the eco band ends and the red zone starts on the bar (0..1; none: an electric
    /// bus, the pedal on the bar).
    pub zones: Option<(f32, f32)>,
    pub coasting: bool,
    /// Lit lamps: start, pull, red, brake, idle.
    pub lit: [bool; 5],
    pub counts: Counts,
}

impl Eco {
    pub(crate) fn step(&mut self, r: Reading) {
        let dt = r.dt;
        if !(dt > 0.0) || !r.speed.is_finite() {
            return;
        }
        for l in &mut self.lit {
            *l = (*l - dt).max(0.0);
        }
        let kmh = r.speed.abs() * 3.6;
        if let Some(v0) = self.last_speed {
            let a = (r.speed.abs() - v0.abs()) / dt;
            let k = (dt / 0.3).min(1.0);
            self.acc += (a.clamp(-15.0, 15.0) - self.acc) * k;
        }
        self.last_speed = Some(r.speed);
        self.metres += (r.speed.abs() * dt) as f64;
        // a hard pull (a hard start below START_KMH), counted once until it eases
        let pulling = self.acc > HARD_PULL && r.throttle > 0.3;
        if pulling && !self.in_pull {
            if kmh < START_KMH {
                self.counts.hard_starts += 1;
                self.lit[0] = LIT;
            } else {
                self.counts.hard_pulls += 1;
                self.lit[1] = LIT;
            }
        }
        self.in_pull = pulling || (self.in_pull && self.acc > HARD_PULL * 0.6);
        let braking = self.acc < -HARD_BRAKE;
        if braking && !self.in_brake {
            self.counts.hard_brakes += 1;
            self.lit[3] = LIT;
        }
        self.in_brake = braking || (self.in_brake && self.acc < -HARD_BRAKE * 0.6);
        // the engine's speed: the red zone, counted after a moment in it
        self.electric = r.rpm.is_none_or(|n| n < 100.0);
        if let Some(n) = r.rpm.filter(|_| !self.electric) {
            self.bar = (n / BAR_MAX).clamp(0.0, 1.0);
            if n > RED {
                let before = self.red_s;
                self.red_s += dt;
                if before < RED_AFTER && self.red_s >= RED_AFTER {
                    self.counts.red_zone += 1;
                }
                self.lit[2] = self.lit[2].max(0.3);
                if self.red_s >= RED_AFTER {
                    self.lit[2] = LIT;
                }
            } else {
                self.red_s = 0.0;
            }
        } else {
            self.bar = r.throttle.clamp(0.0, 1.0);
            self.red_s = 0.0;
        }
        // on the move: coasting is neither pedal
        if kmh > 10.0 {
            self.moving_s += dt;
            self.coasting = r.throttle < 0.03 && r.brake < 0.03;
            if self.coasting {
                self.coast_s += dt;
            }
            self.idle_s = 0.0;
        } else {
            self.coasting = false;
            // standing with the engine on
            if kmh < 1.0 && r.engine_on && !self.electric {
                let before = self.idle_s;
                self.idle_s += dt;
                let n = |s: f32| {
                    if s < IDLE_AFTER {
                        0
                    } else {
                        1 + ((s - IDLE_AFTER) / IDLE_EVERY) as u32
                    }
                };
                if n(self.idle_s) > n(before) {
                    self.counts.idles += 1;
                    self.lit[4] = LIT;
                }
                if self.idle_s >= IDLE_AFTER {
                    self.lit[4] = self.lit[4].max(0.3);
                }
            } else {
                self.idle_s = 0.0;
            }
        }
    }

    pub(crate) fn score(&self) -> u32 {
        let c = self.counts;
        let points = c.hard_starts as f32 * 6.0
            + c.hard_pulls as f32 * 4.0
            + c.red_zone as f32 * 4.0
            + c.hard_brakes as f32 * 5.0
            + c.idles as f32 * 3.0;
        let km = (self.metres / 1000.0) as f32;
        let mut s = 100.0 - points / km.max(1.0).sqrt();
        // (too little coasting, once there is a minute on the move to judge)
        if self.moving_s > 60.0 {
            let share = self.coast_s / self.moving_s;
            s -= ((COAST_TARGET - share).max(0.0) / COAST_TARGET) * 15.0;
        }
        s.clamp(0.0, 100.0).round() as u32
    }

    pub(crate) fn view(&self) -> EcoView {
        EcoView {
            score: self.score(),
            bar: self.bar,
            zones: (!self.electric).then_some((ECO_TOP / BAR_MAX, RED / BAR_MAX)),
            coasting: self.coasting,
            lit: self.lit.map(|t| t > 0.0),
            counts: self.counts,
        }
    }
}

/// The score's colour: green from 80, amber from 50, red under.
pub(crate) fn score_color(score: u32) -> [u8; 4] {
    if score >= 80 {
        [52, 199, 89, 255]
    } else if score >= 50 {
        [255, 179, 64, 255]
    } else {
        [255, 69, 58, 255]
    }
}

impl crate::App {
    /// The meter's step (once a frame).
    pub(crate) fn frame_eco(&mut self, dt: f32) {
        if !self.settings.eco_meter {
            return;
        }
        let Some(p) = self.player.as_ref() else {
            return;
        };
        let v = &p.vehicle;
        let pedal = |names: [&str; 2]| names.iter().find_map(|n| v.var(n)).unwrap_or(0.0);
        self.session.eco.step(Reading {
            dt,
            speed: v.physics.velocity_kmh() / 3.6,
            rpm: omsi_sim::startup::engine_rpm(v),
            throttle: pedal(["Throttle", "throttle_pedal"]),
            brake: pedal(["Brake", "brake_pedal"]),
            engine_on: omsi_sim::startup::engine_running(v),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drive(e: &mut Eco, secs: f32, f: impl Fn(f32) -> (f32, Option<f32>, f32, f32)) {
        let dt = 1.0 / 60.0;
        for i in 0..(secs / dt) as usize {
            let t = i as f32 * dt;
            let (speed, rpm, throttle, brake) = f(t);
            e.step(Reading {
                dt,
                speed,
                rpm,
                throttle,
                brake,
                engine_on: true,
            });
        }
    }

    #[test]
    fn a_gentle_drive_with_coasting_keeps_a_hundred() {
        let mut e = Eco::default();
        // 0.8 m/s² to 12 m/s, then half the time coasting
        drive(&mut e, 15.0, |t| {
            ((0.8 * t).min(12.0), Some(1400.0), 0.4, 0.0)
        });
        drive(&mut e, 120.0, |t| {
            (
                12.0,
                Some(1200.0),
                if (t as u32) % 2 == 0 { 0.0 } else { 0.3 },
                0.0,
            )
        });
        assert_eq!(e.counts, Counts::default());
        assert_eq!(e.score(), 100);
        assert_eq!(score_color(e.score()), [52, 199, 89, 255]);
    }

    #[test]
    fn a_hard_start_and_the_red_zone_are_counted_once_each() {
        let mut e = Eco::default();
        // 2.5 m/s² off the line at full throttle, revving to 2500 for a second and a half
        drive(&mut e, 2.0, |t| {
            (
                2.5 * t,
                Some(if t > 0.5 { 2500.0 } else { 900.0 }),
                1.0,
                0.0,
            )
        });
        assert_eq!(e.counts.hard_starts, 1);
        assert_eq!(e.counts.red_zone, 1);
        assert_eq!(e.counts.hard_pulls, 0);
        let v = e.view();
        assert!(v.lit[0] && v.lit[2]);
        assert!(v.score < 100);
    }

    #[test]
    fn hard_braking_and_a_long_idle_cost_points() {
        let mut e = Eco::default();
        drive(&mut e, 4.0, |t| {
            ((15.0 - 4.0 * t).max(0.0), Some(800.0), 0.0, 1.0)
        });
        assert_eq!(e.counts.hard_brakes, 1);
        drive(&mut e, 200.0, |_| (0.0, Some(650.0), 0.0, 0.0));
        // 120 s, then once more at 180 s
        assert_eq!(e.counts.idles, 2);
        assert!(e.score() <= 100 - 5 - 6);
    }

    #[test]
    fn never_coasting_costs_up_to_fifteen() {
        let mut e = Eco::default();
        drive(&mut e, 5.0, |t| {
            ((0.5 * t).min(12.0), Some(1300.0), 0.2, 0.0)
        });
        drive(&mut e, 120.0, |_| (12.0, Some(1300.0), 0.2, 0.0));
        assert_eq!(e.counts, Counts::default());
        assert_eq!(e.score(), 85);
    }

    #[test]
    fn an_electric_bus_shows_its_pedal_and_has_no_red_zone() {
        let mut e = Eco::default();
        drive(&mut e, 2.0, |_| (5.0, None, 0.6, 0.0));
        let v = e.view();
        assert_eq!(v.zones, None);
        assert!((v.bar - 0.6).abs() < 1e-6);
        assert_eq!(e.counts.red_zone, 0);
    }
}
