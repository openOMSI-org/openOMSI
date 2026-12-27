//! The bus or the tram comes: when those at the stop set off for it, and where to.

use super::pax_task::STANDS;
use super::*;

/// The speed (m/s) from which on people go to a tram or a train: nobody stirs before it rolls
/// this slowly, then each goes straight to the door nearest them (Omsi.exe 0x62baf9, for the
/// vehicles of `[type]` 2).
pub(super) const ON_RAILS_SLOW: f64 = 3.0;

/// The speed (m/s) from which on Omsi.exe sends people to the doors of a bus at the stop.
const COMES: f64 = 3.0;

/// How hard a bus is taken to brake to its stand (m/s²).
const BRAKES: f64 = 1.0;

/// Whether somebody waiting at `at` goes to the doors of `bn` now; `late`: they run for it.
/// Omsi.exe sends everybody from 3 m/s down: they met the front door up the road and followed
/// it back. Here somebody goes while the bus still rolls only when the nearest door will stand
/// the way it is now, so that no step is for nothing (#5418); the others once it stands.
pub(super) fn goes_to_doors(bn: &BusNow, at: DVec3, late: bool) -> bool {
    let speed = bn.speed.abs();
    if bn.cabin.rail && !late {
        return speed < ON_RAILS_SLOW;
    }
    speed < STANDS || speed < COMES && (late || door_stays_that_way(bn, at))
}

/// Whether the entry nearest to where the bus will stand lies, from `at`, the same way now as
/// it will then, and more than a step away.
fn door_stays_that_way(bn: &BusNow, at: DVec3) -> bool {
    let rolls = (bn.speed * bn.speed.abs() / (2.0 * BRAKES)) as f32;
    let way = |d: &Door, on: f32| {
        let place = Vec3::new(d.inside.x, d.inside.y + on, d.inside.z);
        (bn.world(place) - at).truncate()
    };
    let nearest = bn.cabin.entries.iter().min_by(|a, b| {
        let (a, b) = (way(a, rolls).length(), way(b, rolls).length());
        a.total_cmp(&b)
    });
    nearest.is_some_and(|d| {
        let (now, then) = (way(d, 0.0), way(d, rolls));
        then.length() > 2.0 && now.length() > 2.0 && now.normalize().dot(then.normalize()) > 0.8
    })
}

impl PeopleSim {
    /// `Task::ToBus` set up: the bus comes. Omsi.exe has everybody walk to the stop's gather
    /// point, a metre from its pole, however far from it they wait and the bus will stand:
    /// they walked away from the bus and came back to get in. Here they stay where they wait,
    /// up from the bench, until it stands; only somebody running for it, or not at the stop
    /// yet, goes to the gather point.
    pub(super) fn set_task_bus_comes(&mut self, i: usize) {
        let Some(p) = self.pax(i) else { return };
        let stop = p.stop.and_then(|s| self.stops.get(&s));
        let gather = stop.map(|s| s.gather);
        let waits_here = p.late.is_none()
            && stop.is_some_and(|s| {
                (p.pos - s.pos).truncate().length() < (s.length as f64).max(10.0) + 10.0
            });
        if !waits_here {
            if let (Some(s), Some(k)) = (p.stop, p.spot) {
                self.free_spot(s, k);
            }
        }
        let p = self.pax_mut(i).unwrap();
        let sat = p.pax_state == 2.0;
        p.target_bus = false;
        p.pax_state = 1.0;
        p.st = 1;
        if waits_here {
            // (their place stays theirs: they may have to wait on. 0.7 m short of the target)
            p.short = true;
            p.target = p.pos;
            if sat {
                p.target += DVec3::new(p.yaw.sin(), p.yaw.cos(), 0.0) * 1.4;
            } else {
                p.st = 2;
            }
        } else {
            p.spot = None;
            if let Some(g) = gather {
                p.target = g;
            }
        }
    }
}
