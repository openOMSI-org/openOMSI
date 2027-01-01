//! Wheelchair boarding and alighting where the mod declares how it works: a bay
//! (`{wheelchair}` on a standing `[passpos]`), the dedicated way in and out
//! (`[wheelchair_path]`), and a ramp or lift the mod deploys and reports ready
//! (`[accessible_ramp]`, `PAX_Ramp_Req` / `PAX_Ramp_Ready`, the trigger the mod names).
//! The declaration itself is read where the cabin is put together (`cabin`); this is
//! the passenger's side of it: the state they are in, when they may cross, and the
//! path they walk. An accessible bus with no bay declared keeps the old behaviour (a
//! standing place by a door, the ordinary path network), and a bay with no path keeps
//! the ordinary network to the bay - a declaration only ever narrows the way in, it
//! never strands anybody. See docs/MODDING.md, "Accessible buses".

use super::*;

/// Where a wheelchair user is in getting in or out. Everybody else stays `Idle`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AccessPhase {
    #[default]
    Idle,
    /// At the accessible door, outside, asking for the ramp or lift (`PAX_Ramp_Req`
    /// held, the trigger fired): crosses only with the bus still, the door open and
    /// the ramp reported ready.
    WaitingRampBoard,
    /// Crossing into the bus, along the bay's path where one is declared. The bus
    /// moving or the door shutting mid-crossing stops them where they are until it
    /// is safe again; nobody is teleported.
    CrossingBoard,
    /// Riding in the bay (or the standing place of a bus with no bay declared).
    Riding,
    /// In the bay still, asking for the ramp or lift to get off: they wait there,
    /// not in the aisle, until the bus stands at a stop with the door open and the
    /// ramp ready, and only then walk out.
    WaitingRampAlight,
    /// Crossing out of the bus, along the bay's path reversed where declared.
    CrossingAlight,
}

impl AccessPhase {
    /// Asking for, or crossing on, the ramp or lift: `PAX_Ramp_Req` stands.
    pub fn wants_ramp(self) -> bool {
        matches!(
            self,
            AccessPhase::WaitingRampBoard
                | AccessPhase::CrossingBoard
                | AccessPhase::WaitingRampAlight
                | AccessPhase::CrossingAlight
        )
    }
}

/// Seconds a wheelchair user waits for the ramp at a stop before giving up: boarding,
/// they let the bus go and wait for the next; getting off, they stay aboard and try
/// again at the next stop. Longer than `DOOR_GIVE_UP`: deploying a lift takes time.
pub const RAMP_WAIT_GIVE_UP: f64 = 45.0;
/// How still the bus must stand for a wheelchair user to cross (m/s), ramp or
/// step-free alike.
pub const ACCESS_STILL: f64 = 0.3;
/// The bus moving faster than this mid-crossing stops the crossing where it is (m/s).
pub const CROSSING_STOP_SPEED: f64 = 1.0;

impl PeopleSim {
    /// Whether person `i` is a wheelchair user.
    pub fn wheelchair(&self, i: usize) -> bool {
        self.people[i].carry == Carry::Wheelchair
    }

    /// Somebody put at stop `id` in a wheelchair is there on foot where none of the vehicles
    /// about takes a wheelchair their way: they would wait for good.
    pub(super) fn wheelchair_where_served(&mut self, i: usize, id: i64) {
        if !self.wheelchair(i) || omsi_cfg::flags::OMSI_PAX_CARRY.is_set() {
            return;
        }
        let Some((p, stop)) = self.pax(i).zip(self.stops.get(&id)) else {
            return;
        };
        let termini = p.line.and_then(|k| stop.lines.get(k)).map(|l| &l.1);
        let goes_there = |bn: &BusNow| {
            // (another player's shows no destination here)
            let remote = matches!(bn.id, BusId::Ai(b) if remote_bus_player(b).is_some());
            let Some(termini) = termini.filter(|_| !remote) else {
                return remote || !matches!(bn.takes, Takes::Nobody);
            };
            let shown = bn.terminus.as_deref();
            shown.is_some_and(|t| fit(id, stop, p.dest.as_deref(), termini, t, &bn.takes).is_some())
                || (bn.route.as_ref()).is_some_and(|r| r.takes_waiting_for(termini).is_some())
        };
        if !(self.last_buses.iter()).any(|bn| bn.cabin.accessible && goes_there(bn)) {
            self.people[i].carry = Carry::None;
        }
    }

    /// Queue vehicle triggers for bus `bus`, for the app or the traffic to fire.
    pub(super) fn queue_triggers(&mut self, bus: BusId, triggers: &[String]) {
        for trigger in triggers {
            match bus {
                BusId::Player => {
                    if !self.ramp_request.contains(trigger) {
                        self.ramp_request.push(trigger.clone());
                    }
                }
                BusId::Ai(id) => {
                    let ask = (id, trigger.clone());
                    if !self.ai_ramp_requests.contains(&ask) {
                        self.ai_ramp_requests.push(ask);
                    }
                }
            }
        }
    }

    /// Passenger `i` asks bus `bn` for its ramp or lift: the trigger the mod names
    /// (`[accessible_ramp_trigger]`, else the stock `ramplift_wunsch`) and any
    /// `*_pcd_request` request button it already has, fired by the app at most
    /// once every `PRAM_BUTTON_AGAIN` seconds (the pram button goes with it, as
    /// before, from where it is pressed now). A request button that is also the
    /// declared trigger is fired once, not twice.
    pub(super) fn press_ramp_button(&mut self, i: usize, bn: &BusNow) {
        if !self.wheelchair(i) {
            return;
        }
        let now = self.time;
        let Some(p) = self.pax_mut(i) else { return };
        if now - p.ramp_pressed < belongings::PRAM_BUTTON_AGAIN {
            return;
        }
        p.ramp_pressed = now;
        let triggers = self.ramp_triggers(i, bn);
        self.queue_triggers(bn.id, &triggers);
    }

    /// The bay is reserved: fold the wheelchair area's tip-up seats away with
    /// the `klappsitz*` triggers the mod already has. Best-effort - the mod's
    /// script may keep a seat down (its occupancy guard), and boarding never
    /// waits on it; a bus with no such trigger is simply left as it is.
    pub(super) fn fold_tip_up_seats(&mut self, bn: &BusNow) {
        let triggers = bn.cabin.access_signals.klappsitz_triggers.clone();
        self.queue_triggers(bn.id, &triggers);
    }

    /// A bay for a wheelchair user boarding `bn`, with priority over a pram: a free
    /// bay first; where every bay is taken and one of them by a pram, the pram gives
    /// way - to a free standing place by a door, else to a seat with the pram folded
    /// away - and the bay is the wheelchair user's. A pram still walking to its place
    /// inside is left to settle (the boarding is retried while the bus stands at the
    /// stop), and where the bus has nowhere at all for the pram to go, nobody is put
    /// off on the street: the wheelchair user waits for the next accessible bus, as
    /// with a bay taken by another wheelchair. None: no bay for them on this bus.
    pub(super) fn reserve_bay_priority(&mut self, bn: &BusNow, off: &[bool]) -> Option<usize> {
        if let Some(k) = self.reserve_bay(bn.id, &bn.cabin.seats, off) {
            return Some(k);
        }
        // who holds a bay with a pram, settled in it or still on the way to the bus
        let holder = (0..self.people.len()).find(|&j| {
            self.people[j].carry == Carry::Pram
                && self.pax(j).is_some_and(|p| {
                    p.seat
                        .is_some_and(|k| bn.cabin.seats.get(k).is_some_and(|s| s.wheelchair))
                        && ((p.inside == Some(bn.id) && p.task == Task::SittingInBus)
                            || (p.inside.is_none()
                                && p.bus == Some(bn.id)
                                && p.task == Task::WalkingToBus))
                })
        })?;
        let bay = self.pax(holder).unwrap().seat.unwrap();
        // somewhere for the pram to go: standing by a door, else seated, folded away
        let pram_off = super::belongings::off_for_pram(&bn.cabin.seats, off);
        let away = self
            .reserve_room(Carry::Pram, bn.id, &bn.cabin.seats, off, &bn.cabin)
            .or_else(|| self.reserve_sitting(bn.id, &bn.cabin.seats, &pram_off))?;
        if !bn.cabin.seats[away].seated && bn.cabin.seats[away].wheelchair {
            // (reserve_sitting never takes a bay; this is only belt and braces)
            self.free_seat(bn.id, away);
            return None;
        }
        self.free_seat(bn.id, bay);
        self.move_to_place(holder, away, bn);
        self.reserve_bay(bn.id, &bn.cabin.seats, off)
    }

    /// Passenger `i` of `bn` gives their place up for `away`, already reserved: one
    /// inside walks there along the paths, as boarding does (nobody is teleported);
    /// one still on the way to the bus takes it when they board.
    pub(super) fn move_to_place(&mut self, i: usize, away: usize, bn: &BusNow) {
        let inside = self.pax(i).unwrap().inside == Some(bn.id);
        let p = self.pax_mut(i).unwrap();
        p.seat = Some(away);
        if !inside {
            return;
        }
        p.task = Task::InBusToPlace;
        p.st = 5;
        p.pax_state = 1.0;
        p.ticket = TICKET_NONE;
        p.pt = bn.cabin.omsi_nearest(
            p.pos.as_vec3(),
            &bn.cabin.all_points(),
            false,
            false,
            None,
            None,
        );
        self.route_to_place(i, bn);
    }

    /// Timetable buses whose rider asked for the ramp or lift, and the trigger each
    /// mod names, for the traffic to fire.
    pub fn take_ai_ramp_requests(&mut self) -> Vec<(u64, String)> {
        std::mem::take(&mut self.ai_ramp_requests)
    }

    /// Whether somebody waits for, or crosses on, bus `bn`'s ramp or lift this frame
    /// (`PAX_Ramp_Req`): only a ramp/lift bus is asked, and only while they wait or
    /// cross, so the script can stow it once they are in the bay or out.
    pub fn ramp_wanted(&self, bn: &BusNow) -> bool {
        bn.cabin.ramp_mode.needs_ready()
            && self.people.iter().any(|p| match &p.state {
                State::Pax(x) => {
                    (x.bus == Some(bn.id) || x.inside == Some(bn.id)) && x.access_phase.wants_ramp()
                }
                _ => false,
            })
    }

    /// The door point passenger `i` crosses bus `bn` by: the one they
    /// boarded by, kept for the ride, else the cabin's accessible door
    /// for their place. One door and one system, both ways.
    pub fn access_door_point_of(&self, i: usize, bn: &BusNow) -> Option<usize> {
        let p = self.pax(i).unwrap();
        p.access_door_point
            .or_else(|| bn.cabin.accessible_door_point(p.seat))
    }

    /// Whether wheelchair user `i` may cross into bus `bn` now: the bus
    /// still, the accessible door open, and the chosen system ready by
    /// its own state - a lift fully out and down (or flush), a ramp
    /// reported ready, step-free the still bus and open door alone. The
    /// other system's state (the middle ramp standing open on a lift
    /// bus, the lift down on a ramp bus) counts for nothing here.
    pub fn access_board_ready(&self, i: usize, bn: &BusNow) -> bool {
        use super::access_signals::LiftAt;
        let ready = match self.crossing_system_of(i, bn) {
            RampMode::Lift => match bn.lift_at {
                Some(at) => matches!(at, LiftAt::Down | LiftAt::Flush),
                None => bn.ramp_ready,
            },
            RampMode::Ramp | RampMode::StepFree => self.ramp_ready_for(i, bn),
        };
        bn.speed.abs() < ACCESS_STILL
            && self.access_door_open(i, bn)
            && ready
            && !self.wheelchair_on_the_way(i, bn)
            && self.wheelchairs_ahead(i, bn).next().is_none()
            && !(self.access_door_point_of(i, bn)).is_some_and(|p| self.leaving_by(p, bn))
    }

    /// Whether they may cross out of it now, by the same door and system
    /// in reverse: a lift fully out and up (or flush), not down - down
    /// is where boarding crosses onto it, and the platform then carries
    /// them down (see `crossing_held`).
    pub fn access_alight_ready(&self, i: usize, bn: &BusNow) -> bool {
        use super::access_signals::LiftAt;
        let ready = match self.crossing_system_of(i, bn) {
            RampMode::Lift => match bn.lift_at {
                Some(at) => matches!(at, LiftAt::Up | LiftAt::Flush),
                None => bn.ramp_ready,
            },
            RampMode::Ramp | RampMode::StepFree => self.ramp_ready_for(i, bn),
        };
        bn.speed.abs() < ACCESS_STILL
            && self.access_door_open(i, bn)
            && ready
            && !self.wheelchair_on_the_way(i, bn)
    }

    /// The accessible door of passenger `i` on bus `bn` stands open: the
    /// doorway at their door point, read in whichever list the cabin
    /// declares it (entry, exit, or both - the stock MAN's front lift
    /// door is an entry only, and alighting waits on it, not on the
    /// middle exit). Either leaf of that doorway open is the door open:
    /// the stock MAN's front leaves have a button each, and the lift
    /// stands between them, nearest the rear leaf's point - opening
    /// only the front leaf is opening the lift door. No door point
    /// known: the doorway they are headed for.
    pub fn access_door_open(&self, i: usize, bn: &BusNow) -> bool {
        match self.access_door_point_of(i, bn) {
            Some(point) => door_point_open(bn, point),
            None => {
                let p = self.pax(i).unwrap();
                p.access_door
                    .or(p.door)
                    .and_then(|d| {
                        bn.cabin
                            .entries
                            .get(d)
                            .or_else(|| bn.cabin.exits.get(d))
                            .and_then(|d| d.point)
                    })
                    .is_some_and(|point| door_point_open(bn, point))
            }
        }
    }

    /// Ask bus `bn` to open the accessible door of passenger `i`: the
    /// request of whichever list declares that doorway (both leaves,
    /// where both are declared), so a front entry-only lift door is
    /// asked as an entry even while alighting by it.
    pub fn request_access_door(&mut self, i: usize, bn: &BusNow) {
        let Some(point) = self.access_door_point_of(i, bn) else {
            return;
        };
        if let Some((entry, exit)) = self.pax_req.get_mut(&bn.id) {
            for (k, d) in bn.cabin.entries.iter().enumerate() {
                if super::entry_doors::in_doorway(bn, point, d) {
                    if let Some(r) = entry.get_mut(k) {
                        *r = true;
                    }
                }
            }
            for (k, d) in bn.cabin.exits.iter().enumerate() {
                if super::entry_doors::in_doorway(bn, point, d) {
                    if let Some(r) = exit.get_mut(k) {
                        *r = true;
                    }
                }
            }
        }
    }

    /// The path point of the entry of bus `bn` kept for a wheelchair user now (`door_kept`):
    /// whoever comes after them waits or takes another door. None where that door is no entry.
    pub fn access_entry_busy(&self, bn: &BusNow) -> Option<usize> {
        let (point, _) = self.door_kept(bn)?;
        let entry = bn.cabin.entries.iter().any(|d| d.point == Some(point));
        entry.then_some(point)
    }

    /// The path point of the exit a wheelchair user is crossing by, in or out: nobody else
    /// gets off through that door then (while one still waits outside, whoever gets off goes
    /// first). None where the boarding door is entry-only (the stock MAN's front lift door):
    /// no exit is kept clear for it, and in particular not the middle ramp door.
    pub fn access_exit_busy(&self, bn: &BusNow) -> Option<usize> {
        let (point, who) = self.door_kept(bn)?;
        self.pax(who)?.inside?;
        let exit = bn.cabin.exits.iter().any(|d| d.point == Some(point));
        exit.then_some(point)
    }

    /// Fill passenger `i`'s waypoints from their place's `[wheelchair_path]` - door
    /// to bay boarding, reversed getting off - and aim them at its first point.
    /// False where the place has no checked path: the ordinary network it is.
    pub fn fill_access_path(&mut self, i: usize, bn: &BusNow, alighting: bool) -> bool {
        let Some(seat) = self.pax(i).unwrap().seat else {
            return false;
        };
        let Some(path) = bn.cabin.bay_path(seat) else {
            return false;
        };
        let mut points = path.points.clone();
        if alighting {
            points.reverse();
        }
        let p = self.pax_mut(i).unwrap();
        p.pt = points.first().copied();
        p.pt_target = points.last().copied();
        p.access_path = points.into_iter().skip(1).collect();
        p.access_step = 0;
        p.short = false;
        p.st = 5;
        true
    }

    /// On the way to the door (`Task::WalkingToBus` set up): ask for the ramp
    /// already, deploying it takes longer than walking up.
    pub(super) fn access_start_boarding(
        &mut self,
        i: usize,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
    ) {
        if !self.wheelchair(i) {
            return;
        }
        let bn = self
            .pax(i)
            .unwrap()
            .bus
            .and_then(|b| bus_ix.get(&b).map(|k| &buses[*k]));
        if let Some(bn) = bn {
            // the bay is reserved by now: fold its tip-up seats away
            if self
                .pax(i)
                .unwrap()
                .seat
                .is_some_and(|k| bn.cabin.seats[k].wheelchair)
            {
                self.fold_tip_up_seats(bn);
            }
            if bn.cabin.ramp_mode.needs_ready() {
                self.press_ramp_button(i, bn);
            }
        }
        let point = bn.and_then(|bn| {
            if bn.cabin.access_signals.picks_door() {
                // a ramp at each side: the one at the side boarded by
                self.pick_ramp_door(i, bn);
                self.access_door_point_of(i, bn)
            } else {
                bn.cabin.accessible_door_point(self.pax(i).unwrap().seat)
            }
        });
        let p = self.pax_mut(i).unwrap();
        p.access_phase = AccessPhase::WaitingRampBoard;
        p.access_since = None;
        p.access_turn = false;
        p.access_door = p.door;
        // the door they board by, kept for the ride out again
        p.access_door_point = point;
    }

    /// At the accessible door: the ramp wait counts from here, and the ask is
    /// repeated (throttled in `press_ramp_button`).
    pub(super) fn access_at_door(&mut self, i: usize, bn: &BusNow) {
        if !self.wheelchair(i) {
            return;
        }
        let now = self.time;
        // (their wait for the ramp starts over once whoever is on it is through)
        let taken = self.wheelchair_on_the_way(i, bn);
        let p = self.pax_mut(i).unwrap();
        if p.access_phase == AccessPhase::WaitingRampBoard && (p.access_since.is_none() || taken) {
            p.access_since = Some(now);
        }
        if bn.cabin.ramp_mode.needs_ready() {
            self.press_ramp_button(i, bn);
        }
    }

    /// The ramp to board never came (`RAMP_WAIT_GIVE_UP` at the door): the bay is
    /// given back and they wait at the stop for the next accessible bus, this one
    /// shunned until its ramp is out or it opens its doors anew. True where that happened.
    pub(super) fn access_board_give_up(
        &mut self,
        i: usize,
        bn: &BusNow,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
        world: &dyn World,
    ) -> bool {
        let p = self.pax(i).unwrap().clone();
        if p.access_phase != AccessPhase::WaitingRampBoard
            || !p
                .access_since
                .is_some_and(|since| self.time - since > RAMP_WAIT_GIVE_UP)
        {
            return false;
        }
        if let Some(k) = p.seat {
            self.free_seat(bn.id, k);
        }
        let pp = self.pax_mut(i).unwrap();
        pp.seat = None;
        pp.door_since = None;
        pp.shunned = Some(bn.id);
        pp.shunned_open = bn.entry_open.iter().any(|o| *o);
        if super::debug_pax() {
            log::info!(
                "t={:.1} pax {} gives up waiting for the ramp of {:?}",
                self.time,
                self.people[i].label(),
                bn.id
            );
        }
        self.set_task(i, Task::WalkingToBusstop, buses, bus_ix, world);
        true
    }

    /// Waiting in the bay for the ramp to get off (`Task::InBusToExit`): only with
    /// the bus still at a stop, the accessible door open and the ramp ready do they
    /// cross out, along the bay's path reversed where one is declared. The wait
    /// counts from the bus standing at a stop; past `RAMP_WAIT_GIVE_UP` they stay
    /// aboard and try at the next stop, never down without the ramp. True where
    /// the frame is theirs (waiting, crossing started, or given up).
    pub(super) fn access_alight_wait(
        &mut self,
        i: usize,
        bn: &BusNow,
        reg: &BusAtStops,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
        world: &dyn World,
    ) -> bool {
        let p = self.pax(i).unwrap().clone();
        if p.access_phase != AccessPhase::WaitingRampAlight {
            return false;
        }
        let b = bn.id;
        // a ramp at each side: the one at the door this stop opens
        self.pick_ramp_door(i, bn);
        if p.access_since.is_some() && self.wheelchair_on_the_way(i, bn) {
            self.pax_mut(i).unwrap().access_since = Some(self.time);
        }
        let p = self.pax(i).unwrap().clone();
        if p.access_since.is_none() && bn.speed.abs() < ACCESS_STILL && reg.next.is_some() {
            let now = self.time;
            self.pax_mut(i).unwrap().access_since = Some(now);
            self.press_pram_button(i, b);
            if bn.cabin.ramp_mode.needs_ready() {
                self.press_ramp_button(i, bn);
            }
        }
        if p.access_since
            .is_some_and(|since| self.time - since > RAMP_WAIT_GIVE_UP)
        {
            let pp = self.pax_mut(i).unwrap();
            pp.access_hold = true;
            pp.access_since = None;
            if super::debug_pax() {
                log::info!(
                    "t={:.1} pax {} stays aboard: no ramp to get off {:?}",
                    self.time,
                    self.people[i].label(),
                    bn.id
                );
            }
            self.set_task(i, Task::SittingInBus, buses, bus_ix, world);
            return true;
        }
        if reg.next.is_some() && self.access_alight_ready(i, bn) {
            let on_path = self.fill_access_path(i, bn, true);
            self.way_out(i, bn, world);
            let pp = self.pax_mut(i).unwrap();
            pp.access_phase = AccessPhase::CrossingAlight;
            pp.access_since = None;
            pp.access_door = pp.door;
            pp.pax_state = 1.0;
            if !on_path {
                pp.st = 5;
            }
            if let Some(k) = pp.seat.take() {
                self.free_seat(b, k);
            }
            return true;
        }
        // still waiting: ask for the door, and hold the bus (the task does)
        if bn.speed.abs() < 1.0 {
            self.press_pram_button(i, b);
            if bn.cabin.ramp_mode.needs_ready() {
                self.press_ramp_button(i, bn);
            }
        }
        if bn.id == BusId::Player {
            self.stop_request = true;
        }
        self.request_access_door(i, bn);
        true
    }
}

/// The point `busy` of a door kept for a wheelchair user, where `doors` have another one to
/// go to (the wings of a double door may share a point).
pub(super) fn kept_clear(doors: &[Door], busy: Option<usize>) -> Option<usize> {
    busy.filter(|_| doors.iter().any(|d| d.point.is_some() && d.point != busy))
}

impl Pax {
    /// Whether they still let `bn` go, which they gave up on: until its ramp or lift is out or
    /// it opens its doors anew.
    pub(super) fn still_shuns(&mut self, bn: &BusNow) -> bool {
        if self.shunned != Some(bn.id) {
            return false;
        }
        let open = bn.entry_open.iter().any(|o| *o);
        self.shunned_open &= open;
        let offered = bn.ramp_ready || bn.ramp_doors_ready.contains(&true);
        let still = !open || (self.shunned_open && !offered);
        if !still {
            (self.shunned, self.shunned_open) = (None, false);
        }
        still
    }
}

/// Forget the accessible crossing: back to an ordinary passenger of the bus, or of
/// the stop where they wait again.
pub fn access_reset(p: &mut Pax) {
    p.access_phase = AccessPhase::Idle;
    p.access_since = None;
    p.access_turn = false;
    p.access_door = None;
    p.access_door_point = None;
    p.access_path.clear();
    p.access_step = 0;
    p.access_anchor = None;
    p.access_via.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::people::pax_stops::brt_tests::setup;

    /// The setup bus with a bay at seat 1 and a checked path to it, as `load_train`
    /// would leave them: entry/exit 1 is the accessible door (path point 1).
    fn bay_bus(name: &str) -> (PeopleSim, BusNow) {
        let (h, mut bus) = setup(name, None);
        let cabin = Arc::get_mut(&mut bus.cabin).unwrap();
        cabin.accessible = true;
        let mut bay = cabin.seats[0].clone();
        bay.seated = false;
        bay.height = 0.0;
        bay.wheelchair = true;
        cabin.seats.push(bay);
        cabin.wheelchair_paths.push(WheelchairPath {
            bay: 1,
            points: vec![1, 3, 4],
            entry: Some(1),
            exit: Some(1),
        });
        (h, bus)
    }

    #[test]
    fn the_bay_path_is_walked_in_and_reversed_out() {
        let (mut h, bus) = bay_bus("access-path");
        h.pax_mut(0).unwrap().seat = Some(1);
        assert!(h.fill_access_path(0, &bus, false));
        let p = h.pax(0).unwrap();
        assert_eq!(p.pt, Some(1));
        assert_eq!(p.access_path, [3, 4]);
        assert_eq!(p.pt_target, Some(4));
        assert!(h.fill_access_path(0, &bus, true));
        let p = h.pax(0).unwrap();
        assert_eq!(p.pt, Some(4));
        assert_eq!(p.access_path, [3, 1]);
        assert_eq!(p.pt_target, Some(1));
        // a place with no path declared keeps the ordinary network
        h.pax_mut(0).unwrap().seat = Some(0);
        assert!(!h.fill_access_path(0, &bus, false));
    }

    #[test]
    fn crossing_waits_for_still_open_and_ready() {
        let (mut h, mut bus) = bay_bus("access-gate");
        h.people[0].carry = Carry::Wheelchair;
        {
            let p = h.pax_mut(0).unwrap();
            p.seat = Some(1);
            p.access_door = Some(1);
            p.access_phase = AccessPhase::WaitingRampBoard;
        }
        // shut door, ramp not ready, bus still: no crossing
        assert!(!h.access_board_ready(0, &bus));
        bus.entry_open[1] = true;
        bus.ramp_ready = false;
        assert!(!h.access_board_ready(0, &bus), "the ramp is not ready");
        bus.ramp_ready = true;
        assert!(h.access_board_ready(0, &bus));
        bus.speed = 0.5;
        assert!(!h.access_board_ready(0, &bus), "the bus is still rolling");
        bus.speed = 0.0;
        // the request stands while they wait, on a ramp bus only
        Arc::get_mut(&mut bus.cabin).unwrap().ramp_mode = RampMode::Ramp;
        h.pax_mut(0).unwrap().bus = Some(bus.id);
        assert!(h.ramp_wanted(&bus));
        h.pax_mut(0).unwrap().access_phase = AccessPhase::Riding;
        assert!(!h.ramp_wanted(&bus), "in the bay, the ramp may stow");
    }

    #[test]
    fn the_platform_carries_its_offset() {
        let anchor = Mat4::from_translation(Vec3::new(1.0, -2.0, 0.4)) * Mat4::from_rotation_z(0.5);
        let standing = Vec3::new(1.2, -1.8, 0.4);
        let offset = anchor_offset(anchor, standing);
        assert!(anchored_pos(anchor, offset).distance(standing) < 1e-5);
        // the platform rises 0.35 m and turns: the offset rises and turns with it
        let risen = Mat4::from_translation(Vec3::new(1.0, -2.0, 0.75)) * Mat4::from_rotation_z(0.9);
        let carried = anchored_pos(risen, offset);
        assert!((carried.z - 0.75).abs() < 1e-5);
    }

    #[test]
    fn a_crossing_stops_where_it_is() {
        let (mut h, mut bus) = bay_bus("access-held");
        {
            let p = h.pax_mut(0).unwrap();
            p.access_phase = AccessPhase::CrossingBoard;
            p.access_door = Some(1);
        }
        bus.entry_open[1] = true;
        assert!(!crossing_held(h.pax(0).unwrap(), &bus));
        bus.speed = 2.0;
        assert!(crossing_held(h.pax(0).unwrap(), &bus), "the bus moved");
        bus.speed = 0.0;
        bus.entry_open[1] = false;
        assert!(crossing_held(h.pax(0).unwrap(), &bus), "the door shut");
    }

    #[test]
    fn a_lift_crossing_waits_on_the_platform_and_alights_by_its_door() {
        use super::super::access_signals::LiftAt;
        let (mut h, mut bus) = bay_bus("access-lift");
        h.people[0].carry = Carry::Wheelchair;
        Arc::get_mut(&mut bus.cabin).unwrap().ramp_mode = RampMode::Lift;
        bus.entry_open[1] = true;
        bus.exit_open[1] = true;
        let door_inside = bus.cabin.entries[1].inside;
        {
            let p = h.pax_mut(0).unwrap();
            p.seat = Some(1);
            p.access_door = Some(1);
            p.door = Some(1);
            p.pos = door_inside.as_dvec3();
            p.access_phase = AccessPhase::CrossingBoard;
            p.bus = Some(bus.id);
        }
        // platform still travelling: held on it, and the door is busy
        bus.lift_at = Some(LiftAt::Moving);
        assert!(crossing_held(h.pax(0).unwrap(), &bus), "in transit");
        assert_eq!(h.access_entry_busy(&bus), Some(1));
        bus.lift_at = Some(LiftAt::Down);
        assert!(
            crossing_held(h.pax(0).unwrap(), &bus),
            "down is not the floor"
        );
        bus.lift_at = Some(LiftAt::Up);
        assert!(!crossing_held(h.pax(0).unwrap(), &bus), "up: cross in");
        // alighting waits for the platform up, then is held until down
        h.pax_mut(0).unwrap().access_phase = AccessPhase::WaitingRampAlight;
        bus.lift_at = Some(LiftAt::Down);
        assert!(!h.access_alight_ready(0, &bus), "down is for boarding");
        bus.lift_at = Some(LiftAt::Up);
        assert!(h.access_alight_ready(0, &bus));
        h.pax_mut(0).unwrap().access_phase = AccessPhase::CrossingAlight;
        bus.lift_at = Some(LiftAt::Moving);
        assert!(crossing_held(h.pax(0).unwrap(), &bus), "carried down");
        bus.lift_at = Some(LiftAt::Down);
        assert!(!crossing_held(h.pax(0).unwrap(), &bus), "down: cross off");
        // done crossing: the door is free again
        h.pax_mut(0).unwrap().access_phase = AccessPhase::Idle;
        assert_eq!(h.access_entry_busy(&bus), None);
    }

    #[test]
    fn without_a_bay_the_lift_door_is_the_exit_not_the_nearest_stairs() {
        let (_h, mut bus) = bay_bus("access-exit");
        let cabin = Arc::get_mut(&mut bus.cabin).unwrap();
        cabin.wheelchair_paths.clear();
        cabin.access_entry = Some(1);
        cabin.access_exit = Some(1);
        assert_eq!(cabin.accessible_entry(None), Some(1));
        assert_eq!(cabin.accessible_exit(None), Some(1));
        assert_eq!(cabin.accessible_exit(Some(1)), Some(1));
    }

    #[test]
    fn the_bay_is_only_for_a_wheelchair() {
        let (mut h, mut bus) = bay_bus("access-reserve");
        // a standing place beside the bay, the seat already taken
        let cabin = Arc::get_mut(&mut bus.cabin).unwrap();
        let mut standing = cabin.seats[1].clone();
        standing.wheelchair = false;
        cabin.seats.push(standing);
        let places = bus.cabin.seats.clone();
        h.seats.insert(bus.id, vec![true, false, false]);
        // no ordinary reservation takes the bay: not a place, not room by a door
        // (a pram boarding reserves the bay itself, below)
        assert_eq!(h.reserve_place(bus.id, &places, &[]), Some(2));
        assert_eq!(
            h.reserve_room(Carry::Pram, bus.id, &places, &[], &bus.cabin),
            None
        );
        assert_eq!(
            h.reserve_by_a_door(bus.id, &places, &[], &bus.cabin.exits),
            None
        );
        // the wheelchair user takes the bay, and a second one finds none - the
        // standing place is not theirs to fall back on
        assert_eq!(h.reserve_bay(bus.id, &places, &[]), Some(1));
        assert_eq!(h.reserve_bay(bus.id, &places, &[]), None);
        h.free_seat(bus.id, 1);
        assert_eq!(h.reserve_bay(bus.id, &places, &[]), Some(1));
    }

    /// The bay bus with a standing place beside the bay (seat 2): seat 0 seated,
    /// seat 1 the bay, seat 2 standing.
    fn bay_and_standing(name: &str) -> (PeopleSim, BusNow) {
        let (h, mut bus) = bay_bus(name);
        let cabin = Arc::get_mut(&mut bus.cabin).unwrap();
        let mut standing = cabin.seats[1].clone();
        standing.wheelchair = false;
        standing.pos.x = 0.8;
        cabin.seats.push(standing);
        (h, bus)
    }

    /// Person 0 riding in the bay with a pram, settled.
    fn pram_in_the_bay(h: &mut PeopleSim, bus: &BusNow) {
        h.people[0].carry = Carry::Pram;
        let p = h.pax_mut(0).unwrap();
        p.inside = Some(bus.id);
        p.bus = Some(bus.id);
        p.seat = Some(1);
        p.task = Task::SittingInBus;
    }

    #[test]
    fn a_pram_rides_in_the_bay_until_a_wheelchair_needs_it() {
        let (mut h, bus) = bay_and_standing("access-pram-bay");
        // boarding with a pram reserves the declared bay, as `pax_task` does
        h.seats.insert(bus.id, vec![true, false, false]);
        assert_eq!(
            h.reserve_bay(bus.id, &bus.cabin.seats.clone(), &[]),
            Some(1),
            "the pram takes the bay"
        );
        pram_in_the_bay(&mut h, &bus);
        // a wheelchair user boarding has priority: the pram gives way to the
        // standing place and walks there, the bay is the wheelchair user's
        assert_eq!(h.reserve_bay_priority(&bus, &[]), Some(1));
        let p = h.pax(0).unwrap();
        assert_eq!(p.seat, Some(2), "the pram moved to the standing place");
        assert_eq!(p.task, Task::InBusToPlace, "and walks there");
        assert_eq!(h.seats[&bus.id], [true, true, true]);
        // a second wheelchair user finds the bay taken by the first: no eviction
        assert_eq!(h.reserve_bay_priority(&bus, &[]), None);
    }

    #[test]
    fn a_pram_gives_way_to_a_seat_or_keeps_the_bay_on_a_full_bus() {
        // no standing place, a seat free: the pram user sits, pram folded away
        let (mut h, bus) = bay_bus("access-pram-seat");
        h.seats.insert(bus.id, vec![false, true]);
        pram_in_the_bay(&mut h, &bus);
        assert_eq!(h.reserve_bay_priority(&bus, &[]), Some(1));
        assert_eq!(h.pax(0).unwrap().seat, Some(0));
        // nowhere at all to go: nobody is put off on the street, the wheelchair
        // user waits for the next accessible bus and the pram keeps the bay
        let (mut h, bus) = bay_bus("access-pram-full");
        h.seats.insert(bus.id, vec![true, true]);
        pram_in_the_bay(&mut h, &bus);
        assert_eq!(h.reserve_bay_priority(&bus, &[]), None);
        let p = h.pax(0).unwrap();
        assert_eq!(p.seat, Some(1));
        assert_eq!(p.task, Task::SittingInBus);
    }

    #[test]
    fn a_rollator_sits_folded_and_never_takes_the_bay() {
        let (mut h, bus) = bay_and_standing("access-rollator");
        let places = bus.cabin.seats.clone();
        // a seat first, with the rollator folded away beside them...
        h.seats.insert(bus.id, vec![false, false, false]);
        assert_eq!(h.reserve_sitting(bus.id, &places, &[]), Some(0));
        // ...a standing place only where no seat is free...
        assert_eq!(h.reserve_sitting(bus.id, &places, &[]), Some(2));
        // ...and never the bay, however free it stands
        assert_eq!(h.reserve_sitting(bus.id, &places, &[]), None);
        assert!(!Carry::Rollator.needs_space(), "no room by a door either");
    }

    #[test]
    fn no_bay_declared_keeps_the_standing_place_by_a_door() {
        let (mut h, mut bus) = setup("access-fallback", None);
        let cabin = Arc::get_mut(&mut bus.cabin).unwrap();
        cabin.accessible = true;
        let mut standing = cabin.seats[0].clone();
        standing.seated = false;
        standing.height = 0.0;
        standing.pos.x = 0.8;
        cabin.seats.push(standing);
        assert!(!bus.cabin.has_bay());
        // a pram likewise keeps the standing place by a door, no bay to ride in
        assert_eq!(
            h.reserve_room(
                Carry::Pram,
                bus.id,
                &bus.cabin.seats.clone(),
                &[],
                &bus.cabin
            ),
            Some(1)
        );
        h.free_seat(bus.id, 1);
        assert_eq!(
            h.reserve_room(
                Carry::Wheelchair,
                bus.id,
                &bus.cabin.seats.clone(),
                &[],
                &bus.cabin
            ),
            Some(1),
            "the old behaviour on an accessible bus with no bay"
        );
    }

    /// A wheelchair user at the accessible door of a ramp bus, bay reserved.
    fn at_the_door(name: &str) -> (PeopleSim, BusNow) {
        let (mut h, mut bus) = bay_bus(name);
        Arc::get_mut(&mut bus.cabin).unwrap().ramp_mode = RampMode::Ramp;
        bus.entry_open[1] = true;
        bus.ramp_ready = false;
        h.people[0].carry = Carry::Wheelchair;
        h.seats.insert(bus.id, vec![false, true]);
        h.stops.get_mut(&42).unwrap().buses = vec![(bus.id, true)];
        {
            let p = h.pax_mut(0).unwrap();
            p.task = Task::WalkingToBus;
            p.st = 3;
            p.door = Some(1);
            p.seat = Some(1);
            p.access_phase = AccessPhase::WaitingRampBoard;
            p.access_door = Some(1);
        }
        (h, bus)
    }

    fn step(h: &mut PeopleSim, bus: &BusNow) {
        let ix = [(bus.id, 0)].into_iter().collect();
        let world = crate::world_data::WorldData::default();
        h.pax_task(
            0,
            0.1,
            &world,
            std::slice::from_ref(bus),
            &ix,
            &HashMap::new(),
            None,
            &mut false,
            &mut Vec::new(),
        );
    }

    #[test]
    fn no_ramp_ready_no_boarding_until_it_is() {
        let (mut h, mut bus) = at_the_door("access-board-gate");
        step(&mut h, &bus);
        assert_eq!(h.pax(0).unwrap().task, Task::WalkingToBus);
        assert!(h.pax(0).unwrap().short, "held short of the door");
        assert_eq!(h.ai_ramp_requests, [(3, "ramplift_wunsch".to_string())]);
        // they wait clear of the ramp, and go to its foot once it is out
        step(&mut h, &bus);
        let waits = h.pax(0).unwrap().target.x.abs();
        bus.ramp_ready = true;
        step(&mut h, &bus);
        assert!(h.pax(0).unwrap().target.x.abs() + 1.0 < waits);
        h.pax_mut(0).unwrap().st = 3;
        step(&mut h, &bus);
        let p = h.pax(0).unwrap();
        assert_eq!(p.task, Task::InBusToPlace);
        assert_eq!(p.access_phase, AccessPhase::CrossingBoard);
        assert_eq!(p.access_via.len(), 1, "over the middle of the doorway");
        assert_eq!(p.pt, Some(3), "in along the declared path");
        assert_eq!(p.access_path, [4]);
    }

    #[test]
    fn the_request_button_the_mod_has_is_pressed_too() {
        let (mut h, mut bus) = at_the_door("access-pcd");
        Arc::get_mut(&mut bus.cabin)
            .unwrap()
            .access_signals
            .pcd_triggers = vec!["vip6_pcd_request".to_string()];
        step(&mut h, &bus);
        assert_eq!(
            h.ai_ramp_requests,
            [
                (3, "ramplift_wunsch".to_string()),
                (3, "vip6_pcd_request".to_string())
            ],
            "the declared trigger and the mod's own request button"
        );
        // throttled with the ask: asking again inside the window fires neither
        h.ai_ramp_requests.clear();
        step(&mut h, &bus);
        assert!(h.ai_ramp_requests.is_empty());
        // a request button that is the declared trigger is fired once
        let (mut h, mut bus) = at_the_door("access-pcd-declared");
        let cabin = Arc::get_mut(&mut bus.cabin).unwrap();
        cabin.ramp_trigger = "vip6_pcd_request".to_string();
        cabin.access_signals.pcd_triggers = vec!["vip6_pcd_request".to_string()];
        step(&mut h, &bus);
        assert_eq!(h.ai_ramp_requests, [(3, "vip6_pcd_request".to_string())]);
    }

    #[test]
    fn reserving_the_bay_folds_the_tip_up_seats() {
        let (mut h, mut bus) = bay_bus("access-klappsitz");
        Arc::get_mut(&mut bus.cabin)
            .unwrap()
            .access_signals
            .klappsitz_triggers = vec!["klappsitzL1".to_string(), "klappsitzR1".to_string()];
        h.fold_tip_up_seats(&bus);
        assert_eq!(
            h.ai_ramp_requests,
            [
                (3, "klappsitzL1".to_string()),
                (3, "klappsitzR1".to_string())
            ]
        );
        // no such trigger on the bus: nothing queued, boarding unaffected
        let (mut h, bus) = bay_bus("access-no-klappsitz");
        h.fold_tip_up_seats(&bus);
        assert!(h.ai_ramp_requests.is_empty());
    }

    #[test]
    fn weak_signals_alone_never_board_a_wheelchair() {
        // geometry, a request button and tip-up seats, but no complete
        // system and no [accessible] declared: the bus is let go, and the
        // signs earn the warning instead
        let (mut h, mut bus) = at_the_door("access-undeclared");
        let cabin = Arc::get_mut(&mut bus.cabin).unwrap();
        cabin.accessible = false;
        cabin.access_signals.pcd_triggers = vec!["vip6_pcd_request".to_string()];
        cabin.access_signals.klappsitz_triggers = vec!["klappsitzL1".to_string()];
        cabin.access_signals.strong = vec![
            "ramp or lift geometry",
            "a wheelchair request button (*_pcd_request)",
        ];
        bus.ramp_ready = true;
        assert!(!bus.cabin.accessible);
        assert!(bus.cabin.access_signals.warn_undeclared(None));
        // the place gate in `pax_task` reads `accessible`, not the signals:
        // offered this bus, no place is reserved and they do not board
        h.seats.insert(bus.id, vec![false, false]);
        {
            let p = h.pax_mut(0).unwrap();
            p.task = Task::ToBus;
            p.seat = None;
            p.access_phase = AccessPhase::Idle;
        }
        step(&mut h, &bus);
        assert_eq!(
            h.pax(0).unwrap().seat,
            None,
            "no declaration and no complete system, no boarding"
        );
        assert_ne!(h.pax(0).unwrap().task, Task::WalkingToBus);
    }

    #[test]
    fn a_complete_stock_system_is_recognised_without_a_declaration() {
        use super::access_signals::{AccessSignals, CompleteSystem};
        // the stock MAN: ramplift.osc, its trigger, ramp_pos written - no
        // [accessible] in the .bus, and none needed
        let (mut h, mut bus) = at_the_door("access-recognised");
        let cabin = Arc::get_mut(&mut bus.cabin).unwrap();
        cabin.accessible = false;
        cabin.ramp_mode = RampMode::StepFree;
        let signals = AccessSignals {
            strong: vec!["the stock ramplift.osc"],
            complete: Some(CompleteSystem::StockRamp),
            ..Default::default()
        };
        cabin.apply_access_signals(signals, None, false, "EN92.bus");
        assert!(bus.cabin.accessible, "recognised by its working ramp");
        assert_eq!(bus.cabin.ramp_mode, RampMode::Ramp, "mode inferred");
        assert!(!bus.cabin.access_signals.warn_undeclared(None));
        // and they board once the ramp reports ready, as on a declared bus
        bus.ramp_ready = true;
        step(&mut h, &bus);
        assert_eq!(h.pax(0).unwrap().task, Task::InBusToPlace);
    }

    #[test]
    fn an_explicit_zero_wins_over_a_complete_system() {
        use super::access_signals::{AccessSignals, CompleteSystem};
        let (_h, mut bus) = at_the_door("access-zero-wins");
        let cabin = Arc::get_mut(&mut bus.cabin).unwrap();
        cabin.accessible = false;
        let signals = AccessSignals {
            strong: vec!["the stock ramplift.osc"],
            complete: Some(CompleteSystem::StockLift),
            ..Default::default()
        };
        cabin.apply_access_signals(signals, Some(false), false, "EN92.bus");
        assert!(!bus.cabin.accessible, "[accessible] 0 is the author's word");
        assert!(!bus.cabin.access_signals.warn_undeclared(Some(false)));
    }

    #[test]
    fn a_step_free_bus_boards_without_a_ramp_report() {
        let (mut h, mut bus) = at_the_door("access-stepfree");
        // step-free needs no report: gathering leaves `ramp_ready` standing true
        Arc::get_mut(&mut bus.cabin).unwrap().ramp_mode = RampMode::StepFree;
        bus.ramp_ready = true;
        step(&mut h, &bus);
        assert_eq!(h.pax(0).unwrap().task, Task::InBusToPlace);
        assert!(h.ai_ramp_requests.is_empty(), "no ramp to ask for");
    }

    #[test]
    fn waiting_too_long_for_the_ramp_gives_the_bay_back() {
        let (mut h, bus) = at_the_door("access-board-timeout");
        h.time = 100.0;
        {
            let p = h.pax_mut(0).unwrap();
            p.st = 2;
            p.access_since = Some(100.0 - RAMP_WAIT_GIVE_UP - 1.0);
        }
        step(&mut h, &bus);
        let p = h.pax(0).unwrap();
        assert_eq!(p.task, Task::WalkingToBusstop);
        assert_eq!(p.seat, None);
        assert_eq!(p.shunned, Some(bus.id));
        assert_eq!(p.access_phase, AccessPhase::Idle);
        assert_eq!(
            h.reserve_bay(bus.id, &bus.cabin.seats.clone(), &[]),
            Some(1),
            "the bay is free for the next wheelchair user"
        );
    }

    #[test]
    fn a_double_door_is_kept_for_a_wheelchair_whichever_wing() {
        let (mut h, mut bus) = bay_bus("access-wings");
        let cabin = Arc::get_mut(&mut bus.cabin).unwrap();
        // (two exits at one path point, as the wings of a double door may be)
        cabin.exits.remove(0);
        cabin.exits.push(cabin.exits[0].clone());
        bus.exit_open = vec![true, true];
        let point = bus.cabin.exits[0].point.unwrap();
        let door = bus.cabin.graph.points[point].as_dvec3();
        let ty = h.people[0].ty.clone();
        h.people.push(crate::people::ticket_hook_tests::boarding(
            &ty,
            2,
            Task::InBusToExit,
        ));
        h.people[0].carry = Carry::Wheelchair;
        for i in 0..2 {
            let p = h.pax_mut(i).unwrap();
            (p.task, p.st, p.timer) = (Task::InBusToExit, 7, 1.0);
            (p.bus, p.inside) = (Some(bus.id), Some(bus.id));
            (p.pt, p.pt_target) = (Some(point), Some(point));
            p.pos = door;
        }
        let p = h.pax_mut(0).unwrap();
        (p.access_phase, p.access_door_point) = (AccessPhase::CrossingAlight, Some(point));
        h.pax_mut(1).unwrap().pos.x += 0.8;
        let ix = [(bus.id, 0)].into_iter().collect();
        let stop = BusAtStops {
            next: Some(42),
            ..Default::default()
        };
        let at_stops = [(bus.id, stop)].into_iter().collect();
        let world = crate::world_data::WorldData::default();
        let buses = std::slice::from_ref(&bus);
        for wing in [0, 1] {
            h.pax_mut(1).unwrap().door = Some(wing);
            h.task_to_exit(1, buses, &ix, &at_stops, &world, &mut Vec::new());
            assert!(h.pax(1).is_some_and(|p| p.inside.is_some()), "wing {wing}");
        }
        // the wheelchair user gone, out they get
        h.people.remove(0);
        h.task_to_exit(0, buses, &ix, &at_stops, &world, &mut Vec::new());
        assert!(h.pax(0).is_none_or(|p| p.inside.is_none()));
    }

    #[test]
    fn a_bus_without_its_ramp_is_let_go_once() {
        let (mut h, mut bus) = at_the_door("access-given-up");
        h.time = 100.0;
        h.pax_mut(0).unwrap().access_since = Some(0.0);
        step(&mut h, &bus);
        let waits_again = |h: &mut PeopleSim, bus: &BusNow| {
            h.pax_mut(0).unwrap().task = Task::WaitingForBus;
            step(h, bus);
            h.pax(0).unwrap().task == Task::WaitingForBus
        };
        assert!(waits_again(&mut h, &bus), "its doors are still open");
        // its ramp out after all
        bus.ramp_ready = true;
        assert!(!waits_again(&mut h, &bus));
        // or shut and opened anew: another call at the stop
        bus.ramp_ready = false;
        let p = h.pax_mut(0).unwrap();
        (p.shunned, p.shunned_open) = (Some(bus.id), true);
        bus.entry_open[1] = false;
        assert!(waits_again(&mut h, &bus));
        bus.entry_open[1] = true;
        assert!(!waits_again(&mut h, &bus));
    }

    /// The stock MAN's shape: a lift at the front door (entry 0, point 0,
    /// declared an entry only) and a ramp at the middle door (exit 0,
    /// point 1), no bay path, nothing declared. The signals are applied
    /// as `load_train` would, so mode, door, platform and trigger are
    /// whatever recognition makes of the two systems together.
    fn man_bus(name: &str) -> (PeopleSim, BusNow) {
        use super::access_signals::{AccessSignals, CompleteSystem, SystemPlace};
        let (mut h, mut bus) = bay_bus(name);
        let cabin = Arc::get_mut(&mut bus.cabin).unwrap();
        cabin.wheelchair_paths.clear();
        cabin.accessible = false;
        cabin.ramp_mode = RampMode::StepFree;
        cabin.ramp_trigger = "ramplift_wunsch".to_string();
        cabin.ramp_trigger_declared = false;
        let front = cabin.entries[0].inside;
        let middle = cabin.exits[1].inside;
        cabin.entries.truncate(1);
        cabin.exits.drain(..1);
        let signals = AccessSignals {
            strong: vec!["the stock ramplift.osc"],
            complete: Some(CompleteSystem::StockLift),
            lift_place: SystemPlace {
                platform_at: None,
                ready_var: None,
                platform_mesh: Some("hublift_2".to_string()),
                at: Some(front),
                part: 0,
            },
            ramp_place: SystemPlace {
                platform_at: None,
                ready_var: None,
                platform_mesh: None,
                at: Some(middle),
                part: 0,
            },
            ..Default::default()
        };
        cabin.apply_access_signals(signals, None, false, "MAN_EN92_main.bus");
        bus.entry_open = vec![false];
        bus.exit_open = vec![false];
        h.people[0].carry = Carry::Wheelchair;
        h.seats.insert(bus.id, vec![false, true]);
        {
            let p = h.pax_mut(0).unwrap();
            p.seat = Some(1);
            p.bus = Some(bus.id);
            p.door = Some(0);
            p.access_door = Some(0);
            p.access_door_point = Some(0);
            p.access_phase = AccessPhase::WaitingRampBoard;
        }
        (h, bus)
    }

    #[test]
    fn the_stock_man_boards_by_its_lift_alone() {
        use super::access_signals::LiftAt;
        let (mut h, mut bus) = man_bus("access-man");
        // recognised by the lift: its door, its platform, and no trigger
        // that would send the middle ramp out while asking for the lift
        assert!(bus.cabin.accessible);
        assert_eq!(bus.cabin.ramp_mode, RampMode::Lift);
        assert_eq!(bus.cabin.platform_mesh.as_deref(), Some("hublift_2"));
        assert_eq!(bus.cabin.access_entry, Some(0), "the front lift door");
        assert_eq!(bus.cabin.access_exit, None, "no exit at the front door");
        assert_eq!(bus.cabin.accessible_exit(Some(1)), None);
        assert!(bus.cabin.ramp_trigger.is_empty());
        h.press_ramp_button(0, &bus);
        assert!(h.ai_ramp_requests.is_empty(), "the ramp is not asked out");
        // the middle ramp standing open and ready boards nobody by the lift
        bus.exit_open[0] = true;
        bus.ramp_ready = true;
        for at in [LiftAt::Moving, LiftAt::Up, LiftAt::Stepped] {
            bus.lift_at = Some(at);
            assert!(!h.access_board_ready(0, &bus), "{at:?}: not down");
        }
        // platform down but the front door shut: the middle door is no
        // substitute, however open it stands
        bus.lift_at = Some(LiftAt::Down);
        assert!(!h.access_board_ready(0, &bus), "the front door is shut");
        // front door open, middle shut again, platform down: board
        bus.entry_open[0] = true;
        bus.exit_open[0] = false;
        bus.ramp_ready = false;
        assert!(h.access_board_ready(0, &bus));
        // flush with the ground boards too, with nothing to descend
        bus.lift_at = Some(LiftAt::Flush);
        assert!(
            h.access_board_ready(0, &bus),
            "flush is down and up at once"
        );
    }

    #[test]
    fn where_they_came_in_is_where_they_get_out() {
        use super::access_signals::LiftAt;
        let (mut h, mut bus) = man_bus("access-man-out");
        // riding, having boarded by the front lift door
        {
            let p = h.pax_mut(0).unwrap();
            p.inside = Some(bus.id);
            p.access_phase = AccessPhase::WaitingRampAlight;
        }
        // during the ride the middle ramp comes ready and its door opens:
        // neither moves the way out off the front door and the lift
        bus.exit_open[0] = true;
        bus.ramp_ready = true;
        for at in [LiftAt::Down, LiftAt::Moving] {
            bus.lift_at = Some(at);
            assert!(!h.access_alight_ready(0, &bus), "{at:?}: not up");
        }
        bus.lift_at = Some(LiftAt::Up);
        assert!(!h.access_alight_ready(0, &bus), "the front door is shut");
        // front door open, middle shut, ramp stowed: out by the lift
        bus.entry_open[0] = true;
        bus.exit_open[0] = false;
        bus.ramp_ready = false;
        assert!(h.access_alight_ready(0, &bus));
        bus.lift_at = Some(LiftAt::Flush);
        assert!(h.access_alight_ready(0, &bus), "flush alights too");
        // the remembered door wins even if the cabin's accessible door
        // were read again as the middle one mid-ride
        Arc::get_mut(&mut bus.cabin).unwrap().access_entry = None;
        Arc::get_mut(&mut bus.cabin).unwrap().access_exit = Some(0);
        bus.entry_open[0] = false;
        bus.exit_open[0] = true;
        bus.lift_at = Some(LiftAt::Up);
        assert!(
            !h.access_alight_ready(0, &bus),
            "still the front door they came in by"
        );
    }

    #[test]
    fn a_ramp_bus_believes_no_lift_state_either() {
        use super::access_signals::LiftAt;
        let (mut h, mut bus) = man_bus("access-ramp-only");
        // the same two systems, the ramp declared the chosen one: its
        // door is the middle one and the lift's stages say nothing
        let cabin = Arc::get_mut(&mut bus.cabin).unwrap();
        cabin.ramp_mode = RampMode::Ramp;
        cabin.access_entry = None;
        cabin.access_exit = Some(0);
        h.pax_mut(0).unwrap().access_door_point = Some(1);
        bus.exit_open[0] = true;
        bus.ramp_ready = false;
        bus.lift_at = Some(LiftAt::Down);
        assert!(
            !h.access_board_ready(0, &bus),
            "the lift down is not the ramp"
        );
        bus.ramp_ready = true;
        bus.lift_at = Some(LiftAt::Moving);
        assert!(h.access_board_ready(0, &bus), "the ramp ready boards");
        bus.ramp_ready = false;
        bus.lift_at = Some(LiftAt::Up);
        assert!(
            !h.access_alight_ready(0, &bus),
            "the lift up is not the ramp"
        );
        bus.ramp_ready = true;
        assert!(h.access_alight_ready(0, &bus));
    }

    #[test]
    fn a_lift_crossing_is_held_until_the_platform_arrives() {
        use super::access_signals::LiftAt;
        let (mut h, mut bus) = man_bus("access-man-held");
        bus.entry_open[0] = true;
        // boarding: held on the platform and in the doorway - past the
        // threshold, where a hold measured from inside it alone let
        // them walk in - until the platform is up or flush; in the
        // saloon already, the platform stowing behind them is no hold
        let inside = bus.cabin.entries[0].inside;
        {
            let p = h.pax_mut(0).unwrap();
            p.access_phase = AccessPhase::CrossingBoard;
            p.pos = (inside + Vec3::new(0.0, -1.6, 0.0)).as_dvec3();
        }
        for at in [LiftAt::Down, LiftAt::Moving, LiftAt::Stepped] {
            bus.lift_at = Some(at);
            assert!(crossing_held(h.pax(0).unwrap(), &bus), "{at:?}: carried up");
        }
        for at in [LiftAt::Up, LiftAt::Flush] {
            bus.lift_at = Some(at);
            assert!(!crossing_held(h.pax(0).unwrap(), &bus), "{at:?}: cross in");
        }
        h.pax_mut(0).unwrap().pos = DVec3::new(0.0, -3.0, 0.4);
        bus.lift_at = Some(LiftAt::Moving);
        assert!(
            !crossing_held(h.pax(0).unwrap(), &bus),
            "in the saloon: on to the bay"
        );
        // alighting: walking the saloon is not held, the door is, until
        // the platform is down or flush; the middle door open and the
        // front shut holds it whatever the platform does
        {
            let p = h.pax_mut(0).unwrap();
            p.access_phase = AccessPhase::CrossingAlight;
            p.pos = DVec3::new(0.0, -3.0, 0.4);
        }
        bus.lift_at = Some(LiftAt::Up);
        assert!(!crossing_held(h.pax(0).unwrap(), &bus), "still walking in");
        h.pax_mut(0).unwrap().pos = inside.as_dvec3();
        assert!(crossing_held(h.pax(0).unwrap(), &bus), "up: carried down");
        bus.lift_at = Some(LiftAt::Moving);
        assert!(crossing_held(h.pax(0).unwrap(), &bus));
        // down as far as it goes, a step short of the ground: held on it
        bus.lift_at = Some(LiftAt::Stepped);
        assert!(crossing_held(h.pax(0).unwrap(), &bus), "a step: stays on");
        for at in [LiftAt::Down, LiftAt::Flush] {
            bus.lift_at = Some(at);
            assert!(!crossing_held(h.pax(0).unwrap(), &bus), "{at:?}: cross off");
        }
        bus.entry_open[0] = false;
        bus.exit_open[0] = true;
        assert!(
            crossing_held(h.pax(0).unwrap(), &bus),
            "the middle door open is not this door open"
        );
        // and nobody else is kept off the middle exit for this crossing
        assert_eq!(h.access_entry_busy(&bus), Some(0));
        assert_eq!(h.access_exit_busy(&bus), None);
    }

    /// A one-section cabin from `cabin.cfg` text over fixed path points: 1 is the
    /// door (-1.1, 4), 2 the aisle (-1.1, 1), 3 beside the bay (0, 0.5).
    fn load_cabin(name: &str, cabin_cfg: &str) -> Cabin {
        let dir = std::env::temp_dir().join(format!("omsi-acc-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("paths.cfg"),
            "[pathpnt]\n1.1\n4\n0.4\n[pathpnt]\n-1.1\n4\n0.4\n[pathpnt]\n-1.1\n1\n0.4\n[pathpnt]\n0\n0.5\n0.4\n[pathlink]\n1\n2\n[pathlink]\n2\n3\n",
        )
        .unwrap();
        std::fs::write(dir.join("cabin.cfg"), cabin_cfg).unwrap();
        let def = omsi_vehicle::Vehicle {
            path: dir.join("bus.bus"),
            passenger_cabin: Some("cabin.cfg".into()),
            paths: Some("paths.cfg".into()),
            accessible: Some(true),
            accessible_ramp: Some(1),
            ..Default::default()
        };
        let cabin = Cabin::load_train(&[(&def, Vec3::ZERO, f32::INFINITY, false)]).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        cabin
    }

    const BAY_CABIN: &str = "[entry]\n1\n[exit]\n1\n[passpos]\n0\n2\n0.4\n0.45\n180\n[passpos]\n0\n0\n0.4\n0\n180\n{wheelchair}\n";

    #[test]
    fn a_declared_bay_and_path_are_put_together() {
        let cabin = load_cabin(
            "valid",
            &format!("{BAY_CABIN}[wheelchair_path]\n3\n1\n2\n3\n"),
        );
        assert!(cabin.accessible);
        assert_eq!(cabin.ramp_mode, RampMode::Ramp);
        assert_eq!(cabin.ramp_trigger, "ramplift_wunsch");
        assert!(!cabin.seats[0].wheelchair);
        assert!(
            cabin.seats[1].wheelchair,
            "the {{wheelchair}} place is the bay"
        );
        assert_eq!(cabin.wheelchair_paths.len(), 1);
        let path = &cabin.wheelchair_paths[0];
        assert_eq!(path.bay, 1);
        assert_eq!(path.points, [1, 2, 3]);
        assert_eq!(path.entry, Some(0));
        assert_eq!(path.exit, Some(0));
        assert_eq!(cabin.accessible_entry(Some(1)), Some(0));
    }

    #[test]
    fn a_bad_path_is_ignored_and_the_bay_stays() {
        for (name, path) in [
            // first point no door of the section
            ("not-door", "[wheelchair_path]\n2\n2\n3\n"),
            // last point nowhere near the bay
            ("far", "[wheelchair_path]\n2\n1\n0\n"),
            // a single point is no way in
            ("short", "[wheelchair_path]\n1\n1\n"),
            // a point the paths.cfg does not have
            ("missing", "[wheelchair_path]\n3\n1\n2\n9\n"),
        ] {
            let cabin = load_cabin(name, &format!("{BAY_CABIN}{path}"));
            assert!(cabin.seats[1].wheelchair, "{name}: the bay is still a bay");
            assert!(
                cabin.wheelchair_paths.is_empty(),
                "{name}: the path is ignored, the ordinary network serves the bay"
            );
        }
        // `{wheelchair}` on a seat is no bay: a wheelchair user does not sit
        let cabin = load_cabin(
            "seated",
            "[entry]\n1\n[passpos]\n0\n0\n0.4\n0.45\n180\n{wheelchair}\n",
        );
        assert!(!cabin.seats[0].wheelchair);
        assert!(!cabin.has_bay());
    }
}
