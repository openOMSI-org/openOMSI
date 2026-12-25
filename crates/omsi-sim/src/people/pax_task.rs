//! Passengers' tasks (sub_62e42c): setting one up and what each task does every frame.

use super::boarding_order::Turn;
use super::pax_stops::{away_from_side, away_point, entry_on_platform, scan_roll};
use super::*;

const SHORT_RIDE_KM: f32 = 3.0;

/// The speed (m/s) below which a bus at the stop stands: a timetable bus waits for the
/// people walking up from then on too (`pax_frame`).
const STANDS: f64 = 0.5;

pub(super) fn short_ride(dest: Option<&str>, ride_km: f32) -> bool {
    dest.is_none() && ride_km > 0.0 && ride_km < SHORT_RIDE_KM
}

// A direct connection must have loaded walking ground all the way, not just a clear ray
// above a fence. Keep unsupported stairs/gaps out until actual pavement routing is added.
fn connection_walkable(
    from: DVec3,
    to: DVec3,
    height: impl Fn(f64, f64, f64) -> Option<f64>,
) -> bool {
    if !from.is_finite() || !to.is_finite() || (to - from).length_squared() > 80.0 * 80.0 {
        return false;
    }
    let steps = ((to - from).truncate().length() / 2.0)
        .ceil()
        .clamp(1.0, 40.0) as usize;
    let mut z = from.z;
    for step in 1..=steps {
        let point = from.lerp(to, step as f64 / steps as f64);
        let Some(next) = height(point.x, point.y, z) else {
            return false;
        };
        if !next.is_finite() || (next - z).abs() > 0.6 || (next - point.z).abs() > 1.0 {
            return false;
        }
        z = next;
    }
    (z - to.z).abs() <= 0.6
}

impl PeopleSim {
    /// sub_62e42c: a new task and what it starts with.
    pub fn set_task(
        &mut self,
        i: usize,
        t: Task,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
        world: &dyn World,
    ) {
        if self.pax(i).is_none_or(|p| p.task == t) {
            return;
        }
        if debug_pax() {
            log::info!(
                "t={:.1} pax {} {} -> {}",
                self.time,
                self.people[i].label(),
                self.pax(i).unwrap().task.name(),
                t.name()
            );
        }
        let seatheight = self.people[i].ty.def.seat_height;
        self.pax_mut(i).unwrap().task = t;
        match t {
            Task::WaitingForBus => {
                let (stop, spot) = {
                    let p = self.pax(i).unwrap();
                    (p.stop, p.spot)
                };
                let sp = stop
                    .zip(spot)
                    .and_then(|(s, k)| self.stops.get(&s).and_then(|s| s.spots.get(k)).cloned());
                let stop_z = stop
                    .and_then(|s| self.stops.get(&s))
                    .map_or(0.0, |s| s.pos.z);
                let stands = self.people[i].carry.stands();
                let p = self.pax_mut(i).unwrap();
                p.st = 0;
                match sp {
                    // (no standing place was free: by the bench, in their chair or at their pram)
                    Some(sp) if sp.height != 0.0 && stands => {
                        p.pos =
                            DVec3::new(sp.pos.x, sp.pos.y, super::pax::place_floor(&sp, stop_z));
                        p.yaw = sp.face.to_radians();
                        p.pax_state = 0.0;
                    }
                    Some(sp) if sp.height != 0.0 => {
                        p.seat_h = sp.height;
                        p.pos = sp.pos - DVec3::Z * seatheight as f64;
                        p.yaw = sp.face.to_radians();
                        p.pax_state = 2.0;
                    }
                    Some(sp) => {
                        p.pos = sp.pos;
                        p.yaw = sp.face.to_radians();
                        p.pax_state = 0.0;
                    }
                    None => p.pax_state = 0.0,
                }
            }
            Task::ToBus => self.set_task_bus_comes(i),
            Task::WalkingToBus => {
                let (stop, spot) = {
                    let p = self.pax(i).unwrap();
                    (p.stop, p.spot)
                };
                if let (Some(s), Some(k)) = (stop, spot) {
                    self.free_spot(s, k);
                }
                self.pax_mut(i).unwrap().spot = None;
                self.choose_entry(i, buses, bus_ix);
                self.access_start_boarding(i, buses, bus_ix);
                let p = self.pax_mut(i).unwrap();
                p.target_bus = true;
                p.st = 1;
                p.pax_state = 1.0;
            }
            Task::InBusToPlace => {
                let bus = self.pax(i).unwrap().bus;
                let Some(bn) = bus.and_then(|b| bus_ix.get(&b).map(|k| &buses[*k])) else {
                    return;
                };
                let km = self.odometer.get(&bn.id).copied().unwrap_or(0.0);
                let detailed = bn.id == BusId::Player;
                let all = bn.cabin.all_points();
                // The riders of any bus walk in to their places along its paths, the way those
                // of the player's do (Omsi.exe has them at their places at once, which looks
                // like a jump in the saloon of a bus passing at a stop): to the place reserved,
                // when the bus has paths to it. Without them, or without a place, at once.
                let place_pt = self
                    .pax(i)
                    .unwrap()
                    .seat
                    .and_then(|k| bn.cabin.seats.get(k))
                    .and_then(|s| bn.cabin.omsi_nearest(s.pos, &all, false, true, None, None));
                let entry_door = self.pax(i).unwrap().door;
                let wheelchair = self.wheelchair(i);
                let p = self.pax_mut(i).unwrap();
                p.pax_state = 1.0;
                p.km_start = km;
                p.boarded_km = Some(km);
                p.door = None;
                if wheelchair {
                    p.access_phase = AccessPhase::CrossingBoard;
                    p.access_since = None;
                    p.access_door = entry_door;
                    if p.access_door_point.is_none() {
                        p.access_door_point = bn.cabin.accessible_door_point(p.seat);
                    }
                }
                // into the bus's frame
                let local = bn.to_local(p.pos);
                p.yaw = wrap(p.yaw - bn.heading_at(local).to_radians());
                p.pos = local.as_dvec3();
                p.inside = Some(bn.id);
                p.target_bus = true;
                p.pt = bn.cabin.omsi_nearest(local, &all, false, false, None, None);
                p.st = 5;
                if debug_pax() && !detailed {
                    log::info!(
                        "pax boards bus {:?}: place {:?} (path point {:?}), doorway point {:?}, {} path points",
                        bn.id,
                        p.seat,
                        place_pt,
                        p.pt,
                        all.len()
                    );
                }
                if !detailed && (place_pt.is_none() || p.pt.is_none()) {
                    // no way to the place: at it at once (sub_62a358 + task 7)
                    self.set_task(i, Task::SittingInBus, buses, bus_ix, world);
                    return;
                }
                if !detailed {
                    // (the tickets are the player's affair: the others of the town have theirs)
                    p.ticket = TICKET_NONE;
                }
                let ticket = p.ticket;
                // on the bay's path the ticket counts as dealt with: no validator
                // or cash desk across the saloon for a wheelchair
                let on_path = wheelchair && self.fill_access_path(i, bn, false);
                if wheelchair {
                    self.way_in(i, bn);
                }
                if on_path {
                    self.pax_mut(i).unwrap().ticket = TICKET_NONE;
                } else {
                    let p = self.pax_mut(i).unwrap();
                    match ticket {
                        TICKET_STAMP => {
                            p.stamper = bn.cabin.nearest_stamper(local);
                            p.pt_target = p.stamper.and_then(|k| bn.cabin.stampers[k].0);
                        }
                        TICKET_BUY => {
                            p.pt_target = bn.cabin.in_group(
                                vec![bn.cabin.sale.and_then(|s| s.0)],
                                bn.cabin.group_at(p.pt),
                            )[0]
                        }
                        _ => self.route_to_place(i, bn),
                    }
                    let p = self.pax_mut(i).unwrap();
                    if p.pt_target.is_none() {
                        // (no path point at the device: straight on to the place)
                        p.ticket = TICKET_NONE;
                        self.route_to_place(i, bn);
                    }
                }
            }
            Task::InBusToExit => self.set_task_to_exit(i, buses, bus_ix),
            Task::WalkingToBusstop => {
                if self.wheelchair(i) {
                    access_reset(self.pax_mut(i).unwrap());
                }
                let r = self.rand_f() as f32;
                let stop = self.pax(i).unwrap().stop;
                {
                    let p = self.pax_mut(i).unwrap();
                    p.short = false;
                    p.door = None;
                    p.ride_km = r * 19.0 + 1.0;
                }
                // a free waiting place (sub_61fed0)
                let stand = self.people[i].carry.stands();
                if stand {
                    self.stand_up_from_bench(i);
                }
                let spot = match (stop, self.pax(i).unwrap().spot) {
                    (_, Some(k)) => Some(k),
                    (Some(s), None) => self.take_spot(s, stand),
                    _ => None,
                };
                let sp = stop
                    .zip(spot)
                    .and_then(|(s, k)| self.stops.get(&s).and_then(|s| s.spots.get(k)).cloned());
                let stop_pos = stop.and_then(|s| self.stops.get(&s)).map(|s| s.pos);
                // (no place free: at the stop's point - spread along the kerb by who they
                // are, or everybody without a place stood in one another there)
                let along = ((self.people[i].id % 7) as f64 - 3.0) * 0.7;
                let fwd = stop
                    .and_then(|s| self.stops.get(&s))
                    .map(|s| {
                        let h = s.heading.to_radians();
                        DVec3::new(h.sin(), h.cos(), 0.0)
                    })
                    .unwrap_or(DVec3::ZERO);
                let stop_pos = stop_pos.map(|q| q + fwd * along);
                let p = self.pax_mut(i).unwrap();
                p.spot = spot;
                p.target_bus = false;
                match sp {
                    Some(sp) => {
                        // a seat: in front of it, the hip at its height (0x62e5d1)
                        let mut tgt = sp.pos;
                        tgt.z = place_floor(&sp, stop_pos.map(|s| s.z).unwrap_or(tgt.z));
                        p.target = tgt;
                        p.target_yaw = sp.face.to_radians();
                    }
                    None => {
                        if let Some(sp) = stop_pos {
                            p.target = sp;
                        }
                        p.target_yaw = 0.0;
                    }
                }
                p.st = 1;
            }
            Task::SittingInBus => {
                let bus = self.pax(i).unwrap().inside;
                let Some(bn) = bus.and_then(|b| bus_ix.get(&b).map(|k| &buses[*k])) else {
                    return;
                };
                let seat = self
                    .pax(i)
                    .unwrap()
                    .seat
                    .and_then(|k| bn.cabin.seats.get(k))
                    .cloned();
                let (wheelchair, carry) = (self.wheelchair(i), self.people[i].carry);
                let yaw = seat
                    .as_ref()
                    .map(|s| super::belongings::riding_yaw(carry, s, &bn.cabin));
                let p = self.pax_mut(i).unwrap();
                p.st = 0;
                if let Some(s) = seat {
                    if s.seated {
                        p.seat_h = s.height;
                        p.pos = (s.pos - Vec3::Z * seatheight).as_dvec3();
                        p.pax_state = 2.0;
                    } else {
                        p.pos = s.pos.as_dvec3();
                        p.pax_state = 0.0;
                    }
                    p.yaw = yaw.unwrap_or_else(|| (s.rot as f64).to_radians());
                }
                p.room = OUTSIDE_ROOM;
                p.reach = false;
                p.look_driver = false;
                if wheelchair {
                    p.access_phase = AccessPhase::Riding;
                    p.access_since = None;
                    p.access_path.clear();
                    p.access_anchor = None;
                    p.access_via.clear();
                }
            }
            Task::Nothing => {}
        }
    }

    /// `Task::ToBus` set up: the bus comes. Omsi.exe has everybody walk to the stop's gather
    /// point, a metre from its pole, however far from it they wait and the bus will stand:
    /// they walked away from the bus and came back to get in. Here they stay where they wait,
    /// up from the bench, until it stands; only somebody running for it, or not at the stop
    /// yet, goes to the gather point.
    fn set_task_bus_comes(&mut self, i: usize) {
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

    /// `Task::InBusToExit` set up: the stop asked for, the nearest exit of their
    /// sections - and a wheelchair user waiting in the bay for the ramp instead of
    /// walking to it (see `access_alight_wait`).
    fn set_task_to_exit(&mut self, i: usize, buses: &[BusNow], bus_ix: &HashMap<BusId, usize>) {
        let bus = self.pax(i).unwrap().bus.or(self.pax(i).unwrap().inside);
        let Some(bn) = bus.and_then(|b| bus_ix.get(&b).map(|k| &buses[*k])) else {
            return;
        };
        // the stop button: the player's bus gets it here, a timetable bus its own
        // request (the app presses `int_haltewunsch` on it). A wheelchair user
        // presses the wheelchair stop button where the bus has one
        // (`*_pcd_request`, which asks for the stop itself)
        let pcd = &bn.cabin.access_signals.pcd_triggers;
        if self.wheelchair(i) && !pcd.is_empty() {
            let pcd = pcd.clone();
            self.queue_triggers(bn.id, &pcd);
        } else {
            match bn.id {
                BusId::Player => self.stop_request = true,
                BusId::Ai(id) => {
                    if !self.ai_stop_requests.contains(&id) {
                        self.ai_stop_requests.push(id);
                    }
                }
            }
        }
        self.press_pram_button(i, bn.id);
        // getting off by which system (a ramp at each side, the stock MAN's
        // middle ramp), before the system is asked out
        self.pick_ramp_door(i, bn);
        if self.wheelchair(i) && bn.cabin.ramp_mode.needs_ready() {
            self.press_ramp_button(i, bn);
        }
        let seat = self.pax(i).unwrap().seat;
        let all = bn.cabin.all_points();
        let from = seat
            .and_then(|k| bn.cabin.seats.get(k))
            .map(|s| s.pos)
            .unwrap_or(self.pax(i).unwrap().pos.as_vec3());
        let start = bn.cabin.omsi_nearest(from, &all, false, true, None, None);
        let exits = bn.cabin.exit_points();
        let wheelchair = self.wheelchair(i);
        let p = self.pax_mut(i).unwrap();
        p.pax_state = 1.0;
        p.pt = start;
        // a wheelchair user waits in the bay for the ramp, not snapped to the
        // nearest path point and out into the aisle
        if !wheelchair {
            if let Some(q) = start.and_then(|k| bn.cabin.graph.points.get(k)) {
                p.pos = q.as_dvec3();
            }
        }
        let here = p.pos.as_vec3();
        // the nearest exit (sub_62a49c / sub_62a5a8), of the sections they are in
        let exits = bn.cabin.in_group(exits, bn.cabin.group_at(start));
        // A wheelchair user - and a pram in the bay - gets off where they
        // came in: the same door point, by the same system in reverse,
        // even where that door is declared an entry only (the stock
        // MAN's front lift door, its exits standing at the middle ramp).
        // Anybody else keeps off that door while a crossing uses it.
        let in_bay = seat
            .and_then(|k| bn.cabin.seats.get(k))
            .is_some_and(|s| s.wheelchair);
        let pram_bay = self.people[i].carry == Carry::Pram && in_bay;
        let own_point = (wheelchair || pram_bay)
            .then(|| self.access_door_point_of(i, bn))
            .flatten();
        let busy_exit = if wheelchair || pram_bay {
            None
        } else {
            super::access::kept_clear(&bn.cabin.exits, self.access_exit_busy(bn))
        };
        let exits: Vec<_> = exits
            .into_iter()
            .enumerate()
            .map(|(k, point)| {
                if own_point.is_some() {
                    (bn.cabin.exits.get(k).and_then(|d| d.point) == own_point)
                        .then_some(point)
                        .flatten()
                } else if busy_exit.is_some() && busy_exit == point {
                    None
                } else {
                    point
                }
            })
            .collect();
        let p = self.pax_mut(i).unwrap();
        p.pt_target = own_point.or_else(|| {
            bn.cabin
                .omsi_nearest(here, &exits, false, false, None, None)
        });
        p.door = match own_point {
            // the exit at that door where it is one, else its entry
            Some(point) => bn
                .cabin
                .exits
                .iter()
                .position(|d| d.point == Some(point))
                .or_else(|| bn.cabin.entries.iter().position(|d| d.point == Some(point))),
            None => p
                .pt_target
                .and_then(|t| exits.iter().position(|e| *e == Some(t))),
        };
        if own_point.is_some() {
            self.request_access_door(i, bn);
        } else if let Some(d) = self.pax(i).unwrap().door {
            if let Some((_, x)) = self.pax_req.get_mut(&bn.id) {
                if let Some(r) = x.get_mut(d) {
                    *r = true;
                }
            }
        }
        let p = self.pax_mut(i).unwrap();
        if own_point.is_some() {
            p.access_door_point = own_point;
        }
        if wheelchair {
            // the bay stays theirs until the crossing starts, and the
            // door they came in by stays theirs for the way out
            p.st = 0;
            p.pax_state = 0.0;
            p.access_phase = AccessPhase::WaitingRampAlight;
            p.access_since = None;
            p.access_door = p.door;
        } else {
            p.st = 5;
            if let Some(k) = p.seat.take() {
                self.free_seat(bn.id, k);
            }
        }
    }
    /// sub_62a628: along the paths to the place reserved.
    pub fn route_to_place(&mut self, i: usize, bn: &BusNow) {
        let all = bn.cabin.all_points();
        let seat = self
            .pax(i)
            .unwrap()
            .seat
            .and_then(|k| bn.cabin.seats.get(k))
            .map(|s| s.pos);
        let p = self.pax_mut(i).unwrap();
        if let Some(s) = seat {
            p.pt_target = bn.cabin.omsi_nearest(s, &all, false, true, None, None);
        }
        p.st = 5;
        p.smooth = false;
    }

    /// The task part of the tick (sub_62a6a0 from 0x62b984).
    #[allow(clippy::too_many_arguments)]
    pub fn pax_task(
        &mut self,
        i: usize,
        dt: f32,
        world: &dyn World,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
        at_stops: &HashMap<BusId, BusAtStops>,
        player_bus: Option<&PlayerBusView>,
        taken_ticket: &mut bool,
        remove: &mut Vec<usize>,
    ) {
        let p = self.pax(i).unwrap().clone();
        let bn = p.bus.and_then(|b| bus_ix.get(&b).map(|k| &buses[*k]));
        match p.task {
            Task::WaitingForBus => {
                let Some(stop) = p.stop else { return };
                let Some(b) = self.bus_for(i, stop, buses, bus_ix) else {
                    if super::debug_pax() && (self.time * 2.0).fract() < (dt as f64 * 2.0) {
                        let s = &self.stops[&stop];
                        let listed: Vec<String> = s
                            .buses
                            .iter()
                            .map(|(id, inbox)| {
                                format!(
                                    "{id:?} box {inbox} shows {:?}",
                                    bus_ix.get(id).and_then(|k| buses[*k].terminus.clone())
                                )
                            })
                            .collect();
                        let termini = p
                            .line
                            .and_then(|k| s.lines.get(k))
                            .map(|l| l.1.iter().cloned().collect::<Vec<_>>());
                        log::info!(
                            "t={:.1} pax {} at stop {stop} for {:?} (line {:?} termini {:?}): no bus; listed {:?}",
                            self.time,
                            self.people[i].label(),
                            p.dest,
                            p.line,
                            termini,
                            listed
                        );
                    }
                    return;
                };
                let (b, why) = b;
                let Some(bn) = bus_ix.get(&b).map(|k| &buses[*k]) else {
                    return;
                };
                // (a bus they gave up on at its shut doors: once it opens one)
                if self.pax(i).unwrap().shunned == Some(b) {
                    let open = bn.entry_open.iter().any(|o| *o);
                    let p = self.pax_mut(i).unwrap();
                    p.shunned_open &= open;
                    if !open || (p.shunned_open && !super::access::ramp_offered(bn)) {
                        return;
                    }
                    (p.shunned, p.shunned_open) = (None, false);
                }
                // (#2757) with the setting on they hold where they are until the bus stands
                // still with a door open: nobody walks into a bus still rolling in, nor
                // anywhere near it that means crossing in front of it; standing still is
                // enough with the second one (#4331), the doors open as they walk up
                if self.board_when_stopped
                    && (bn.speed.abs() > super::model::BOARD_STOPPED_SPEED
                        || (!self.board_at_standstill && !bn.entry_open.iter().any(|o| *o)))
                {
                    return;
                }
                self.pax_mut(i).unwrap().bus = Some(b);
                // still rolling in, or standing in the stop's box: to the gather point
                if bn.speed.abs() <= 2.0 && !self.in_stop_box(stop, b) {
                    return;
                }
                if super::debug_pax() {
                    log::info!(
                        "t={:.1} pax {} at stop {stop} for {:?}: bus {b:?} showing {:?} ({why:?})",
                        self.time,
                        self.people[i].label(),
                        p.dest,
                        bn.terminus
                    );
                }
                self.set_task(i, Task::ToBus, buses, bus_ix, world);
            }
            Task::ToBus => {
                let Some(stop) = p.stop else { return };
                if let Some(bn) = bn {
                    // (Omsi.exe sends them to the doors from 3 m/s down: they met the front door
                    // up the road and followed it back. Who runs for the bus still does)
                    let slow = bn.speed.abs() < if p.late.is_some() { 3.0 } else { STANDS };
                    if slow && self.in_stop_box(stop, bn.id) {
                        // A seat in a disconnected trailer needs an entry on this side
                        // too; otherwise a passenger reserves it and can never board.
                        let side = self.preferred_entry_side(stop, bn, p.pos);
                        let off: Vec<bool> = bn
                            .cabin
                            .seats
                            .iter()
                            .enumerate()
                            .map(|(k, seat)| {
                                bn.places_off.get(k).copied().unwrap_or(false)
                                    || !bn.cabin.entries.iter().any(|door| {
                                        door.point.is_some()
                                            && door.group == seat.group
                                            && entry_on_platform(side, door.side)
                                    })
                            })
                            .collect();
                        let short =
                            self.short_rides_stand && short_ride(p.dest.as_deref(), p.ride_km);
                        let carry = self.people[i].carry;
                        let place = if carry == Carry::Wheelchair {
                            if !bn.cabin.accessible {
                                None
                            } else if bn.cabin.has_bay() {
                                // the bay is the only place, with priority over a
                                // pram riding in it: taken by another wheelchair
                                // (or a pram with nowhere to go), they wait
                                self.reserve_bay_priority(bn, &off)
                            } else {
                                // no bay declared: the old standing place by a door
                                self.reserve_room(carry, bn.id, &bn.cabin.seats, &off, &bn.cabin)
                            }
                        } else if carry == Carry::Pram && bn.cabin.has_bay() {
                            // a pram rides in the bay where one is declared, until a
                            // wheelchair user needs it; taken, the standing place by
                            // a door as before
                            self.reserve_bay(bn.id, &bn.cabin.seats, &off).or_else(|| {
                                self.reserve_room(carry, bn.id, &bn.cabin.seats, &off, &bn.cabin)
                            })
                        } else if carry.needs_space() {
                            self.reserve_room(carry, bn.id, &bn.cabin.seats, &off, &bn.cabin)
                        } else if carry == Carry::Rollator {
                            // a rollator is folded away beside a seat, not walked
                            // down the aisle: a seat first, never the bay
                            self.reserve_sitting(bn.id, &bn.cabin.seats, &off)
                        } else if short {
                            self.reserve_by_a_door(bn.id, &bn.cabin.seats, &off, &bn.cabin.exits)
                        } else {
                            None
                        };
                        if let Some(k) =
                            // a wheelchair needs a standing place: no room, it waits as for a full bus
                            place.or_else(|| {
                                let priority = self.wants_priority_seat(i);
                                (self.people[i].carry != Carry::Wheelchair)
                                    .then(|| {
                                        self.reserve_place_as(
                                            bn.id,
                                            &bn.cabin.seats,
                                            &off,
                                            priority,
                                        )
                                    })
                                    .flatten()
                            })
                        {
                            self.take_place(i, k, bn, &off);
                            if !self.pax(i).unwrap().is_inspector {
                                let (tk, id) = self.decide_pax_ticket(i, bn);
                                let price = self
                                    .tickets
                                    .as_ref()
                                    .and_then(|t| t.tickets.get(id.saturating_sub(1) as usize))
                                    .map(|t| t.value)
                                    .unwrap_or(0.0);
                                self.new_ticket(
                                    i,
                                    tk,
                                    id,
                                    if id > 0 { price } else { 0.0 },
                                    bn.id == BusId::Player,
                                );
                            }
                            self.set_task(i, Task::WalkingToBus, buses, bus_ix, world);
                        }
                    }
                }
                self.pax_mut(i).unwrap().short = true;
                // the bus is gone from the stop: back to a waiting place
                let gone = match self.pax(i).unwrap().bus {
                    Some(b) => !self.listed_at(stop, b),
                    None => true,
                };
                if gone && self.pax(i).unwrap().task == Task::ToBus {
                    self.set_task(i, Task::WalkingToBusstop, buses, bus_ix, world);
                }
            }
            Task::WalkingToBus => self.task_to_bus(i, buses, bus_ix, world),
            Task::InBusToPlace => {
                self.task_to_place(i, dt, buses, bus_ix, world, player_bus, taken_ticket)
            }
            Task::InBusToExit => self.task_to_exit(i, buses, bus_ix, at_stops, world, remove),
            Task::WalkingToBusstop => {
                if p.st == 3 {
                    self.set_task(i, Task::WaitingForBus, buses, bus_ix, world);
                } else {
                    self.pax_mut(i).unwrap().pax_state = 1.0;
                }
            }
            Task::SittingInBus => {
                let Some(b) = p.inside else { return };
                // they gave up waiting for the ramp to get off at the last stop:
                // no new attempt until the bus has driven on and stopped again
                if p.access_hold {
                    if bn.is_some_and(|bn| bn.speed.abs() > 1.0) {
                        self.pax_mut(i).unwrap().access_hold = false;
                    } else {
                        return;
                    }
                }
                // (a rider a saved game put aboard: going where the trip's people go, once
                // the player has a duty)
                if p.restored && p.dest.is_none() && b == BusId::Player && self.duty.is_some() {
                    let dest = self.restored_dest(world);
                    let pp = self.pax_mut(i).unwrap();
                    pp.restored = false;
                    pp.dest = dest;
                    return;
                }
                let reg = at_stops.get(&b).cloned().unwrap_or_default();
                let km = self.odometer.get(&b).copied().unwrap_or(0.0);
                // (the terminus, or the stop they are going to, within 60 m of the one they
                // got in at: they walked in and straight out again, #5114. A bus taken out of
                // service there still empties)
                if p.just_boarded(km) && bn.is_some_and(|bn| bn.terminus.is_some()) {
                    return;
                }
                if let Some(bn) = bn {
                    if let Some(stop) = bn.next_stop.as_ref().or(reg.request_next.as_ref()) {
                        let force_exit = reg.all_exit
                            && !bn.terminus.as_ref().is_some_and(|name| stop.is_named(name));
                        if !force_exit && p.dest.as_ref().is_some_and(|dest| stop.is_named(dest)) {
                            // (or simply under way: many buses report a door "open" to the
                            // passengers while its release is on, and with that their riders
                            // never chose a point and asked only once the stop was in
                            // reach, a few metres before it, #2346)
                            let under_way = (bn.speed.abs() > 0.1
                                && !bn.entry_open.iter().chain(&bn.exit_open).any(|open| *open))
                                || bn.speed.abs() > 3.0;
                            // (near the stop they ask all the same: the bus may have gone
                            // round the station it was to pass)
                            let waits = b == BusId::Player
                                && self.player_passes_first
                                && (bn.pos - stop.pos).length() > LATEST_REQUEST;
                            let departing = under_way && !waits;
                            let arrived = reg.next == Some(stop.id)
                                && bn.speed.abs() < 1.0
                                && bn.exit_open.iter().any(|open| *open);
                            let seen = if self.stand_near_stop {
                                super::near_stop::seen_from(bn.pos, stop.pos)
                            } else {
                                bn.pos
                            };
                            if arrived
                                || self
                                    .pax_mut(i)
                                    .unwrap()
                                    .wants_stop_at(stop, seen, departing)
                            {
                                self.set_task(i, Task::InBusToExit, buses, bus_ix, world);
                            }
                            // The boarding range must not override a later random point
                            // on short legs, including those ending at the terminus.
                            return;
                        }
                    }
                }
                if reg.all_exit {
                    self.set_task(i, Task::InBusToExit, buses, bus_ix, world);
                    return;
                }
                if let (Some(next), Some(dest)) = (reg.next, p.dest.as_ref()) {
                    let name = self
                        .stops
                        .get(&next)
                        .map(|s| s.name.trim().to_string())
                        .unwrap_or_default();
                    if self.stops.get(&next).is_some_and(|s| s.is_named(dest)) {
                        self.set_task(i, Task::InBusToExit, buses, bus_ix, world);
                        return;
                    }
                    if p.alt.as_ref().is_some_and(|a| a.trim() == name) && !p.alt_seen {
                        let r = self.rand_f() as f32;
                        let pp = self.pax_mut(i).unwrap();
                        pp.alt_seen = true;
                        pp.km_start = km;
                        pp.ride_km = (pp.alt_m / 1000.0) * (0.2 + 0.6 * r);
                    }
                }
                let p = self.pax(i).unwrap();
                if (p.alt_seen || p.dest.is_none()) && p.km_start + (p.ride_km as f64) < km {
                    self.set_task(i, Task::InBusToExit, buses, bus_ix, world);
                }
            }
            Task::Nothing => {}
        }
    }

    /// Task 3 (sub_62a6a0 case 3): to the door and in.
    pub fn task_to_bus(
        &mut self,
        i: usize,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
        world: &dyn World,
    ) {
        let p = self.pax(i).unwrap().clone();
        let Some(bn) = p.bus.and_then(|b| bus_ix.get(&b).map(|k| &buses[*k])) else {
            self.set_task(i, Task::WalkingToBusstop, buses, bus_ix, world);
            return;
        };
        // a wheelchair user (or a pram for the bay) boards by the
        // accessible door point, read in whichever list declares it -
        // an exit-only door is open by its exit state, and the other
        // system's door standing open is not this one
        let in_bay = p
            .seat
            .and_then(|k| bn.cabin.seats.get(k))
            .is_some_and(|s| s.wheelchair);
        let own_point = if self.wheelchair(i) || (self.people[i].carry == Carry::Pram && in_bay) {
            self.access_door_point_of(i, bn)
        } else {
            None
        };
        let door_x = match own_point {
            Some(point) => bn
                .cabin
                .entries
                .iter()
                .chain(&bn.cabin.exits)
                .find(|d| d.point == Some(point))
                .map(|d| d.inside.x)
                .unwrap_or(0.0),
            None => p
                .door
                .and_then(|d| bn.cabin.entries.get(d))
                .map(|e| e.inside.x)
                .unwrap_or(0.0),
        };
        let open = match own_point {
            Some(point) => door_point_open(bn, point),
            None => p
                .door
                .map(|d| bn.entry_open.get(d).copied().unwrap_or(false))
                .unwrap_or(false),
        };
        {
            let pp = self.pax_mut(i).unwrap();
            pp.clamp = true;
            pp.clamp_left = door_x < 0.0;
            pp.clamp_x = if pp.clamp_left {
                bn.centre.x - bn.half.x - 0.5
            } else {
                bn.centre.x + bn.half.x + 0.5
            };
            pp.clamp_open = open;
        }
        // a shut door is asked for, from the moment they stand at it
        if p.st == 3 || p.st == 2 {
            if own_point.is_some() {
                self.request_access_door(i, bn);
            } else if let Some(d) = p.door {
                if let Some((e, _)) = self.pax_req.get_mut(&bn.id) {
                    if let Some(r) = e.get_mut(d) {
                        *r = true;
                    }
                }
            }
            if bn.speed.abs() < 1.0 {
                self.press_pram_button(i, bn.id);
            }
            self.access_at_door(i, bn);
        }
        if p.seat.is_none() {
            self.set_task(i, Task::WalkingToBusstop, buses, bus_ix, world);
            return;
        }
        // At a shut door that stays shut - a bus on its layover, at the end of its trip, or
        // standing in the stop's box without serving it - nobody stands pressed against it
        // for good: after `DOOR_GIVE_UP` the place is given back and the person waits at the
        // stop again, for this bus only once it opens a door (they stood at its doors for
        // ten minutes and more).
        // (with rear door boarding the door they stand at is what counts, #4055: one other
        // door being open does not send them away, but their own staying shut for
        // `OTHER_DOOR_AFTER` takes them back to the open ones - see `choose_entry`)
        let walking_to_open_fallback = self.rear_door_boarding
            && p.st == 1
            && open
            && p.door_since
                .is_some_and(|s| self.time - s > OTHER_DOOR_AFTER);
        let at_shut_door = p.st == 2
            && p.access_phase != AccessPhase::WaitingRampBoard
            && !open
            && (!bn.entry_open.iter().any(|o| *o) || (self.rear_door_boarding && !open));
        let (since, give_up) = if walking_to_open_fallback {
            (p.door_since, false)
        } else {
            shut_door_wait(p.door_since, self.time, at_shut_door)
        };
        self.pax_mut(i).unwrap().door_since = since;
        if give_up {
            if let Some(k) = p.seat {
                self.free_seat(bn.id, k);
            }
            let pp = self.pax_mut(i).unwrap();
            pp.seat = None;
            pp.door_since = None;
            pp.shunned = Some(bn.id);
            if super::debug_pax() {
                log::info!(
                    "t={:.1} pax {} gives up at the shut doors of {:?}",
                    self.time,
                    self.people[i].label(),
                    bn.id
                );
            }
            self.set_task(i, Task::WalkingToBusstop, buses, bus_ix, world);
            return;
        }
        if self.access_board_give_up(i, bn, buses, bus_ix, world) {
            return;
        }
        let stop = p.stop;
        let ok = bn.speed.abs() < 3.0
            && stop.is_some_and(|s| self.in_stop_box(s, bn.id))
            && !bn.cabin.graph.points.is_empty();
        if ok {
            if self.wheelchair(i) {
                self.wheelchair_turn(i, bn);
            }
            if p.st != 3 {
                self.choose_entry(i, buses, bus_ix);
                let open = if own_point.is_some() || self.wheelchair(i) {
                    self.access_door_open(i, bn)
                } else {
                    self.pax(i)
                        .unwrap()
                        .door
                        .map(|d| bn.entry_open.get(d).copied().unwrap_or(false))
                        .unwrap_or(false)
                };
                // short of the door until still, open and ramp ready; and out of a
                // wheelchair user's way when it is their turn
                let turn = self.turn_at_door(i, bn);
                let hold =
                    (self.wheelchair(i) && !self.access_board_ready(i, bn)) || turn != Turn::Go;
                let at = self.pax(i).unwrap();
                let target = match turn {
                    Turn::Go => self.round_the_wheelchair(i, bn, at.target),
                    Turn::Wait => bn.to_local(at.pos).as_dvec3(),
                    Turn::Aside(spot) => spot.as_dvec3(),
                };
                let pp = self.pax_mut(i).unwrap();
                if pp.target_bus {
                    pp.target = target;
                }
                pp.short = !open || hold;
                pp.st = 1;
                pp.pax_state = 1.0;
                return;
            }
            // at the door, waiting on its system: the driver may put out the
            // other one (the stock MAN's middle ramp while its lift stays
            // up) - over to that door
            if self.wheelchair(i) && bn.cabin.access_signals.picks_door() {
                let was = p.access_door_point;
                self.pick_ramp_door(i, bn);
                if self.pax(i).unwrap().access_door_point != was {
                    self.pax_mut(i).unwrap().st = 0;
                    return;
                }
            }
            if self.wheelchair(i) && !self.access_board_ready(i, bn) {
                // (off the spot the platform comes down on again: `aim_at_way`)
                let pp = self.pax_mut(i).unwrap();
                pp.short = true;
                pp.st = 1;
                return;
            }
            if self.turn_at_door(i, bn) != Turn::Go {
                let pp = self.pax_mut(i).unwrap();
                pp.short = true;
                pp.st = 1;
                return;
            }
            // in the doorway, but the plugins have not had their say about the ticket yet
            // (`TICKET_HOLD` at most): they could still make it a pass, which decides the
            // way in
            if self.ticket_pending(i) {
                return;
            }
            // in the doorway: the driver is greeted (the player's bus)
            if bn.id == BusId::Player {
                self.greet_or_complain(i, bn);
            }
            self.set_task(i, Task::InBusToPlace, buses, bus_ix, world);
            return;
        }
        // the bus pulls away again: the place is given back
        if let Some(k) = p.seat {
            self.free_seat(bn.id, k);
        }
        {
            let pp = self.pax_mut(i).unwrap();
            pp.seat = None;
            access_reset(pp);
        }
        if bn.speed.abs() >= 3.0 {
            self.set_task(i, Task::ToBus, buses, bus_ix, world);
        } else {
            self.set_task(i, Task::WalkingToBusstop, buses, bus_ix, world);
        }
    }

    /// Task 4 (case 4): the validator, the cash desk, and on to the place.
    #[allow(clippy::too_many_arguments)]
    pub fn task_to_place(
        &mut self,
        i: usize,
        dt: f32,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
        world: &dyn World,
        player_bus: Option<&PlayerBusView>,
        taken_ticket: &mut bool,
    ) {
        let p = self.pax(i).unwrap().clone();
        let Some(bn) = p.inside.and_then(|b| bus_ix.get(&b).map(|k| &buses[*k])) else {
            return;
        };
        if p.st == 7 {
            if p.ticket < TICKET_STAMP {
                self.set_task(i, Task::SittingInBus, buses, bus_ix, world);
                return;
            }
            if bn.id != BusId::Player {
                let pp = self.pax_mut(i).unwrap();
                pp.sub = 0;
                pp.ticket = TICKET_NONE;
            } else {
                let pp = self.pax_mut(i).unwrap();
                pp.st = 9;
                pp.smooth = true;
                if pp.ticket == TICKET_STAMP {
                    if let Some(&(_, dev)) = pp.stamper.and_then(|k| bn.cabin.stampers.get(k)) {
                        pp.target = dev.as_dvec3();
                        pp.target_bus = true;
                        pp.reach_at = dev;
                    }
                    pp.timer = 1.0;
                    pp.reach = true;
                    pp.sub = 1;
                } else {
                    pp.sub = 3;
                    if let Some(m) = bn.cabin.money_point {
                        pp.target = m.as_dvec3();
                        pp.target_bus = true;
                        pp.reach_at = m;
                    }
                }
            }
        }
        let p = self.pax(i).unwrap().clone();
        if p.ticket == TICKET_STAMP {
            if p.sub == 1 && p.timer < 0.5 {
                // the validator stamps; now and then it rejects a valid ticket and they try
                // again after a look at it, and after a second rejection they go on, the
                // ticket shown to the driver (#1435)
                let chance = self.stamp_reject * if p.scan_fails == 0 { 1.0 } else { 0.2 };
                let rejected = chance > 0.0 && scan_roll(i, p.scan_fails, self.time) < chance;
                self.stamped.push((bn.id, p.stamper, !rejected));
                let pp = self.pax_mut(i).unwrap();
                pp.scan_fails += rejected as u8;
                if rejected && pp.scan_fails < 2 {
                    pp.timer = 2.0;
                } else {
                    pp.sub = 2;
                    pp.reach = false;
                    // (the count belongs to this boarding: the next ticket starts afresh)
                    pp.scan_fails = 0;
                }
            } else if p.sub == 2 && p.timer <= 0.0 {
                self.route_to_place(i, bn);
                let pp = self.pax_mut(i).unwrap();
                pp.pt = pp
                    .stamper
                    .and_then(|k| bn.cabin.stampers.get(k))
                    .and_then(|s| s.0);
                pp.ticket = TICKET_NONE;
                pp.sub = 0;
            }
        } else if p.ticket == TICKET_BUY {
            self.desk_sale(i, dt, bn, player_bus, taken_ticket);
        }
    }

    /// Task 5 (case 5): to the exit, out.
    pub fn task_to_exit(
        &mut self,
        i: usize,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
        at_stops: &HashMap<BusId, BusAtStops>,
        world: &dyn World,
        remove: &mut Vec<usize>,
    ) {
        let p = self.pax(i).unwrap().clone();
        let Some(b) = p.inside else { return };
        let Some(bn) = bus_ix.get(&b).map(|k| &buses[*k]) else {
            return;
        };
        let reg = at_stops.get(&b).cloned().unwrap_or_default();
        if bn.speed.abs() >= 1.0 {
            self.pax_mut(i).unwrap().timer = 1.0;
        }
        if self.access_alight_wait(i, bn, &reg, buses, bus_ix, world) {
            return;
        }
        // a wheelchair user (or a pram from the bay) leaves by the door
        // they came in by, read in whichever list declares it; and only
        // once the chosen system is at the alighting end - a lift down
        // or flush, a ramp ready - never onto a platform still up or
        // travelling because the door point was reached first
        // a pram only where it rode in the bay and came in by that door
        // (the point is remembered then); any other pram is ordinary
        let own_point = if self.wheelchair(i) {
            self.access_door_point_of(i, bn)
        } else if self.people[i].carry == Carry::Pram {
            p.access_door_point
        } else {
            None
        };
        let door_open = match own_point {
            Some(point) => door_point_open(bn, point),
            None => p
                .door
                .map(|d| bn.exit_open.get(d).copied().unwrap_or(false))
                .unwrap_or(false),
        };
        let system_ready = if self.wheelchair(i) {
            use super::access_signals::LiftAt;
            match self.crossing_system_of(i, bn) {
                RampMode::Lift => match bn.lift_at {
                    Some(at) => matches!(at, LiftAt::Down | LiftAt::Flush),
                    None => bn.ramp_ready,
                },
                RampMode::Ramp | RampMode::StepFree => self.ramp_ready_for(i, bn),
            }
        } else {
            true
        };
        let at_busy_door = self.people[i].carry != Carry::Wheelchair
            && own_point.is_none()
            && (self.access_exit_busy(bn)).is_some_and(|busy| {
                let door = p.door.and_then(|k| bn.cabin.exits.get(k));
                door.is_some_and(|d| d.point == Some(busy))
            })
            && !self.leaves_before(i, bn);
        let may_leave =
            door_open && system_ready && (reg.next.is_some() || p.complaint == 3) && !at_busy_door;
        self.pax_mut(i).unwrap().short = !may_leave;
        let out = p.st == 7 && bn.speed.abs() < 1.0 && may_leave;
        if !out {
            // (the stock door scripts take the pram button only with the doors released)
            if bn.speed.abs() < 1.0 {
                self.press_pram_button(i, b);
            }
            if reg.next.is_none() {
                if bn.id == BusId::Player {
                    self.stop_request = true;
                }
                return;
            }
            // crossing out on the bay's path: the accessible door, no other
            if p.access_phase == AccessPhase::CrossingAlight && !p.access_path.is_empty() {
                self.request_access_door(i, bn);
                return;
            }
            if p.timer < 0.0 {
                // the bus stands: the nearest exit that is open now (0x62d6b1 passes the
                // exits' open states, +0x6e0: a shut door is skipped, none open gives the
                // first). Without them the nearest door was taken again, open or shut, and
                // people walked on to a shut front door with the others open (#493).
                // Once a second: with the timer left run out, the way was found afresh every
                // frame from the nearest point, and whoever had left a point was pulled back
                // to it - the people coming down from the upper deck never got off the stairs.
                self.pax_mut(i).unwrap().timer = 1.0;
                let carry = self.people[i].carry;
                let busy_door =
                    super::access::kept_clear(&bn.cabin.exits, self.access_exit_busy(bn));
                let goes_first = self.leaves_before(i, bn);
                let all = bn.cabin.all_points();
                let pp = self.pax_mut(i).unwrap();
                let here = pp.pos.as_vec3();
                // (the exits of the sections they are in)
                let group = bn.cabin.group_at(
                    pp.pt
                        .or_else(|| bn.cabin.omsi_nearest(here, &all, false, false, None, None)),
                );
                let exits = bn.cabin.in_group(bn.cabin.exit_points(), group);
                // never reroute a wheelchair user (or a pram from the bay)
                // to another door - not a nearer stair door, not the other
                // system's door standing open - and keep everybody else
                // off their door while a crossing uses it
                let own = (carry == Carry::Wheelchair || carry == Carry::Pram)
                    .then_some(own_point)
                    .flatten();
                let busy_exit = busy_door.filter(|_| own.is_none() && !goes_first);
                let exits: Vec<_> = exits
                    .into_iter()
                    .enumerate()
                    .map(|(k, point)| {
                        if own.is_some() {
                            (bn.cabin.exits.get(k).and_then(|d| d.point) == own)
                                .then_some(point)
                                .flatten()
                        } else if busy_exit.is_some() && busy_exit == point {
                            None
                        } else {
                            point
                        }
                    })
                    .collect();
                let open: Vec<bool> = (0..exits.len())
                    .map(|k| bn.exit_open.get(k).copied().unwrap_or(false))
                    .collect();
                // (with every exit still shut - the bus rolling in - the nearest exit, not the
                // first of the list: the people of the whole saloon gathered at one door while
                // the others stood empty, #1149)
                let any_open = open.iter().zip(&exits).any(|(o, e)| *o && e.is_some());
                let target = own.or_else(|| {
                    bn.cabin.omsi_nearest(
                        here,
                        &exits,
                        false,
                        false,
                        None,
                        any_open.then_some(open.as_slice()),
                    )
                });
                if pp.st == 5 {
                    // walking: on from the point walked to, towards the new door (Omsi.exe
                    // changes only the target and the door)
                    pp.pt_target = target;
                } else if target != pp.pt_target || pp.st != 7 {
                    pp.pt = bn.cabin.omsi_nearest(here, &all, false, false, None, None);
                    pp.pt_target = target;
                    pp.st = 5;
                }
                // (of the wings of a double door that share a point, the open one)
                let shut = |k: &usize| !open.get(*k).copied().unwrap_or(false);
                pp.door = match own {
                    Some(point) => (0..bn.cabin.exits.len())
                        .filter(|k| bn.cabin.exits[*k].point == Some(point))
                        .min_by_key(shut)
                        .or_else(|| bn.cabin.entries.iter().position(|d| d.point == Some(point))),
                    None => pp.pt_target.and_then(|t| {
                        (0..exits.len())
                            .filter(|k| exits[*k] == Some(t))
                            .min_by_key(shut)
                    }),
                };
            }
            if bn.id == BusId::Player {
                self.stop_request = true;
            }
            if own_point.is_some() {
                self.request_access_door(i, bn);
            } else if let Some(d) = self.pax(i).unwrap().door {
                if let Some((_, x)) = self.pax_req.get_mut(&b) {
                    if let Some(r) = x.get_mut(d) {
                        *r = true;
                    }
                }
            }
            return;
        }
        // out of the bus: into the world, on along the pavement (task 8) - or, with no
        // pavement there, a few steps away from the door (`away_point`)
        let Some((w, h)) = self.pax_world(&p, buses, bus_ix) else {
            return;
        };
        // (facing away from the bus's side: they stepped out walking along the aisle, and
        // with no pavement in reach they stood there with their back or their side to the
        // door, #1290)
        let h = p
            .inside
            .and_then(|b| bus_ix.get(&b))
            .map(|k| &buses[*k])
            .map_or(h, |bn| away_from_side(bn.pos, bn.fwd(), w, h));
        let away = {
            let l = p.pos.as_vec3();
            let side = p
                .door
                .and_then(|d| bn.cabin.exits.get(d))
                .map(|e| e.side)
                .unwrap_or(1.0);
            let out = (bn.world(l + Vec3::X * side) - bn.world(l)).normalize_or_zero();
            let along = (bn.world(l + Vec3::Y) - bn.world(l)).normalize_or_zero();
            away_point(w, out, along, self.people[i].id)
        };
        let stop = reg.next;
        let pp = self.pax_mut(i).unwrap();
        access_reset(pp);
        pp.inside = None;
        pp.pos = w;
        pp.yaw = h.to_radians();
        if debug_pax() {
            log::info!(
                "t={:.1} pax {} gets off at stop {:?} by exit {:?}",
                self.time,
                self.people[i].label(),
                stop,
                p.door
            );
        }
        if self.try_connection(i, w, h, stop, bn.id, buses, bus_ix, world) {
            return;
        }
        self.walk_street_from_bus(i, w, h, stop, away, world, remove);
    }

    fn try_connection(
        &mut self,
        i: usize,
        at: DVec3,
        heading: f64,
        from_stop: Option<i64>,
        from_bus: BusId,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
        world: &dyn World,
    ) -> bool {
        let percent = self.transfer_percent;
        if percent <= 0.0 || !percent.is_finite() || from_stop.is_none() {
            return false;
        }
        let count = self.pax(i).map_or(0, |p| p.transfer_count);
        if count >= 2 {
            return false;
        }
        if self.rand_f() * 100.0 >= percent.clamp(0.0, 100.0) as f64 {
            if from_bus == BusId::Player {
                log::debug!("Passenger connection: chance_percent={percent:.0} outcome=not_drawn");
            }
            return false;
        }
        let mut candidates: Vec<_> =
            self.stops
                .iter()
                .filter_map(|(id, s)| {
                    if (s.pos.z - at.z).abs() > 2.0 || (s.pos - at).length_squared() > 80.0 * 80.0 {
                        return None;
                    }
                    // Check cheaper service availability before sampling up to 40 ground
                    // positions and tracing a collision ray at a busy interchange.
                    let serves = |bn: &BusNow, dest: &str, terms: &HashSet<String>| {
                        !matches!(bn.takes, Takes::Nobody)
                            && !bn.route.as_ref().is_some_and(|r| r.is_last_stop(s))
                            && bn.terminus.as_deref().is_some_and(|term| {
                                fit(*id, s, Some(dest), terms, term, &bn.takes)
                                    .or_else(|| {
                                        bn.route.as_ref().and_then(|r| r.takes_waiting_for(terms))
                                    })
                                    .is_some()
                            })
                    };
                    let mut choices = Vec::new();
                    for (dest, weight) in &s.dests {
                        if !weight.is_finite() || *weight <= 0. || s.is_named(dest) {
                            continue;
                        }
                        let Some(line) = s.lines.iter().position(|(name, terms)| {
                            name.trim() == dest.trim() && !terms.is_empty()
                        }) else {
                            continue;
                        };
                        let terms = &s.lines[line].1;
                        let ready = s.buses.iter().any(|(b, in_box)| {
                            *b != from_bus
                                && *in_box
                                && bus_ix.get(b).is_some_and(|k| {
                                    let bn = &buses[*k];
                                    bn.speed.abs() < 1.
                                        && bn.entry_open.iter().any(|o| *o)
                                        && serves(bn, dest, terms)
                                })
                        });
                        // A connection can wait at the very same pole for ANOTHER service.
                        // At a route's terminus it must not queue for the bus just left.
                        if Some(*id) == from_stop && !ready {
                            let other_service = bus_ix.get(&from_bus).is_some_and(|k| {
                                let origin = &buses[*k];
                                !origin
                                    .terminus
                                    .as_deref()
                                    .is_some_and(|t| terms.contains(t.trim()))
                                    && !origin
                                        .route
                                        .as_ref()
                                        .is_some_and(|r| r.takes_waiting_for(terms).is_some())
                            });
                            if !other_service {
                                continue;
                            }
                        }
                        if !ready
                            && !self.due_dests.as_ref().is_some_and(|d| {
                                d.get(id).is_some_and(|set| set.contains(dest.trim()))
                            })
                        {
                            continue;
                        }
                        choices.push((dest.clone(), line, f64::from(*weight), ready));
                    }
                    if choices.is_empty() {
                        return None;
                    }
                    if !connection_walkable(at, s.gather, |x, y, z| world.walk_height_near(x, y, z))
                    {
                        return None;
                    }
                    if world.collision().ray_blocked(
                        at + DVec3::Z * 0.9,
                        s.gather + DVec3::Z * 0.9,
                        0.1,
                        0.6,
                    ) {
                        return None;
                    }
                    let ready = choices.iter().any(|c| c.3);
                    if ready {
                        choices.retain(|c| c.3);
                    }
                    Some((*id, ready, (s.pos - at).length_squared(), choices))
                })
                .collect();
        candidates.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| a.2.total_cmp(&b.2))
                .then_with(|| a.0.cmp(&b.0))
        });
        if let Some((stop, ready, _, choices)) = candidates.into_iter().next() {
            // The percentage was already drawn. Unlike ordinary street spawning,
            // selecting an onward destination must not draw "no bus journey" again
            // when this map's destination weights add up to less than one.
            let total: f64 = choices.iter().map(|c| c.2).sum();
            let mut roll = self.rand_f() * total;
            let mut selected = &choices[choices.len() - 1];
            for choice in &choices {
                roll -= choice.2;
                if roll < 0. {
                    selected = choice;
                    break;
                }
            }
            let (dest, line, _, _) = selected;
            let walk = self.pax(i).map_or(1.1, |p| p.walk_speed);
            let mut next = Pax::new(walk, self.rand_f());
            next.stop = Some(stop);
            next.dest = Some(dest.clone());
            next.line = Some(*line);
            next.pos = at;
            next.yaw = heading.to_radians();
            next.transfer_from = Some(from_bus);
            next.transfer_count = count + 1;
            let p = &mut self.people[i];
            p.position = at;
            p.heading = heading;
            p.place = Place::Ground;
            p.interior = 0.0;
            p.vel = DVec2::ZERO;
            p.t_state = 0.0;
            p.state = State::Pax(Box::new(next));
            self.set_task(i, Task::WalkingToBusstop, buses, bus_ix, world);
            if from_bus == BusId::Player {
                log::debug!(
                    "Passenger connection: chance_percent={percent:.0} outcome=walking from_stop={from_stop:?} to_stop={stop} destination={dest:?} bus_ready={ready}"
                );
            }
            return true;
        }
        if from_bus == BusId::Player {
            log::debug!(
                "Passenger connection: chance_percent={percent:.0} outcome=no_reachable_onward_service from_stop={from_stop:?}"
            );
        }
        false
    }
}

#[cfg(test)]
#[path = "connection_tests.rs"]
mod connection_tests;
