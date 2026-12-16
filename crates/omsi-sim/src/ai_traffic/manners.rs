//! Everyday habits of drivers that are no rule of the road and none of OMSI's either, but
//! that every driver shows:
//!
//! - slowing down to squeeze past something standing close beside its way (a bus at its
//!   stop, a car half in a parking space) instead of brushing past it at the limit;
//! - keeping further back behind a bus or a lorry, which hides the road ahead;
//! - flashing the hazards when it comes fast up to traffic standing on the road, to warn
//!   whoever follows it.

use super::TrafficSim;
use crate::traffic::LaneKind;
use glam::DVec2;

/// Beside something standing closer than this to its body (m, gap between the two), a car
/// slows down; the closer, the slower.
pub const SQUEEZE_ROOM: f32 = 0.8;
/// The speed (m/s) it passes at with no room at all (15 km/h), and with `SQUEEZE_ROOM`
/// (50 km/h): in between it goes up in proportion.
pub const SQUEEZE_SLOW: f32 = 15.0 / 3.6;
pub const SQUEEZE_FAST: f32 = 50.0 / 3.6;
/// How far ahead (m) it looks for such a thing, and how hard (m/s²) it slows for it.
const SQUEEZE_LOOK: f32 = 40.0;
const SQUEEZE_DECEL: f32 = 1.2;
/// Behind a vehicle at least this long (m: a bus, a lorry), the time gap is kept this much
/// longer.
pub const HEAVY_LEN: f32 = 8.0;
pub const HEAVY_HEADWAY: f32 = 1.3;
/// Braking (harder than `JAM_BRAKING`, m/s²) at this speed or more (m/s, ~58 km/h) for
/// traffic standing or crawling ahead (`JAM_CRAWL`), a driver puts the hazards on; they stay
/// on while it still rolls, and `JAM_WARN_AFTER` s after it stops.
pub const JAM_WARN_SPEED: f32 = 16.0;
const JAM_BRAKING: f32 = -0.8;
const JAM_CRAWL: f32 = 3.0;
const JAM_WARN_AFTER: f32 = 3.0;

impl TrafficSim {
    /// The speed car `i` keeps to this tick: an emergency vehicle's drive and the cars
    /// letting it by (`emergency_speed`), then the habits of this module.
    pub(super) fn speed_this_tick(
        &mut self,
        i: usize,
        way: &[(usize, f32)],
        ts: &super::tick::TickScene,
    ) {
        self.emergency_speed(i, way);
        if self.cars[i].is_rail() || self.net.lanes[self.cars[i].state.lane].kind == LaneKind::Air {
            return;
        }
        if let Some(squeeze) = self.squeeze_speed(i, ts) {
            let st = &mut self.cars[i].state;
            st.speed_cap = Some(st.speed_cap.map_or(squeeze, |c| c.min(squeeze)));
        }
        self.keep_back_from_heavy(i);
        self.warn_of_jam(i, ts.dt);
    }

    /// The speed car `i` may have now so as to pass what stands close beside its way ahead
    /// at `squeeze_cap` (a vehicle standing, a parked car, the player's bus standing), or
    /// None with nothing such.
    fn squeeze_speed(&self, i: usize, ts: &super::tick::TickScene) -> Option<f32> {
        let car = &self.cars[i];
        let st = &car.state;
        let h = car.vehicle.heading.to_radians();
        let (fwd, right) = (DVec2::new(h.sin(), h.cos()), DVec2::new(h.cos(), -h.sin()));
        let pos = car.vehicle.position.truncate();
        let z = car.vehicle.position.z;
        let hw = car.half_width;
        let mut best: Option<f32> = None;
        // (centre, its forward axis, half length, half width)
        let mut beside = |c: DVec2, its_fwd: DVec2, half_len: f32, half_w: f32| {
            // (alongside its way only: what stands at an angle is the lanes' business)
            if its_fwd.dot(fwd).abs() < 0.94 {
                return;
            }
            let rel = c - pos;
            let (along, side) = (rel.dot(fwd) as f32, rel.dot(right) as f32);
            let room = side.abs() - half_w - hw;
            let ahead = along - half_len - st.front;
            if !(0.0..SQUEEZE_ROOM).contains(&room)
                || along + half_len < -st.rear
                || ahead > SQUEEZE_LOOK
            {
                return;
            }
            let v = squeeze_cap(room);
            let now = (v * v + 2.0 * SQUEEZE_DECEL * ahead.max(0.0)).sqrt();
            best = Some(best.map_or(now, |b| b.min(now)));
        };
        for f in ts.feet.near(pos, (SQUEEZE_LOOK + 20.0) as f64) {
            if f.car == i || f.speed.abs() > 0.5 || (f.z - z).abs() > 3.0 {
                continue;
            }
            beside(f.center, f.fwd, f.half_len as f32, f.half_w as f32);
        }
        if let Some((c, heading, half_len, half_w, speed)) = ts.player {
            if speed.abs() < 0.5 && (c.z - z).abs() < 3.0 {
                let ph = heading.to_radians();
                beside(
                    c.truncate(),
                    DVec2::new(ph.sin(), ph.cos()),
                    half_len,
                    half_w,
                );
            }
        }
        // parked cars beside its own lane (lateral place from the lane's middle)
        for &(s, lat) in self.parked.get(&st.lane).map(Vec::as_slice).unwrap_or(&[]) {
            let room = (lat - st.lateral).abs() - 0.9 - hw;
            let ahead = s - 2.3 - st.s - st.front;
            if !(0.0..SQUEEZE_ROOM).contains(&room)
                || s + 2.3 < st.s - st.rear
                || ahead > SQUEEZE_LOOK
            {
                continue;
            }
            let v = squeeze_cap(room);
            let now = (v * v + 2.0 * SQUEEZE_DECEL * ahead.max(0.0)).sqrt();
            best = Some(best.map_or(now, |b| b.min(now)));
        }
        best
    }

    /// Behind a bus or a lorry, car `i` keeps `HEAVY_HEADWAY` times its own time gap.
    fn keep_back_from_heavy(&mut self, i: usize) {
        let heavy = self.cars[i].lead_info.is_some_and(|(id, _)| {
            self.cars
                .iter()
                .find(|c| c.id == id)
                .is_some_and(|c| c.state.front + c.state.rear >= HEAVY_LEN)
        });
        let car = &mut self.cars[i];
        let own = *car.headway_own.get_or_insert(car.state.headway);
        car.state.headway = if heavy { own * HEAVY_HEADWAY } else { own };
    }

    /// Car `i` flashes its hazards coming fast up to standing traffic (`JAM_WARN_SPEED`).
    fn warn_of_jam(&mut self, i: usize, dt: f32) {
        let car = &self.cars[i];
        let st = &car.state;
        let comes_up = car.jam_warn <= 0.0
            && st.speed >= JAM_WARN_SPEED
            && st.acc < JAM_BRAKING
            && car.lead_info.is_some_and(|(id, _)| {
                self.cars
                    .iter()
                    .find(|c| c.id == id)
                    .is_some_and(|c| c.state.speed < JAM_CRAWL)
            });
        let (rolling, parked) = (st.speed > 2.0, car.double_park.is_some());
        let car = &mut self.cars[i];
        if comes_up || (car.jam_warn > 0.0 && rolling) {
            car.jam_warn = JAM_WARN_AFTER;
        } else if car.jam_warn > 0.0 {
            car.jam_warn -= dt;
            if car.jam_warn <= 0.0 && !parked {
                car.state.hazards = false;
            }
        }
        if car.jam_warn > 0.0 {
            car.state.hazards = true;
        }
    }
}

/// The speed (m/s) to pass at with `room` (m) between the two bodies.
pub fn squeeze_cap(room: f32) -> f32 {
    let k = (room / SQUEEZE_ROOM).clamp(0.0, 1.0);
    SQUEEZE_SLOW + (SQUEEZE_FAST - SQUEEZE_SLOW) * k
}
