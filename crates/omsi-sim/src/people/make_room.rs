//! Waiting passengers step back from the kerb when the player honks at a stop (#3440): the
//! bus swinging out over the kerb has room. Not all at once: some step back at the first
//! honk, some only a little, some not until the next one, so honking again clears more.
//! After `AWAY_SECS` without a honk they walk back to their places.

use super::*;

/// Within this far of the bus's side (m), and along its length plus this, a waiting
/// passenger takes a honk as meant for them.
const NEAR_SIDE: f64 = 6.0;
const NEAR_ENDS: f64 = 6.0;
/// The farthest a passenger steps back (m), over all the honks.
const STEP_MAX: f64 = 2.0;
/// How long after the last honk they stay back (s).
const AWAY_SECS: f32 = 10.0;
/// Their pace stepping back and returning (m/s).
const PACE: f64 = 1.0;

/// A waiting passenger who stepped back: their place, the way back from the kerb, how far
/// they mean to stand from it, for how long yet, and the way they faced.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    home: DVec3,
    dir: DVec3,
    back: f64,
    away: f32,
    yaw: f64,
}

impl PeopleSim {
    /// The passengers' answer to the player's horn, called once each step with the player's
    /// bus (`gather_buses`); the step's time from the people's clock.
    pub(super) fn make_room(&mut self, bus: Option<&PlayerBusView>) {
        let dt = (self.time - self.room_clock).clamp(0.0, 1.0) as f32;
        self.room_clock = self.time;
        if let Some(b) = bus {
            // each bus keeps its own count: a change of bus, to a fresh one or back to one
            // honked in before, is no honk; only a press on the bus being driven is
            let (id, n) = b.honks;
            if n > self.honks_seen.insert(id, n).unwrap_or(0) {
                self.honked_at(b);
            }
        }
        if self.rooms == 0 {
            return;
        }
        let mut rooms = 0;
        for i in 0..self.people.len() {
            let Some(p) = self.pax_mut(i) else { continue };
            let Some(mut r) = p.kerb_room else { continue };
            if p.task != Task::WaitingForBus || p.st != 0 || p.pax_state == 2.0 {
                p.kerb_room = None;
                continue;
            }
            r.away -= dt;
            let target = if r.away > 0.0 {
                r.home + r.dir * r.back
            } else {
                r.home
            };
            let to = (target - p.pos).truncate();
            let step = PACE * dt as f64;
            if to.length() <= step {
                p.pos = DVec3::new(target.x, target.y, p.pos.z);
                p.yaw = r.yaw;
                p.pax_state = 0.0;
                if r.away <= 0.0 {
                    p.kerb_room = None;
                    continue;
                }
            } else {
                p.pos += (to.normalize() * step).extend(0.0);
                p.yaw = yaw_of(to);
                p.pax_state = 1.0;
            }
            p.kerb_room = Some(r);
            rooms += 1;
        }
        self.rooms = rooms;
    }

    /// The player honked: the waiting passengers beside the bus decide how far to step back.
    fn honked_at(&mut self, b: &PlayerBusView) {
        let h = b.heading.to_radians();
        let fwd = DVec3::new(h.sin(), h.cos(), 0.0);
        let right = DVec3::new(h.cos(), -h.sin(), 0.0);
        let half_len = b.bounding_box.map_or(6.0, |x| (x[1].abs() * 0.5) as f64);
        let (mut near, mut back_now) = (0, 0);
        for i in 0..self.people.len() {
            let Some(p) = self.pax(i) else { continue };
            if p.task != Task::WaitingForBus || p.st != 0 || p.pax_state == 2.0 {
                continue;
            }
            let home = p.kerb_room.map_or(p.pos, |r| r.home);
            let rel = home - b.position;
            let side = rel.dot(right);
            if side.abs() > NEAR_SIDE || rel.dot(fwd).abs() > half_len + NEAR_ENDS {
                continue;
            }
            near += 1;
            // a quarter not yet, a third a little, the rest a good step
            let roll = room_roll(i, b.honks.1);
            let step = if roll < 0.25 {
                0.0
            } else if roll < 0.6 {
                0.5
            } else {
                1.0 + roll
            };
            let (yaw, back) = p.kerb_room.map_or((p.yaw, 0.0), |r| (r.yaw, r.back));
            if step == 0.0 && back == 0.0 {
                continue;
            }
            let room = Room {
                home,
                dir: right * side.signum(),
                back: (back + step).min(STEP_MAX),
                away: AWAY_SECS,
                yaw,
            };
            self.pax_mut(i).unwrap().kerb_room = Some(room);
            self.rooms += 1;
            back_now += 1;
        }
        log::info!(
            "people: horn {} - {near} waiting beside the bus, {back_now} stepping back",
            b.honks.1
        );
    }
}

/// A number in [0, 1) for passenger `i` and the bus's `honks`-th honk.
fn room_roll(i: usize, honks: u32) -> f64 {
    let mut h = ((i as u64) << 32 | honks as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^= h >> 29;
    (h >> 11) as f64 / (1u64 << 53) as f64
}
