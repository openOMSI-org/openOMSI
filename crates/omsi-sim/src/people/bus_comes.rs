//! The bus or the tram comes: when those at the stop set off for it, and where to.

use super::pax_task::STANDS;
use super::*;

/// The speed (m/s) from which on people go to a tram or a train: nobody stirs before it rolls
/// this slowly, then each goes straight to the door nearest them (Omsi.exe 0x62baf9, for the
/// vehicles of `[type]` 2).
pub(super) const ON_RAILS_SLOW: f64 = 3.0;

/// Below which speed (m/s) somebody goes to the doors of `bn`; `late`: they run for it.
pub(super) fn slow_enough(bn: &BusNow, late: bool) -> f64 {
    if late {
        3.0
    } else if bn.cabin.rail {
        ON_RAILS_SLOW
    } else {
        STANDS
    }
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
