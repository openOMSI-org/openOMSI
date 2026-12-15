//! Waiting passengers step back from the kerb when a bus beside them honks at a stop (#3440):
//! the bus swinging out over the kerb has room. Not all at once: some step back at the first
//! honk, some only a little, some not until the next one, so honking again clears more.
//! After `AWAY_SECS` without a honk they walk back to their places. The honks are the
//! player's and the LAN players' (`horn_events`); only where there is pavement to stand on,
//! on the level and with nothing in the way, does anybody step back.

use super::*;
use crate::horn_events::{HornEvents, HornPress};

/// Within this far of the bus's side (m), and of its ends, a waiting passenger takes a honk
/// as meant for them.
const NEAR_SIDE: f64 = 6.0;
const NEAR_ENDS: f64 = 6.0;
/// The farthest a passenger steps back (m), over all the honks.
const STEP_MAX: f64 = 2.0;
/// How long after the last honk they stay back (s).
const AWAY_SECS: f32 = 10.0;
/// Their pace stepping back and returning (m/s).
const PACE: f64 = 1.0;
/// The most the ground may rise or fall where they step to (m): a platform's edge, a kerb
/// down to the road or a flight of steps behind them is no place to step back to.
const LEVEL: f64 = 0.2;
/// Checked this far apart along the way back (m).
const PROBE: f64 = 0.25;

/// A waiting passenger who stepped back: their place, the way back from the kerb, how far
/// they mean to stand from it, for how long yet, the way they faced, and how far they
/// walked this step (for their walk, see `pax_move`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    home: DVec3,
    dir: DVec3,
    back: f64,
    away: f32,
    yaw: f64,
    walked: f32,
}

impl Room {
    /// Metres walked this step.
    pub fn walked(&self) -> f32 {
        self.walked
    }
}

impl PeopleSim {
    /// The passengers' answer to the horns heard since the last step (`horns`: the stream of
    /// the buses people drive), called once each step (`gather_buses`); the step's time from
    /// the people's clock. A LAN client's people are the host's, who answers.
    pub(super) fn make_room(&mut self, world: &dyn World, horns: Option<&HornEvents>) {
        let dt = (self.time - self.room_clock).clamp(0.0, 1.0) as f32;
        self.room_clock = self.time;
        if self.mirror {
            return;
        }
        if let Some(h) = horns {
            // (what was honked before these people were here is not for them)
            let after = self.horn_heard.unwrap_or(h.last());
            self.horn_heard = Some(h.last());
            let presses: Vec<(u64, HornPress)> = h.since(after).map(|(n, p)| (n, *p)).collect();
            for (n, press) in presses {
                self.honked_at(world, &press, n);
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
                r.walked = to.length() as f32;
                p.pos = DVec3::new(target.x, target.y, p.pos.z);
                p.yaw = r.yaw;
                (p.pax_state, p.speed) = (0.0, 0.0);
                if r.away <= 0.0 {
                    p.kerb_room = None;
                    continue;
                }
            } else {
                r.walked = step as f32;
                p.pos += (to.normalize() * step).extend(0.0);
                p.yaw = yaw_of(to);
                (p.pax_state, p.speed) = (1.0, PACE as f32);
            }
            p.kerb_room = Some(r);
            rooms += 1;
        }
        self.rooms = rooms;
    }

    /// A bus honked (its `n`-th press): the waiting passengers beside it decide how far to
    /// step back, as far as there is room behind them.
    fn honked_at(&mut self, world: &dyn World, b: &HornPress, n: u64) {
        let h = b.heading.to_radians();
        let fwd = DVec3::new(h.sin(), h.cos(), 0.0);
        let right = DVec3::new(h.cos(), -h.sin(), 0.0);
        let (half_len, half_w) = b.half();
        let centre = b.centre();
        let (mut near, mut back_now, mut no_room) = (0, 0, 0);
        for i in 0..self.people.len() {
            let Some(p) = self.pax(i) else { continue };
            if p.task != Task::WaitingForBus || p.st != 0 || p.pax_state == 2.0 {
                continue;
            }
            let home = p.kerb_room.map_or(p.pos, |r| r.home);
            let rel = home - centre;
            let side = rel.dot(right);
            // (from the bus's side and its ends, not from its middle)
            if side.abs() - half_w > NEAR_SIDE || rel.dot(fwd).abs() - half_len > NEAR_ENDS {
                continue;
            }
            near += 1;
            // a quarter not yet, a third a little, the rest a good step
            let roll = room_roll(i, n);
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
            let dir = right * side.signum();
            let back = room_behind(world, home, dir, (back + step).min(STEP_MAX));
            if back <= 0.0 {
                no_room += 1;
                continue;
            }
            let room = Room {
                home,
                dir,
                back,
                away: AWAY_SECS,
                yaw,
                walked: 0.0,
            };
            self.pax_mut(i).unwrap().kerb_room = Some(room);
            self.rooms += 1;
            back_now += 1;
        }
        log::info!(
            "people: horn {n} - {near} waiting beside the bus, {back_now} stepping back, {no_room} with no room behind"
        );
    }
}

/// How far (up to `want` m) somebody standing at `home` can step back along `dir`: on
/// pavement (`walk_height_near`) within `LEVEL` of where they stand, and with nothing of
/// the scenery (a wall, a fence, a shelter's side) in the way. 0: no room at all.
fn room_behind(world: &dyn World, home: DVec3, dir: DVec3, want: f64) -> f64 {
    let level = |at: DVec3| {
        world
            .walk_height_near(at.x, at.y, home.z)
            .is_some_and(|g| (g - home.z).abs() <= LEVEL)
    };
    let waist = DVec3::Z * 0.5;
    let mut ok = 0.0;
    let mut d = PROBE.min(want);
    while d <= want + 1e-9 {
        let at = home + dir * d;
        if !level(at)
            || world
                .collision()
                .ray_blocked(home + waist, at + waist, 0.0, 0.3)
        {
            break;
        }
        ok = d;
        d += PROBE;
    }
    ok
}

/// A number in [0, 1) for passenger `i` and the `n`-th honk.
fn room_roll(i: usize, n: u64) -> f64 {
    let mut h = ((i as u64) << 32 | (n & 0xFFFF_FFFF)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^= h >> 29;
    (h >> 11) as f64 / (1u64 << 53) as f64
}
