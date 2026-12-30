//! The waiting passengers a host hands our bus (client). A dedicated server that keeps them
//! in escrow (`pax-escrow-v1`) learns when each one is aboard (`PAXBOARD`), and gets back
//! those who never got on before the bus drove off (`PAXRETURN`): the same person waits at
//! the stop again, for the next bus. Both are said again every second until the host has
//! heard them (`PAXACK`). A host without escrow hands them over for good, as before.

use super::*;
use std::time::Duration;

/// How long a person granted with no stop known may stand outside before they go back.
const NO_STOP_WAIT: Duration = Duration::from_secs(60);
/// A grant is not given back this soon: the person may still be walking up to the door.
const BOARDING_GRACE: Duration = Duration::from_secs(2);
/// How often a report the host has not heard is sent again.
const RESEND: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct Claims {
    /// Granted in escrow, not aboard yet: their stop, and when the grant came.
    waiting: HashMap<u32, (Option<i64>, Instant)>,
    /// Aboard, and when the host was last told.
    boarded: HashMap<u32, Option<Instant>>,
    /// Given back, and when the host was last told.
    returned: HashMap<u32, Option<Instant>>,
}

impl Claims {
    fn knows(&self, id: u32) -> bool {
        self.waiting.contains_key(&id)
            || self.boarded.contains_key(&id)
            || self.returned.contains_key(&id)
    }
}

impl Mirror {
    /// The host's answers to our claims.
    pub(super) fn take_answers(&mut self, lan: &mut LanSession, h: &mut Humans) {
        for (ids, granted, escrow) in lan.take_grants_with_escrow() {
            for id in ids {
                if !granted {
                    self.denied += 1;
                    continue;
                }
                // (a GRANT the host sent again: they are ours already)
                if escrow
                    && (self.claims.knows(id) || h.people.iter().any(|p| p.id == id && !p.remote))
                {
                    continue;
                }
                if h.grant(id) {
                    self.granted += 1;
                    if escrow {
                        let stop =
                            h.people
                                .iter()
                                .find(|p| p.id == id)
                                .and_then(|p| match &p.state {
                                    omsi_sim::people::State::Pax(x) => x.stop,
                                    _ => None,
                                });
                        self.claims.waiting.insert(id, (stop, Instant::now()));
                    }
                    log::info!("LAN: the host hands waiting passenger {id} over to our bus");
                } else {
                    // the host has let them go (they are ours now, and the host says no more
                    // of them): a copy kept here would stand at the stop for good, one more
                    // after every stop; one it keeps in escrow goes back to it
                    h.mirror_remove(id);
                    if escrow {
                        self.claims.returned.insert(id, None);
                    }
                }
                self.people.remove(&id);
                self.drawn_people.remove(&id);
            }
        }
    }

    /// Tell the host who of those it keeps in escrow got on, and give back who did not.
    pub(super) fn settle_claims(
        &mut self,
        lan: &mut LanSession,
        h: &mut Humans,
        view: &mut SimView,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
    ) {
        let c = &mut self.claims;
        for id in lan.take_pax_acks() {
            c.returned.remove(&id);
            c.boarded.remove(&id);
        }
        let bus = h
            .last_buses
            .iter()
            .find(|b| b.id == omsi_sim::people::BusId::Player)
            .map(|b| (b.pos, b.fwd() * b.speed));
        let mut done = Vec::new();
        let mut back = Vec::new();
        for (&id, &(stop, since)) in &c.waiting {
            let Some(p) = h.people.iter().find(|p| p.id == id) else {
                // (gone with a bus that changed, never aboard)
                c.returned.insert(id, None);
                done.push(id);
                continue;
            };
            if matches!(
                p.place,
                omsi_sim::people::Place::Bus(omsi_sim::people::BusId::Player, _)
            ) {
                c.boarded.insert(id, None);
                done.push(id);
                continue;
            }
            if since.elapsed() < BOARDING_GRACE {
                continue;
            }
            let gone = match stop {
                Some(s) => left_boarding_stop(bus, h.stops.get(&s).map(|s| s.pos)),
                None => since.elapsed() > NO_STOP_WAIT,
            };
            if gone {
                back.push(id);
                done.push(id);
            }
        }
        for id in done {
            c.waiting.remove(&id);
        }
        if !back.is_empty() {
            for id in back {
                let Some(i) = h.people.iter().position(|p| p.id == id) else {
                    continue;
                };
                if matches!(h.people[i].place, omsi_sim::people::Place::Ground) {
                    h.release(i);
                    let p = h.people.swap_remove(i);
                    h.retire(&p);
                    c.returned.insert(id, None);
                }
            }
            crate::view_sync::apply_people(h, &mut view.people, world, renderer, scene);
        }
        let now = Instant::now();
        let returned: Vec<u32> = due(&mut c.returned, now);
        if !returned.is_empty() {
            lan.return_unboarded(&returned);
        }
        let boarded: Vec<u32> = due(&mut c.boarded, now);
        if !boarded.is_empty() {
            lan.confirm_boarded(&boarded);
        }
    }
}

/// The reports due to be sent (again) now; marked as sent.
fn due(pending: &mut HashMap<u32, Option<Instant>>, now: Instant) -> Vec<u32> {
    let ids: Vec<u32> = pending
        .iter()
        .filter(|(_, at)| at.is_none_or(|t| now.duration_since(t) >= RESEND))
        .map(|(id, _)| *id)
        .collect();
    for id in &ids {
        pending.insert(*id, Some(now));
    }
    ids
}

/// Has our bus (where, how it moves) left the stop a granted person waits at (or gone)? Far
/// from it, or a little way off and moving on, not still on its way there.
fn left_boarding_stop(bus: Option<(DVec3, DVec2)>, stop: Option<DVec3>) -> bool {
    match (bus, stop) {
        (Some((pos, vel)), Some(at)) => {
            let to = (at - pos).truncate();
            let d = to.length();
            d > 75.0 || (d > 25.0 && vel.length() > 2.0 && vel.dot(to) < 0.0)
        }
        (None, _) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bus_still_at_the_stop_keeps_its_granted_passengers() {
        let stop = DVec3::new(10.0, 0.0, 0.0);
        assert!(!left_boarding_stop(
            Some((DVec3::ZERO, DVec2::ZERO)),
            Some(stop)
        ));
        assert!(!left_boarding_stop(
            Some((DVec3::new(40.0, 0.0, 0.0), DVec2::X * 0.5)),
            Some(stop)
        ));
        assert!(left_boarding_stop(
            Some((DVec3::new(40.0, 0.0, 0.0), DVec2::X * 5.0)),
            Some(stop)
        ));
        assert!(left_boarding_stop(
            Some((DVec3::new(100.0, 0.0, 0.0), DVec2::ZERO)),
            Some(stop)
        ));
        assert!(left_boarding_stop(None, Some(stop)));
        // (on its way to the stop it keeps them)
        assert!(!left_boarding_stop(
            Some((DVec3::new(65.0, 0.0, 0.0), DVec2::X * -13.0)),
            Some(stop)
        ));
        assert!(!left_boarding_stop(Some((DVec3::ZERO, DVec2::ZERO)), None));
    }

    #[test]
    fn a_report_is_sent_again_only_after_a_second() {
        let now = Instant::now();
        let mut pending: HashMap<u32, Option<Instant>> = HashMap::new();
        pending.insert(7, None);
        assert_eq!(due(&mut pending, now), vec![7]);
        assert!(due(&mut pending, now + Duration::from_millis(500)).is_empty());
        assert_eq!(
            due(&mut pending, now + Duration::from_millis(1100)),
            vec![7]
        );
    }
}
