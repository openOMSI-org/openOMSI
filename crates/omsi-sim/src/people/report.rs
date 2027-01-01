//! What the app asks of the people: counts, positions, door and stop requests, and the
//! things that happened since it last looked.

use super::*;

/// A player on foot slower than this (m/s) stands at the stop rather than walking past it
/// (`stop_wishes`).
const WALKER_WAITS_BELOW: f64 = 0.5;

/// A validator of `v` was used (`stamper`: which, counted over the whole cabin): the bus's
/// `ev_Stamper` sound (every validator, as in OMSI 2) and `ev_StamperN` for the one used, with
/// the script triggers `PAX_Stamper_Used` and `PAX_StamperN_Used`.
/// (#1435: a rejected scan has `ev_Stamper_Reject` and `PAX_Stamper(N)_Rejected` instead)
pub fn fire_stamper(v: &mut VehicleInstance, stamper: Option<usize>, ok: bool) {
    let (sound, done) = if ok {
        ("", "Used")
    } else {
        ("_Reject", "Rejected")
    };
    v.host
        .fired_triggers
        .push(format!("ev_Stamper{sound}").into());
    v.trigger(&format!("PAX_Stamper_{done}"));
    if let Some(k) = stamper {
        v.host
            .fired_triggers
            .push(format!("ev_Stamper{k}{sound}").into());
        v.trigger(&format!("PAX_Stamper{k}_{done}"));
    }
}

/// The sound trigger of what happened at the cash desk.
pub fn sale_trigger(event: SaleEvent) -> &'static str {
    match event {
        SaleEvent::PassengerGaveMoney => "ev_ticketsale_givemoney",
        SaleEvent::PassengerTookTicket(_) => "ev_ticketsale_taketicket",
    }
}

impl PeopleSim {
    /// What the people want of the traffic after their step, and what they did in its buses:
    /// where to stop, who to wait for, which doors and ramps to open. To be called after every
    /// step, by the game and by the dedicated server.
    pub fn ask_traffic(&mut self, t: &mut TrafficSim) {
        for (bus, stamper, ok) in self.stamped.extract_if(.., |s| matches!(s.0, BusId::Ai(_))) {
            if let Some(c) = t.cars.iter_mut().find(|c| BusId::Ai(c.id) == bus) {
                fire_stamper(&mut c.vehicle, stamper, ok);
            }
        }
        for (bus, event) in self
            .sale_events
            .extract_if(.., |s| matches!(s.0, BusId::Ai(_)))
        {
            if let Some(c) = t.cars.iter_mut().find(|c| BusId::Ai(c.id) == bus) {
                c.vehicle
                    .host
                    .fired_triggers
                    .push(sale_trigger(event).into());
            }
        }
        let (alighting, waiting) = self.stop_wishes();
        t.set_stop_wishes(alighting, waiting);
        t.bus_loads = self.bus_loads();
        self.apply_ai_passenger_mass(t);
        for (id, stop, secs) in self.take_holds() {
            t.hold_boarding(id, stop, secs);
        }
        t.set_pax_requests(self.take_ai_requests());
        for id in self.take_ai_stop_requests() {
            t.request_stop(id);
        }
        for id in self.take_ai_pram_requests() {
            t.request_pram(id);
        }
        for (id, trigger) in self.take_ai_ramp_requests() {
            t.request_ramp(id, &trigger);
        }
    }

    /// The buses somebody stamped a ticket in since the last call (the app fires their
    /// `ev_Stamper` sound trigger): `None` the player's, else the AI car's id, with the
    /// index of the `[stamper]` used (counted over the whole cabin, from 0).
    /// The last: whether the scan took (false: the validator rejected it, #1435).
    pub fn take_stamped(&mut self) -> Vec<(Option<u64>, Option<usize>, bool)> {
        std::mem::take(&mut self.stamped)
            .into_iter()
            .map(|(b, k, ok)| match b {
                BusId::Ai(id) => (Some(id), k, ok),
                _ => (None, k, ok),
            })
            .collect()
    }

    /// Money-related events to be handled by the app.
    /// `None` identifies the player's bus; `Some(id)` identifies an AI bus.
    pub fn take_sale_events(&mut self) -> Vec<(Option<u64>, SaleEvent)> {
        std::mem::take(&mut self.sale_events)
            .into_iter()
            .map(|(b, event)| {
                let bus = match b {
                    BusId::Ai(id) => Some(id),
                    _ => None,
                };
                (bus, event)
            })
            .collect()
    }

    /// Lines passengers said since the last call (the app plays them where they stand).
    pub fn take_voice_lines(&mut self) -> Vec<VoiceLine> {
        std::mem::take(&mut self.voice_lines)
    }

    /// The footsteps taken since the last call, for the environment sounds. They pile up
    /// only between two frames; a run without audio never looks at them, so the list is
    /// dropped once it grows past a crowd's worth of steps.
    pub fn take_footfalls(&mut self) -> Vec<Footfall> {
        if self.footfalls.len() > 256 {
            self.footfalls.clear();
        }
        std::mem::take(&mut self.footfalls)
    }

    /// Everybody: (walking, waiting at a stop, in a bus).
    pub fn counts(&self) -> (usize, usize, usize) {
        let (mut walking, mut waiting, mut aboard) = (0, 0, 0);
        for p in &self.people {
            match (&p.place, &p.state) {
                (Place::Bus(..), _) => aboard += 1,
                (Place::Ground, State::Pax(x)) if x.inside.is_none() => waiting += 1,
                (Place::Ground, _) => walking += 1,
            }
        }
        (walking, waiting, aboard)
    }

    /// People currently in the player's bus.
    pub fn riding(&self) -> usize {
        self.people
            .iter()
            .filter(|p| p.inside(BusId::Player))
            .count()
    }

    /// People walking the footpaths of the traffic network: (lane, distance along it). The
    /// traffic gives way to them at crossings and presses the pedestrian lights' buttons
    /// for them.
    /// Everybody on foot on the ground, for the traffic to stop for: position, velocity
    /// and whether they wait at a stop (a bus pulls up right beside those).
    pub fn on_foot(&self) -> Vec<(DVec3, DVec2, bool)> {
        let mut out = Vec::new();
        self.on_foot_into(&mut out);
        out
    }

    /// `on_foot` into a list kept from frame to frame (the traffic asks every frame).
    pub fn on_foot_into(&self, out: &mut Vec<(DVec3, DVec2, bool)>) {
        out.clear();
        out.extend(
            self.people
                .iter()
                .filter(|p| p.place == Place::Ground)
                .map(|p| {
                    let waiting = matches!(&p.state, State::Pax(x) if x.inside.is_none());
                    (p.position, p.vel, waiting)
                }),
        );
    }

    pub fn strollers(&self) -> Vec<(usize, f32)> {
        let mut out = Vec::new();
        self.strollers_into(&mut out);
        out
    }

    /// `strollers` into a list kept from frame to frame (the traffic asks every frame).
    pub fn strollers_into(&self, out: &mut Vec<(usize, f32)>) {
        out.clear();
        out.extend(self.people.iter().filter_map(|p| {
            match &p.state {
                State::Strolling(walk) => walk
                    .legs
                    .get(walk.leg)
                    .map(|leg| (leg.lane, leg.dist(walk.s))),
                _ => None,
            }
        }));
    }

    /// Report the waiting and alighting passengers to the bus script, the way OMSI does.
    pub fn write_pax_vars(&self, b: &mut VehicleInstance) {
        let cabin = self.cabin_made(b);
        let doors = DoorWants {
            entry_req: self.entry_req.clone(),
            exit_req: self.exit_req.clone(),
            entry_busy: self.entry_busy.clone(),
            exit_busy: self.exit_busy.clone(),
            places: self
                .pax_places
                .get(&BusId::Player)
                .cloned()
                .unwrap_or_default(),
            ramp_req: cabin.as_ref().is_some_and(|cabin| {
                cabin.ramp_mode.needs_ready()
                    && self.people.iter().any(|p| match &p.state {
                        State::Pax(x) => {
                            (x.bus == Some(BusId::Player) || x.inside == Some(BusId::Player))
                                && x.access_phase.wants_ramp()
                        }
                        _ => false,
                    })
            }),
        };
        match cabin {
            Some(cabin) => Self::write_door_requests_cabin(b, &doors, &cabin),
            None => Self::write_door_requests(b, &doors),
        }
    }

    /// Who wants a timetable bus to stop, as Omsi.exe asks before it lets one pull in
    /// (0x7da91f): the AI buses with somebody aboard on the way to a door to get off
    /// (task 5), and the stops where somebody is waiting for a bus or walking to one
    /// (tasks 1 to 3) - and where a player on foot stands at a stop (#1603: a walking
    /// player rides the timetable buses too, and the bus passed a stop with only them there).
    pub fn stop_wishes(&self) -> (HashSet<u64>, HashSet<i64>) {
        let (mut alighting, mut waiting) = (HashSet::new(), HashSet::new());
        for p in &self.people {
            let State::Pax(x) = &p.state else { continue };
            match x.task {
                Task::InBusToExit => {
                    if let Some(BusId::Ai(id)) = x.inside {
                        alighting.insert(id);
                    }
                }
                Task::WaitingForBus | Task::ToBus | Task::WalkingToBus => {
                    if let Some(s) = x.stop {
                        waiting.insert(s);
                    }
                }
                // somebody late, still on the way up to the stop
                Task::WalkingToBusstop if x.late.is_some() && x.inside.is_none() => {
                    if let Some(s) = x.stop {
                        waiting.insert(s);
                    }
                }
                _ => {}
            }
        }
        let figures = self
            .people
            .iter()
            .filter(|p| p.puppet.is_some() && matches!(p.place, Place::Ground))
            .map(|p| (p.position, p.vel));
        for (pos, _) in figures
            .chain(self.walkers_at.iter().copied())
            .filter(|w| w.1.length() < WALKER_WAITS_BELOW)
        {
            let at = |s: &PaxStop| {
                (s.pos - pos).truncate().length() < (s.length as f64 * 0.5).max(5.0) + 4.0
            };
            waiting.extend(self.stops.iter().filter(|(_, s)| at(s)).map(|(id, _)| *id));
        }
        for (request, remaining) in self.manual_door_requests.values() {
            if request.exit && *remaining > 0.0 {
                if let BusId::Ai(id) = request.bus {
                    alighting.insert(id);
                }
            }
        }
        (alighting, waiting)
    }

    /// How full each timetable bus is: passengers aboard over its places (seats and
    /// standing), for the departure displays. Only buses whose cabin is known.
    pub fn bus_loads(&self) -> HashMap<u64, f32> {
        let mut aboard: HashMap<u64, usize> = HashMap::new();
        for p in &self.people {
            if let State::Pax(x) = &p.state {
                if let Some(BusId::Ai(id)) = x.inside {
                    *aboard.entry(id).or_insert(0) += 1;
                }
            }
        }
        self.seats
            .iter()
            .filter_map(|(id, places)| match id {
                BusId::Ai(id) if !places.is_empty() => Some((
                    *id,
                    (aboard.get(id).copied().unwrap_or(0) as f32 / places.len() as f32).min(1.0),
                )),
                _ => None,
            })
            .collect()
    }

    pub(crate) fn apply_ai_passenger_mass(&self, t: &mut TrafficSim) {
        let weight = t.passenger_weight;
        if !weight.on() {
            for car in &mut t.cars {
                if car.state.load_physics.passenger_mass_kg != 0.0 {
                    car.set_passenger_mass_kg(0.0);
                }
            }
            return;
        }
        let mut mass_by_bus: HashMap<u64, f32> = HashMap::new();
        for p in &self.people {
            if let Place::Bus(BusId::Ai(id), _) = p.place {
                let kg = weight.of(p);
                if kg > 0.0 {
                    *mass_by_bus.entry(id).or_insert(0.0) += kg;
                }
            }
        }
        for car in &mut t.cars {
            let kg = mass_by_bus.get(&car.id).copied().unwrap_or(0.0);
            let prev = car.state.load_physics.passenger_mass_kg;
            if (kg - prev).abs() >= 1.0 || (kg == 0.0 && prev != 0.0) {
                car.set_passenger_mass_kg(kg);
            }
        }
    }

    /// Timetable buses to hold at their stop, for the traffic.
    pub fn take_holds(&mut self) -> Vec<(u64, Option<i64>, f32)> {
        std::mem::take(&mut self.holds)
    }

    /// The tickets sold at the cash desk since the last call: name and value. Lua plugins get
    /// them as the `ticket_sold` event.
    pub fn take_sales(&mut self) -> Vec<(String, f32)> {
        std::mem::take(&mut self.sales)
    }

    /// Door requests for the timetable buses, for the traffic to hand to their scripts.
    pub fn take_ai_requests(&mut self) -> Vec<(u64, DoorWants)> {
        std::mem::take(&mut self.ai_requests)
    }

    /// Timetable buses whose passenger asked for the next stop, for the traffic to press
    /// `int_haltewunsch` on.
    pub fn take_ai_stop_requests(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.ai_stop_requests)
    }

    /// Timetable buses whose rider with a pram or a wheelchair pressed the pram button, for
    /// the traffic to fire `door_kinderwagenwunsch` on.
    pub fn take_ai_pram_requests(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.ai_pram_requests)
    }

    /// A line for the HUD about something that just happened.
    pub fn take_message(&mut self) -> Option<String> {
        self.message.take()
    }

    /// What a rider of the player's bus has just said (see `dialog`).
    pub fn take_dialog(&mut self) -> Option<String> {
        self.dialog.take()
    }

    /// What the driver should do now, for the HUD: a passenger waiting at the cash desk
    /// for the ticket (only when the driver has to sell it).
    pub fn hint(&self) -> Option<String> {
        if !self.boarding.eq_ignore_ascii_case("pay") {
            return None;
        }
        self.people.iter().find(|p| matches!(&p.state, State::Pax(x) if x.inside == Some(BusId::Player) && x.ticket == TICKET_BUY && x.sub == 5))?;
        let (name, value) = self.request.clone()?;
        Some(format!(
            "Passenger waiting for a ticket: {name} {value:.2} - press {}",
            self.ticket_key
        ))
    }

    /// People sitting on each `[passpos]` of the player's bus, for `GetHumanCountOnSeat`
    /// (the BVG Citaro folds its tip-up seats down when somebody sits on them): the
    /// passengers, and a player on foot or a LAN player's figure sitting there too (on a
    /// seat the script still showed folded up, they sat in the air).
    pub fn seat_counts(&self) -> Vec<u32> {
        let Some(cabin) = self.player_cabin.as_ref() else {
            return Vec::new();
        };
        let sitting = self.people.iter().filter_map(|p| match &p.state {
            State::Pax(x) if x.inside == Some(BusId::Player) && x.task == Task::SittingInBus => {
                x.seat
            }
            _ => None,
        });
        let avatars = self
            .avatar_cmds
            .values()
            .filter_map(|c| c.seat)
            .filter(|s| s.0 == BusId::Player)
            .map(|s| s.1);
        seat_numbers(&cabin.seats, sitting.chain(avatars))
    }

    /// How many people stand on each `paths.cfg` link inside the player's bus, for the
    /// scripts' `GetHumanCountOnPathLink` (the NL/NG uses it for the fare gate).
    pub fn path_link_counts(&self) -> Vec<u32> {
        let Some(cabin) = self.player_cabin.as_ref() else {
            return Vec::new();
        };
        // (the link each walker is on, +0x698)
        let mut out = vec![0u32; cabin.links.len()];
        for p in &self.people {
            if let State::Pax(x) = &p.state {
                if x.inside == Some(BusId::Player) && (x.st == 1 || x.st == 5 || x.st == 9) {
                    if let Some(c) = x.link.and_then(|l| out.get_mut(l)) {
                        *c += 1;
                    }
                }
            }
        }
        out
    }

    pub fn path_link_ids(&self) -> Vec<u32> {
        let Some(cabin) = self.player_cabin.as_ref() else {
            return Vec::new();
        };
        let mut out = vec![0u32; cabin.links.len()];
        for p in &self.people {
            if let State::Pax(x) = &p.state {
                if x.inside == Some(BusId::Player) && (x.st == 1 || x.st == 5 || x.st == 9) {
                    if let Some(id) = x.link.and_then(|l| out.get_mut(l)) {
                        if *id == 0 {
                            *id = p.id;
                        }
                    }
                }
            }
        }
        out
    }

    /// Where everybody is, for logs.
    pub fn positions(&self) -> Vec<(String, DVec3)> {
        self.people
            .iter()
            .map(|p| (p.state.name().to_string(), p.position))
            .collect()
    }

    /// Count of people per state, for logs (omsi-app's `Humans::summary` adds the posing).
    pub fn summary(&self) -> String {
        let mut counts: std::collections::BTreeMap<&'static str, usize> = Default::default();
        for p in &self.people {
            *counts.entry(p.state.name()).or_default() += 1;
        }
        let mut out = counts
            .iter()
            .map(|(k, v)| format!("{v} {k}"))
            .collect::<Vec<_>>()
            .join(", ");
        let (n, total, worst) = self.tick_stats;
        if n > 0 {
            out.push_str(&format!(
                "; {:.2} ms a frame, longest {worst:.1} ms",
                total / n as f64
            ));
            if !self.stage_stats.0.is_empty() {
                out.push_str(&format!(
                    "; stages avg/longest ms: {}",
                    self.stage_stats.line(n)
                ));
            }
        }
        out
    }
}
