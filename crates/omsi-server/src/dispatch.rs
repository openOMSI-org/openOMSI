//! The timetable's vehicles on the server's roads and rails: put out, turned round and taken
//! off as a game does it (`omsi-app`'s `schedule`), with what both share in `omsi-sim`. A bus
//! with its rear section, a tram, a `.zug` train with all its cars, an aircraft.

use crate::population::attach_cpu_ground;
use omsi_sim::ai_traffic::TrafficSim;
use omsi_sim::ai_traffic::bus_service::Stop;
use omsi_sim::ai_traffic::control::Removal;
use omsi_sim::ai_traffic::model::{BusSetup, PlayerBox};
use omsi_sim::collision::Obb;
use omsi_sim::timetable_run::{Begins, Choice, Placed, Placing, ScheduleSim, begins, stops_ahead};
use omsi_sim::traffic::LaneKind;
use omsi_sim::world_data::{WorldCell, WorldData};
use omsi_sim::{SimClock, VehicleHost, VehicleInstance, VehicleType};
use std::sync::Arc;

/// What a timetable vehicle is made with, besides its trip.
pub(crate) struct Yard<'a> {
    pub world: &'a Arc<WorldCell>,
    pub clock: &'a SimClock,
    /// The modes the map is for (`[transport]` of its `global.cfg`).
    pub modes: omsi_cfg::transport::ModeSet,
    /// The map's `registrations.txt`.
    pub plates: &'a [String],
}

/// The seed of departure `i`'s vehicle.
fn seed_of(i: usize) -> u64 {
    i as u64 + 0xE995_D7A1
}

impl Yard<'_> {
    /// The vehicle the cars `cars` make (the first drives), not on the road yet. Its number and
    /// plate are there before its scripts' `{init}` runs, as in a game (#3607).
    fn vehicle(
        &self,
        cars: &[(Arc<VehicleType>, bool)],
        kind: LaneKind,
        scheme: Option<usize>,
        host: VehicleHost,
    ) -> VehicleInstance {
        let mut host = host;
        host.paint_scheme = Some(scheme);
        let mut v = VehicleInstance::new(cars[0].0.clone(), host);
        // (an aircraft keeps the height of its flight path; a rail vehicle rides its track, but
        // its scripts look for the wire)
        if kind != LaneKind::Air {
            attach_cpu_ground(&mut v, self.world);
        }
        v.apply_paint_vars(scheme);
        for (ty, reversed) in &cars[1..] {
            v.attach_trailer_ex(ty.clone(), *reversed);
        }
        v
    }

    fn plate(&self, seed: u64) -> Option<String> {
        (!self.plates.is_empty())
            .then(|| self.plates[(seed % self.plates.len() as u64) as usize].clone())
    }
}

/// Put departure `i`'s vehicle on the road or the rails where its trip has it `now`.
pub(crate) fn put_out(
    schedule: &mut ScheduleSim,
    traffic: &mut TrafficSim,
    yard: &Yard,
    i: usize,
    now: f64,
) -> Placed {
    let data = yard.world.snapshot();
    let p = match schedule.place_departure(i, &*data, traffic, now, None) {
        Ok(p) => p,
        Err(why) => return why,
    };
    let Some(choice) = schedule.choose_for_spawn(i, &*data, traffic) else {
        return Placed::Drop;
    };
    let Some(&first) = p.section.get(p.start_index) else {
        return Placed::Wait;
    };
    let kind = traffic.net.lanes[first].kind;
    let rail = kind == LaneKind::Rail;
    // (a bus on a tram map stays in the depot)
    if !omsi_sim::transport::admission(yard.modes, &choice.ty.def).is_allowed() {
        log::debug!("trip {}: its vehicle is not for this map", p.trip_name);
        return Placed::Drop;
    }
    let turned = rail && schedule.trip_of(i).train_reverse;
    let cars = consist_of(traffic, &choice, turned);
    let ty = cars[0].0.clone();
    let Placing {
        trip_name,
        stations,
        departure,
        leave,
        steps,
        station_steps,
        slots,
        leg,
        frac,
        end,
        section,
        start_index,
        s,
        mut stops,
        served,
        ..
    } = p;
    omsi_sim::timetable_run::place_stops(&traffic.net, &section, 0, &mut stops, &ty, rail);
    let layover = (!rail).then_some((departure, now));
    let (start, s) = match begins(&traffic.net, &section, (start_index, s), &stops, layover) {
        Begins::At(k, s) => (k, s),
        Begins::Later(at) => {
            schedule.put_out_later(i, at);
            return Placed::Drop;
        }
    };
    let (lane, open) = (section[start], end < slots.len());
    let (at, heading) = traffic.net.lanes[lane].at(s);
    if kind != LaneKind::Air && !has_ground(&data, at.x, at.y) {
        return Placed::Wait;
    }
    let heading = f64::from(heading);
    if traffic.bus_over_light(&ty, &section, start, s)
        || traffic.blocked(&ty, at, heading)
        || !traffic.spawn_clear(&ty, at, heading)
    {
        return Placed::Busy;
    }
    let first_stop = stops
        .iter()
        .find(|st| st.0 > start || (st.0 == start && st.1 > s))
        .map(|st| st.4);
    let near = &section[start.saturating_sub(1)..(start + 3).min(section.len())];
    if departure > now + 30.0 && traffic.stand_taken(near, at, first_stop) {
        schedule.stand_taken(i, now);
        return Placed::Drop;
    }
    // nobody sees it come into being, except where it is due to leave its first stop now
    let due_here = leg == 0 && frac < 0.01 && (-30.0..=60.0).contains(&(departure - now));
    if !due_here && !unseen(traffic, &data, at, 8.0) {
        return Placed::Busy;
    }
    let setup = BusSetup {
        route: section[start..].to_vec(),
        stops: stops_ahead(stops, start, s)
            .into_iter()
            .map(Stop::from_tuple)
            .collect(),
        number: choice.number.clone(),
        hof: choice.hof.clone(),
        timetable: schedule.ai_timetable(i),
    };
    let mut host = VehicleHost::new(yard.clock.clone());
    host.hof = choice.hof;
    setup.timetable.install(&mut host, setup.stops.first());
    (host.initial_number, host.initial_ident) = match choice.number {
        Some((number, plate)) => (Some(number), Some(plate)),
        None => omsi_sim::livery::ai_identity(&ty, seed_of(i), |s| yard.plate(s), None),
    };
    let vehicle = yard.vehicle(&cars, kind, choice.scheme, host);
    schedule.started(i);
    let id = traffic.place_car(
        vehicle,
        kind,
        lane,
        s,
        ty,
        seed_of(i),
        choice.scheme,
        None,
        None,
        Some(setup),
    );
    schedule.bus_runs(id, i);
    let Some(ci) = traffic.cars.iter().rposition(|c| c.id == id) else {
        return Placed::Drop;
    };
    let car = &mut traffic.cars[ci];
    car.consist_reversed = turned;
    if choice.train.is_some() {
        car.state.max_speed_kmh = 90.0;
        car.state.length = 20.0 * cars.len() as f32;
    }
    schedule.enter_trip(i, traffic, ci, s, now, open);
    if open {
        schedule.carry_later(id, steps, end, &stations, &leave, served, station_steps);
    }
    log::info!(
        "timetable: {} {id} of {} vehicles is out for {trip_name}",
        match kind {
            LaneKind::Rail => "train",
            LaneKind::Air => "aircraft",
            _ => "bus",
        },
        cars.len()
    );
    Placed::Spawned
}

/// The vehicles that make up a departure's, the one that drives first.
fn consist_of(
    traffic: &mut TrafficSim,
    choice: &Choice,
    turned: bool,
) -> Vec<(Arc<VehicleType>, bool)> {
    let rest = match &choice.train {
        Some(cars) => traffic.unit_cars(&cars[1..]),
        None => Vec::new(),
    };
    if turned {
        return traffic.train_turned(&choice.ty, &rest);
    }
    let mut cars = vec![(choice.ty.clone(), false)];
    cars.extend(traffic.trailer_chain(&choice.ty));
    cars.extend(rest);
    cars
}

/// Train `ci` is to run its next trip, along `section`, the other way round than it stands
/// (`reverse`: that trip's `[trainreverse]`): its last car leads from where it stands, the
/// others behind it (Omsi.exe 0x613a98).
pub(crate) fn turn_train(
    traffic: &mut TrafficSim,
    yard: &Yard,
    ci: usize,
    section: &[usize],
    reverse: bool,
) {
    let car = &traffic.cars[ci];
    if !car.is_rail() || car.consist_reversed == reverse {
        return;
    }
    let Some((k, lane, s, _)) = traffic.tail_on(ci, section).filter(|t| t.3 < 2.5) else {
        log::debug!("train {}: its last car is not on its next way", car.id);
        return;
    };
    let cars = traffic.consist_turned(ci);
    let (id, seed, scheme) = (car.id, car.seed, car.scheme);
    let mut host = VehicleHost::new(yard.clock.clone());
    host.initial_number = Some(car.vehicle.number());
    host.initial_ident = Some(car.vehicle.ident());
    host.hof = car.vehicle.host.hof.clone();
    let kind = traffic.net.lanes[lane].kind;
    let vehicle = yard.vehicle(&cars, kind, scheme, host);
    let ty = cars[0].0.clone();
    traffic.place_car(
        vehicle,
        kind,
        lane,
        s,
        ty,
        seed,
        scheme,
        Some(id),
        Some(0.0),
        None,
    );
    let Some(new) = traffic.cars.pop() else {
        return;
    };
    traffic.lead_with(ci, new, reverse);
    traffic.stand_on_track(ci, &section[..k]);
    log::debug!("train {id} turned round: {} cars", cars.len());
}

/// The room a player's vehicle takes.
pub(crate) fn room(&(at, heading, half_length, half_width, _): &PlayerBox) -> Obb {
    Obb {
        center: at.truncate(),
        half: glam::DVec2::new(f64::from(half_width), f64::from(half_length)),
        heading: heading.to_radians(),
        z0: at.z - 0.5,
        z1: at.z + 3.5,
        ..Obb::point(at, 0.0)
    }
}

/// Whether the ground at a point is loaded.
fn has_ground(data: &WorldData, x: f64, y: f64) -> bool {
    let (key, _) = omsi_map::world_to_tile_local(x, y);
    data.ground.terrains.contains_key(&key) || data.ground.surfaces.contains_key(&key)
}

/// Whether no player can see a vehicle of radius `r` at `at` come or go.
pub(crate) fn unseen(traffic: &TrafficSim, data: &WorldData, at: glam::DVec3, r: f64) -> bool {
    traffic.unseen(at, r, |eye| traffic.occluded(data, eye, at, r))
}

/// Take off the road, where no player sees it go, what has nothing left to do there: a
/// timetable vehicle whose tour is over, one that waits where the loaded map ends (its trip
/// comes back with the tiles) or stands in a jam for minutes, a car at the end of a street
/// that goes nowhere. As a game does (`Traffic::populate_seen`). Returns how many went.
pub fn clear_away(traffic: &mut TrafficSim, data: &WorldData) -> usize {
    let mut went = 0;
    for i in (0..traffic.cars.len()).rev() {
        let c = &traffic.cars[i];
        let (at, speed) = (c.vehicle.position, c.state.speed);
        let lane = &traffic.net.lanes[c.state.lane];
        let at_edge = c.route_open()
            && speed < 0.1
            && c.state.route.last() == Some(&c.state.lane)
            && c.state.s > lane.length() - 25.0;
        let dead_end = c.gone && c.state.route.is_empty() && lane.next.is_empty();
        let jammed = c.is_bus()
            && c.stopped > 240.0
            && !c.at_station()
            && !c.light_hold
            && !c.trip_done()
            && !c.gone;
        if !(at_edge || c.gone || jammed) {
            continue;
        }
        let far = traffic.nearest_eye(at).unwrap_or(f64::MAX);
        let hidden = || {
            let r = f64::from(c.state.length * 0.5).max(2.0);
            std::iter::once(at)
                .chain(c.vehicle.trailers.iter().map(|t| t.position))
                .all(|p| unseen(traffic, data, p, r))
        };
        // (a train out of a ring of waiting trains stands there in plain view)
        let at_signal = c.is_train() && c.light_at.is_some();
        let goes = if at_edge {
            (c.stopped > 8.0 && far > 180.0) || c.stopped > 150.0 || hidden()
        } else if jammed {
            if at_signal { hidden() } else { far > 40.0 }
        } else {
            (dead_end && c.stopped > 150.0)
                || (c.stopped > 240.0 && far > 40.0 && !at_signal)
                || hidden()
        };
        if goes {
            let cause = if at_edge {
                Removal::Unloaded
            } else {
                Removal::Finished
            };
            let car = traffic.take_off(i, cause);
            if at_edge {
                traffic.removed_scheduled.push(car.id);
            }
            went += 1;
        }
    }
    went
}
