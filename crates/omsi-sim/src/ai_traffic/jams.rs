//! A jam that does not clear by itself: the vehicle that holds it gives up and leaves the map,
//! long before a car that only waits its turn would (`gives_up`), and the queue moves on.

use super::*;

/// Seconds the vehicle at the head of a jam stands before it gives up.
pub const HEAD_GIVES_UP: f32 = 60.0;
/// Seconds after which it goes though it is in the picture.
const GOES_IN_VIEW: f32 = 120.0;
/// m from everybody looking that it may go at.
const NOT_BESIDE: f64 = 80.0;

impl TrafficSim {
    /// The heads of the queues: a random car that stands for something that will not go away,
    /// with others behind it or waiting for its body. One that waits for a gap, a light or the
    /// car ahead is none. After `resolve_waits`.
    pub(super) fn break_jams(&mut self, dt: f32) {
        let mut heads = Vec::new();
        for (i, c) in self.cars.iter_mut().enumerate() {
            let blocked = matches!(c.why.0, "" | "parked" | "people" | "scenery");
            let circle = std::mem::take(&mut c.in_circle);
            // (only the time under such a reason counts: a queue that moves off at a green light
            // has stood for long too, and each of its cars has no reason to for a moment)
            if c.stopped == 0.0 && c.progress.1 == 0.0 {
                c.jam_time = 0.0;
            } else if (circle || blocked) && !c.light_hold {
                c.jam_time += dt;
            }
            let stood = c.stopped.max(c.progress.1);
            let bus_gave_up = c.is_bus() && c.gone && stood > GIVE_UP_STOOD_BUS;
            if bus_gave_up || blocked && c.jam_time >= HEAD_GIVES_UP {
                heads.push(i);
            }
        }
        for i in heads {
            let id = self.cars[i].id;
            let held_up = self.cars.iter().any(|c| {
                c.stopped > 5.0
                    && (c.lead_car == Some(id) || c.holds.contains(&(id, deadlock::Hold::Body)))
            });
            if !held_up {
                continue;
            }
            if self.may_give_up(i) {
                self.leaves_the_jam(i);
            } else if self.cars[i].is_bus() && self.cars[i].gone {
                self.cars[i].jam_head = true;
            }
        }
    }

    /// A circle of standing cars (`deadlock`) that lasts, though one of them may have been told
    /// to go again and again: the one that has stood longest leaves.
    pub(super) fn break_circle(&mut self, part: &[usize]) {
        for &k in part {
            self.cars[k].in_circle = true;
        }
        // (one a player has come up to cannot leave: another one goes in its place)
        let leaves = |c: &AiCar| c.jam_head && !self.is_beside(c.vehicle.position);
        if part.iter().any(|&k| leaves(&self.cars[k])) {
            return;
        }
        let members: Vec<(usize, f32, u64)> = (part.iter())
            .filter(|&&k| self.cars[k].jam_time >= HEAD_GIVES_UP && self.may_give_up(k))
            .map(|&k| (k, self.cars[k].stopped, self.cars[k].id))
            .collect();
        if let Some(k) = deadlock::longest_waiter(&members) {
            for &other in part {
                self.cars[other].jam_head = false;
            }
            self.leaves_the_jam(k);
        }
    }

    /// (a timetable bus has a rule of its own, `GIVE_UP_STOOD_BUS`)
    fn may_give_up(&self, i: usize) -> bool {
        let c = &self.cars[i];
        !(c.jam_head
            || c.is_bus()
            || c.is_rail()
            || c.light_hold
            || c.body.is_loose()
            || c.double_park.is_some()
            || c.police.is_some()
            || self.kept(i)
            || self.is_beside(c.vehicle.position))
    }

    fn is_beside(&self, p: DVec3) -> bool {
        self.nearest_eye(p).is_some_and(|d| d <= NOT_BESIDE)
    }

    fn leaves_the_jam(&mut self, i: usize) {
        let c = &mut self.cars[i];
        c.jam_head = true;
        if !std::mem::replace(&mut c.gone, true) {
            if let Some(s) = self.stats.as_mut() {
                s.window.gave_up += 1;
            }
        }
        log::info!(
            "t={:.1}: car {} holds up a jam at ({:.0}, {:.0}) ({}): taken off as soon as it can",
            self.time,
            c.id,
            c.vehicle.position.x,
            c.vehicle.position.y,
            c.why.0
        );
    }

    /// May car `i` (radius `r`), which holds up a jam, vanish now? Out of the picture, or in it
    /// once it has stood for long; never beside somebody.
    pub fn jam_head_goes(&self, i: usize, r: f64) -> bool {
        let c = &self.cars[i];
        let p = c.vehicle.position;
        let stood = c.stopped.max(c.progress.1);
        c.jam_head
            && !c.light_hold
            && stood >= HEAD_GIVES_UP
            && !self.is_beside(p)
            && (stood >= GOES_IN_VIEW || self.every_eye(|v| !v.frames(p, r)))
    }
}
