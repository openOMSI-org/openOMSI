//! A tour's bus taking its next trip on where it stands: the route from there onto the
//! trip, its stops, its line and destination. omsi-app's `schedule` turns a train round
//! first (that moves its renders); the rest is the timetable's.

use super::*;
use glam::DVec3;

/// When a bus standing `drive` m before its trip's first stop sets off for it to leave it at
/// `departure`: a minute early there. None: it stands at the stop.
pub fn drive_up_at(departure: f64, drive: f32) -> Option<f64> {
    (drive > STOP_REACH as f32)
        .then(|| departure - (drive / DRIVE_UP_SPEED) as f64 - DRIVE_UP_AHEAD)
}

/// Another scheduled bus has been waiting directly behind this bus for
/// ten seconds. A car passing the stop or a bus at a light does not count.
pub(super) fn queued_bus(traffic: &TrafficSim, id: u64) -> bool {
    traffic.cars.iter().any(|other| {
        other.id != id
            && other.is_bus()
            && !other.is_rail()
            && !other.at_station()
            && !other.light_hold
            && other.stopped >= 10.0
            && other
                .lead_info
                .is_some_and(|(lead, gap)| lead == id && gap < 6.0)
    })
}

/// Do not move the queue to the boarding bay. Leave it for a bus already
/// serving there or due to use it before this trip.
fn boarding_free(traffic: &TrafficSim, ci: usize, first: i64, departure: f64) -> bool {
    !traffic.cars.iter().enumerate().any(|(j, other)| {
        j != ci
            && other.bus.as_ref().is_some_and(|bus| {
                bus.stops
                    .iter()
                    .any(|stop| stop.id == first && stop.depart <= departure)
                    || (other.at_station() && other.next_stop_is(first))
            })
    })
}

impl ScheduleSim {
    fn hold_bus(&mut self, traffic: &mut TrafficSim, ci: usize, until: f64) -> Placed {
        self.tour_hold.insert(traffic.cars[ci].id, until);
        if self.layover_service_trip {
            traffic.show_service_trip(ci);
        }
        Placed::Early
    }

    /// The tour's bus `ci` (in `traffic`), at the end of its previous trip, takes departure `i`
    /// on, placed by `p` (`ScheduleSim::place_departure`), by `way` (`tour_way`). `seen`: a
    /// player would see it jump to a `TourWay::Hop` (the game tells, as only it knows what
    /// hides it).
    #[allow(clippy::too_many_arguments)]
    pub fn take_trip_on(
        &mut self,
        i: usize,
        ci: usize,
        p: Placing,
        traffic: &mut TrafficSim,
        day_time: f64,
        way: TourWay,
        seen: bool,
    ) -> Placed {
        let Placing {
            trip_name,
            stations,
            departure,
            leave,
            steps,
            station_steps,
            slots,
            end,
            section,
            mut stops,
            served,
            ..
        } = p;
        let (ty, rail) = (
            traffic.cars[ci].vehicle.ty.clone(),
            traffic.cars[ci].is_rail(),
        );
        place_stops(&traffic.net, &section, 0, &mut stops, &ty, rail);
        // the tour's bus that has just finished its trip takes this one on from where
        // it stands, the way `tour_way` found
        let (lane0, mut s0) = (traffic.cars[ci].state.lane, traffic.cars[ci].state.s);
        let (prefix, from) = match way {
            TourWay::Drive(prefix, from) => (prefix, from),
            // in sight of a player, a bus with no way but across a stand waits for them to
            // look away rather than jump before their eyes; still seen at the departure, it
            // goes as before (#3955 review)
            TourWay::Hop(..) if seen && day_time < departure => {
                return self.hold_bus(traffic, ci, day_time + HOP_RETRY);
            }
            TourWay::Hop(t, _) if !seen && traffic.hop(ci, section[t], 0.0) => {
                s0 = 0.0;
                (Vec::new(), t)
            }
            _ => {
                let net = &traffic.net;
                log::debug!("trip {trip_name}: the tour's bus has no way from where it stands");
                if omsi_cfg::flags::OMSI_DEBUG_TRAFFIC.is_set() {
                    let ln = &net.lanes[lane0];
                    log::info!(
                        "trip {trip_name}: tour bus on lane {lane0} {:?} at s {s0:.1} of {:.1}, ({:.1}, {:.1}) -> ({:.1}, {:.1}), next {:?}",
                        ln.key,
                        ln.length(),
                        ln.start().x,
                        ln.start().y,
                        ln.end().x,
                        ln.end().y,
                        ln.next
                    );
                    for &l in section.iter().take(4) {
                        let ln = &net.lanes[l];
                        log::info!(
                            "  trip lane {l} {:?} len {:.1} ({:.1}, {:.1}) -> ({:.1}, {:.1}) prev? next {:?}",
                            ln.key,
                            ln.length(),
                            ln.start().x,
                            ln.start().y,
                            ln.end().x,
                            ln.end().y,
                            ln.next
                        );
                    }
                }
                return Placed::Drop;
            }
        };
        let net = &traffic.net;
        let route: Vec<usize> = prefix
            .iter()
            .copied()
            .chain(section[from..].iter().copied())
            .collect();
        let shift = prefix.len() as isize - from as isize;
        // the stops from the bus on; one just behind it on its lane is where it stands (a train
        // turned round at its terminus is led by the car that stood last: the stop lies the
        // train's length behind it, and passed over the train left at once, minutes early)
        let v = &traffic.cars[ci].vehicle;
        let tail = v.trailers.last().filter(|_| rail).map_or(0.0, |t| {
            (t.position - v.position).truncate().length() as f32
        });
        let stops: Vec<(usize, f32, f32, f64, i64, f32)> = stops
            .into_iter()
            .filter(|st| st.0 >= from)
            .filter_map(|(ri, ss, lat, t, id, side)| {
                let nri = (ri as isize + shift) as usize;
                if nri == 0 && ss <= s0 + 0.3 {
                    (s0 - ss < 25.0 + tail).then_some((0, s0 + 0.3, 0.0, t, id, side))
                } else {
                    Some((nri, ss, lat, t, id, side))
                }
            })
            .collect();
        // a bus whose next trip begins at a stop further on (a terminus that sets down and
        // takes on at separate stops) stands where it set down until it is time to drive up,
        // as Omsi.exe's buses do: driving up at once, it held the first stop for its whole
        // layover and the buses after it queued in the road (#3142)
        if let Some(&(ri, ss, ..)) = stops.first().filter(|_| !rail) {
            let drive = route[..ri]
                .iter()
                .map(|&l| net.lanes[l].length())
                .sum::<f32>()
                - s0
                + ss;
            if let Some(leave_at) = drive_up_at(departure, drive).filter(|&t| day_time < t) {
                let id = traffic.cars[ci].id;
                // A shared unloading lane must clear for arriving buses. The
                // next trip still waits at its first stop until departure.
                if !queued_bus(traffic, id) || !boarding_free(traffic, ci, stops[0].4, departure) {
                    return self.hold_bus(traffic, ci, leave_at);
                }
            }
        }
        self.tour_hold.remove(&traffic.cars[ci].id);
        let layover = departure > day_time;
        let n_stops = stops.len();
        traffic.reroute(ci, route, s0, stops, layover);
        let line = self.display_line(i);
        let terminus = self.trip_of(i).terminus.clone();
        let names = self.trip_stop_names(self.trip_index(i));
        let last_stop = trip_stations(&self.trip_of(i)).last().copied();
        let (always, early, holds) = self.special_stops(i);
        let car = &mut traffic.cars[ci];
        if let Some(k) = car.vehicle.ty.program.str_var("Linie") {
            car.vehicle.state.str_vars[k as usize] = line.clone();
        }
        let hof = car.vehicle.host.hof.clone();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let timetable = self.ai_timetable(i);
        timetable.install(
            &mut car.vehicle.host,
            car.bus.as_ref().and_then(|b| b.stops.front()),
        );
        car.vehicle.set_var("schedule_active", 1.0);
        if let Some(b) = car.bus.as_mut() {
            b.delay = 0.0;
        }
        set_ai_destination(&mut car.vehicle, hof.as_deref(), &line, &terminus, &names);
        if let Some(b) = car.bus.as_mut() {
            b.route_open = end < slots.len();
            b.terminus = terminus.clone();
            b.last_stop = last_stop;
            b.always = always;
            b.serve_early = early;
            b.holds = holds;
        }
        let id = car.id;
        self.bus_runs(id, i);
        self.forget_route(id);
        if end < slots.len() {
            self.carry_later(id, steps, end, &stations, &leave, served, station_steps);
        }
        log::info!(
            "scheduled bus {id}: line {line} tour {} goes on with trip {trip_name} to {} at {:.1} min (leaves {:.1} min), {n_stops} stops{}",
            self.departure_tour(i),
            terminus.trim(),
            day_time / 60.0,
            departure / 60.0,
            if prefix.is_empty() {
                String::new()
            } else {
                format!(", {} lanes to its first stop", prefix.len())
            }
        );
        Placed::Spawned
    }
}

/// How far from the tour's bus the next trip may begin for it to be put there (`TourWay::Hop`):
/// a stand's other side, not another part of the map.
const HOP_REACH: f64 = 60.0;

/// How long (s) a tour's bus whose jump would be seen waits before it looks again.
pub(super) const HOP_RETRY: f64 = 2.0;

/// How the tour's bus gets onto its next trip from where it stands (`tour_way`).
pub enum TourWay {
    /// The lanes up to the trip's section (none when it stands on it), and the lane of the
    /// section it joins.
    Drive(Vec<usize>, usize),
    /// No way, but the start of the section's lane `.0` lies within `HOP_REACH`, at `.1`
    /// (London's termini): the bus may be put there where nobody sees it.
    Hop(usize, DVec3),
    /// Neither: the bus is let go.
    Lost,
}

/// How the tour's bus `ci` gets onto the next trip's `section` from where it stands: the
/// section itself when it stands on it, else the shortest way from its lane onto one of the
/// section's first lanes (round a terminal loop), else across a stand (`TourWay::Hop`). The
/// game asks it first, so that it looks for a player who would see the bus jump only when
/// there is a jump: the sight tests cost, and a tour's hand-over has a way almost always.
pub fn tour_way(traffic: &TrafficSim, ci: usize, section: &[usize]) -> TourWay {
    let car = &traffic.cars[ci];
    let (lane0, s0) = (car.state.lane, car.state.s);
    if let Some(r) = tour_entry(section, lane0) {
        return TourWay::Drive(Vec::new(), r);
    }
    let net = &traffic.net;
    let mut best: Option<(f32, Vec<usize>, usize)> = None;
    for t in 0..section.len().min(TOUR_ENTRY_LANES) {
        if let Some(p) = net.shortest_path(lane0, section[t]) {
            let len = p[..p.len() - 1]
                .iter()
                .map(|&l| net.lanes[l].length())
                .sum::<f32>()
                - s0;
            if len < 400.0 && best.as_ref().map(|b| len < b.0).unwrap_or(true) {
                best = Some((len, p, t));
            }
        }
    }
    if let Some((_, p, t)) = best {
        return TourWay::Drive(p[..p.len() - 1].to_vec(), t);
    }
    // a stand whose arrival track ends a few metres from where the next trip begins, with
    // no road between: the bus stands its layover at the trip's start. Let go, it drove off
    // and vanished, and another bus came out a minute before the departure (#3955).
    if car.is_rail() {
        return TourWay::Lost;
    }
    let at = car.vehicle.position;
    section
        .iter()
        .take(TOUR_ENTRY_LANES)
        .enumerate()
        .map(|(t, &l)| (t, net.lanes[l].start()))
        .map(|(t, p)| (t, p, (p - at).truncate().length()))
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .filter(|&(.., d)| d < HOP_REACH)
        .map_or(TourWay::Lost, |(t, p, _)| TourWay::Hop(t, p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_traffic::bus_service::{AiTimetable, Phase};
    use crate::ai_traffic::model::BusSetup;
    use crate::ai_traffic::service_tests::{Fixture, road};
    use crate::timetable_run::sim::boards::tests::{no_world, schedule, tours};
    use crate::traffic::{LaneBuilder, LaneKind, Network};

    /// Tour 1 at 10:00 (its bus out) and 10:30; its bus has set down 500 m before the
    /// 10:30 trip's first stop.
    const DEPART: f64 = 37_800.0;
    const SET_DOWN: f32 = 100.0;
    /// The way up (500 m at `DRIVE_UP_SPEED`) and `DRIVE_UP_AHEAD`.
    const LEAVE_AT: f64 = DEPART - 100.0 - DRIVE_UP_AHEAD;

    /// `take_trip_on` (departure 1) by the way `tour_way` finds; `seen`: a player would see
    /// the bus jump.
    fn take_on(
        sim: &mut ScheduleSim,
        ci: usize,
        p: Placing,
        traffic: &mut TrafficSim,
        t: f64,
        seen: bool,
    ) -> Placed {
        let way = tour_way(traffic, ci, &p.section);
        sim.take_trip_on(1, ci, p, traffic, t, way, seen)
    }

    fn tour_sim() -> ScheduleSim {
        let mut sim = schedule();
        tours(&mut sim, &[(36_000.0, "1", None), (DEPART, "1", Some(0))]);
        sim.departures[0].spawned = true;
        sim
    }

    /// The tour's bus at the end of its 10:00 trip, standing at `s` on lane 0.
    fn done_bus(
        sim: &mut ScheduleSim,
        t: &mut TrafficSim,
        f: &Fixture,
        kind: LaneKind,
        s: f32,
    ) -> (u64, usize) {
        let setup = BusSetup {
            route: vec![0],
            stops: Vec::new(),
            number: None,
            hof: None,
            timetable: AiTimetable {
                line: String::new(),
                terminus: String::new(),
                stops: Vec::new(),
            },
        };
        let vehicle = crate::VehicleInstance::new(
            f.ty.clone(),
            crate::VehicleHost::new(crate::SimClock::default()),
        );
        let id = t.place_car(
            vehicle,
            kind,
            0,
            s,
            f.ty.clone(),
            7,
            None,
            Some(7 + t.cars.len() as u64),
            Some(0.0),
            Some(setup),
        );
        let ci = t.cars.iter().position(|c| c.id == id).unwrap();
        t.cars[ci].bus.as_mut().unwrap().phase = Phase::TripDone;
        sim.bus_runs(id, 0);
        (id, ci)
    }

    /// The 10:30 trip on lane 0, its first stop at `first`, its last at 1400 m.
    fn placing(first: f32) -> Placing {
        Placing {
            trip_name: "1".into(),
            stations: vec![42, 43],
            departure: DEPART,
            leave: vec![DEPART, DEPART + 600.0],
            steps: vec![Step {
                key: None,
                leg: 0,
                length: 1500.0,
            }],
            station_steps: vec![Some(0), Some(0)],
            slots: vec![Slot::Lane(0)],
            leg: 0,
            frac: 0.0,
            at: 0,
            start: 0,
            end: 1,
            section: vec![0],
            start_index: 0,
            s: first,
            stops: vec![
                (0, first, 0.0, DEPART, 42, 0.0),
                (0, 1400.0, 0.0, DEPART + 600.0, 43, 0.0),
            ],
            served: vec![false, false],
        }
    }

    #[test]
    fn an_arrival_queue_moves_the_layover_to_a_free_boarding_stop() {
        let f = Fixture::new();
        let (world, mut traffic, mut sim) = (no_world(), road(&f), tour_sim());
        let (id, ci) = done_bus(&mut sim, &mut traffic, &f, LaneKind::Street, SET_DOWN);
        let now = DEPART - 400.0;
        let trip = || placing(SET_DOWN + 200.0);
        assert!(matches!(
            take_on(&mut sim, ci, trip(), &mut traffic, now, false),
            Placed::Early
        ));
        let (_, j) = done_bus(
            &mut tour_sim(),
            &mut traffic,
            &f,
            LaneKind::Street,
            SET_DOWN - 20.0,
        );
        let other = &mut traffic.cars[j];
        other.bus.as_mut().unwrap().phase = Phase::Running;
        other.lead_info = Some((id, 2.0));
        other.stopped = 12.0;
        let stop = crate::ai_traffic::bus_service::Stop::from_tuple((
            0,
            300.0,
            0.0,
            DEPART - 20.0,
            42,
            0.0,
        ));
        other.bus.as_mut().unwrap().stops.push_back(stop);
        sim.queue_due(&world, &mut traffic, now + 15.0, 1.0);
        assert!(!sim.tour_held(id, now + 15.0));
        assert!(matches!(
            take_on(&mut sim, ci, trip(), &mut traffic, now + 15.0, false),
            Placed::Early
        ));
        traffic.cars[j].bus.as_mut().unwrap().stops.clear();
        sim.queue_due(&world, &mut traffic, now + 30.0, 1.0);
        assert!(!sim.tour_held(id, now + 30.0));
        assert!(matches!(
            take_on(&mut sim, ci, trip(), &mut traffic, now + 30.0, false),
            Placed::Spawned
        ));
        let bus = traffic.cars[ci].bus.as_ref().unwrap();
        assert!(bus.layover);
        assert_eq!(bus.stops.front().unwrap().depart, DEPART);
    }

    #[test]
    fn the_map_controls_the_layover_sign_but_not_boarding_or_release() {
        let f = Fixture::new();
        for (visible_hop, service) in [(false, false), (true, false), (false, true), (true, true)] {
            let (mut traffic, mut sim) = (road(&f), tour_sim());
            sim.layover_service_trip = service;
            let at = if visible_hop { 1495.0 } else { SET_DOWN };
            let (_, ci) = done_bus(&mut sim, &mut traffic, &f, LaneKind::Street, at);
            let mut v = crate::timetable_run::tests::script_test_vehicle(
                "{trigger:ai_scheduled_settarget}\n(L.L.AI_target_index) (S.L.shown)\n{end}\n",
                "AI_target_index\nshown\n",
                "SetLineTo\nLinie\n",
            );
            let hof = std::sync::Arc::new(omsi_vehicle::Hof {
                service_trip: "Not in service".into(),
                termini: ["Harbour", "Not in service"]
                    .into_iter()
                    .map(|name| omsi_vehicle::hof::Terminus {
                        texture_id: name.into(),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            });
            v.host.hof = Some(hof.clone());
            crate::timetable_run::set_ai_destination(&mut v, Some(&hof), "7", "Harbour", &[]);
            assert_eq!(v.str_var("SetLineTo"), "7");
            let line = v.ty.program.str_var("Linie").unwrap() as usize;
            v.state.str_vars[line] = "7".into();
            // tour_way measures the hop from the vehicle's world position.
            traffic.cars[ci].body.apply(&mut v);
            traffic.cars[ci].vehicle = v;
            let (next, now) = if visible_hop {
                (placing_back(2.0), DEPART - 300.0)
            } else {
                (placing(SET_DOWN + 500.0), DEPART - 900.0)
            };
            let way = tour_way(&traffic, ci, &next.section);
            assert!(matches!(
                (visible_hop, &way),
                (true, TourWay::Hop(..)) | (false, TourWay::Drive(..))
            ));
            assert!(matches!(
                sim.take_trip_on(1, ci, next, &mut traffic, now, way, visible_hop),
                Placed::Early
            ));
            let car = &traffic.cars[ci];
            assert!(car.trip_done());
            assert!(!car.at_station(), "a finished trip must not board");
            let line = if service { "" } else { "7" };
            assert_eq!(car.vehicle.str_var("Linie"), line);
            assert_eq!(car.vehicle.str_var("SetLineTo"), line);
            assert_eq!(
                car.vehicle.var("shown"),
                Some(if service { 1.0 } else { 0.0 })
            );
            let until = if visible_hop {
                now + HOP_RETRY
            } else {
                LEAVE_AT
            };
            assert!(sim.tour_held(car.id, until - 0.1));
            assert!(!sim.tour_held(car.id, until));

            traffic.release(ci);
            let v = &traffic.cars[ci].vehicle;
            assert_eq!(v.str_var("Linie"), "");
            assert_eq!(v.str_var("SetLineTo"), "");
            assert_eq!(v.var("shown"), Some(1.0));
        }
    }

    /// The bus stands where it set down until it is time to drive up, no other bus comes out
    /// for the trip meanwhile, and then it takes the trip on, once.
    #[test]
    fn a_tour_bus_waits_where_it_set_down_then_takes_its_trip_once() {
        for service in [false, true] {
            check_trip_handover(service);
        }
    }

    fn check_trip_handover(service: bool) {
        let f = Fixture::new();
        let (world, mut traffic, mut sim) = (no_world(), road(&f), tour_sim());
        sim.layover_service_trip = service;
        let (id, ci) = done_bus(&mut sim, &mut traffic, &f, LaneKind::Street, SET_DOWN);
        let t = DEPART - 900.0;
        assert!(matches!(
            take_on(
                &mut sim,
                ci,
                placing(SET_DOWN + 500.0),
                &mut traffic,
                t,
                false
            ),
            Placed::Early
        ));
        assert!(
            sim.tour_held(id, t)
                && sim.tour_held(id, LEAVE_AT - 1.0)
                && !sim.tour_held(id, LEAVE_AT)
        );
        assert!(traffic.cars[ci].trip_done(), "it stands where it set down");
        assert_eq!(
            sim.next_of_car(id),
            Some(1),
            "still the tour's bus for the trip"
        );
        sim.queue_due(&world, &mut traffic, LEAVE_AT - 60.0, 1.0);
        assert!(
            sim.pending.is_empty(),
            "no second bus for the trip: {:?}",
            sim.pending
        );

        assert!(matches!(
            take_on(
                &mut sim,
                ci,
                placing(SET_DOWN + 500.0),
                &mut traffic,
                LEAVE_AT,
                false
            ),
            Placed::Spawned
        ));
        sim.taken_on(1);
        assert!(sim.tour_hold.is_empty());
        assert!(!traffic.cars[ci].trip_done(), "on its way up");
        let bus = traffic.cars[ci].bus.as_ref().unwrap();
        assert_eq!(bus.stops.front().unwrap().depart, DEPART);
        sim.queue_due(&world, &mut traffic, DEPART + 0.5, 1.0);
        assert!(
            sim.pending.is_empty(),
            "the trip is not put out again: {:?}",
            sim.pending
        );
    }

    /// A bus that sets down after its time to drive up goes on at once.
    #[test]
    fn a_late_tour_bus_drives_up_at_once() {
        let f = Fixture::new();
        let (mut traffic, mut sim) = (road(&f), tour_sim());
        let (id, ci) = done_bus(&mut sim, &mut traffic, &f, LaneKind::Street, SET_DOWN);
        assert!(matches!(
            take_on(
                &mut sim,
                ci,
                placing(SET_DOWN + 500.0),
                &mut traffic,
                LEAVE_AT + 30.0,
                false
            ),
            Placed::Spawned
        ));
        assert!(!sim.tour_held(id, LEAVE_AT + 30.0));
    }

    /// A first stop where the bus stands takes it on at once, as before.
    #[test]
    fn a_tour_bus_at_its_first_stop_takes_its_trip_on_at_once() {
        let f = Fixture::new();
        let (mut traffic, mut sim) = (road(&f), tour_sim());
        let (id, ci) = done_bus(&mut sim, &mut traffic, &f, LaneKind::Street, SET_DOWN);
        assert!(matches!(
            take_on(
                &mut sim,
                ci,
                placing(SET_DOWN + 10.0),
                &mut traffic,
                DEPART - 900.0,
                false
            ),
            Placed::Spawned
        ));
        assert!(sim.tour_hold.is_empty() && !sim.tour_held(id, DEPART - 900.0));
    }

    /// A train is not held.
    #[test]
    fn a_train_takes_its_trip_on_at_once() {
        let f = Fixture::new();
        let mut traffic = road(&f);
        let mut net = Network {
            lanes: vec![LaneBuilder::arc(
                glam::DVec3::ZERO,
                0.0,
                1500.0,
                0.0,
                0.0,
                LaneKind::Rail,
                3.0,
            )],
            ..Default::default()
        };
        net.link(1.5);
        net.build_grid();
        net.compute_reach();
        traffic.net = net;
        let mut sim = tour_sim();
        let (id, ci) = done_bus(&mut sim, &mut traffic, &f, LaneKind::Rail, SET_DOWN);
        assert!(traffic.cars[ci].is_rail());
        assert!(matches!(
            take_on(
                &mut sim,
                ci,
                placing(SET_DOWN + 500.0),
                &mut traffic,
                DEPART - 900.0,
                false
            ),
            Placed::Spawned
        ));
        assert!(!sim.tour_held(id, DEPART - 900.0));
    }

    /// The 10:30 trip on the southbound lane (1), which begins 3.5 m beside the end of the
    /// northbound one with no road between them, as at a London stand.
    fn placing_back(first: f32) -> Placing {
        Placing {
            section: vec![1],
            slots: vec![Slot::Lane(1)],
            ..placing(first)
        }
    }

    /// At the end of its arrival lane, the bus is put at the next trip's start a few metres
    /// away and stands its layover there, rather than being let go to drive off (#3955).
    #[test]
    fn a_tour_bus_with_no_way_stands_its_layover_at_the_next_trips_start_nearby() {
        let f = Fixture::new();
        let (mut traffic, mut sim) = (road(&f), tour_sim());
        let (id, ci) = done_bus(&mut sim, &mut traffic, &f, LaneKind::Street, 1495.0);
        assert!(traffic.net.shortest_path(0, 1).is_none(), "no road between");
        let t = DEPART - 300.0;
        assert!(matches!(
            take_on(&mut sim, ci, placing_back(2.0), &mut traffic, t, false),
            Placed::Spawned
        ));
        let c = &traffic.cars[ci];
        assert_eq!((c.id, c.state.lane, c.state.s), (id, 1, 0.0));
        let start = traffic.net.lanes[1].start();
        assert!((c.vehicle.position - start).truncate().length() < 1.0);
        assert!(c.state.speed == 0.0 && !c.gone && !c.trip_done());
        let b = c.bus.as_ref().unwrap();
        assert!(b.layover, "it waits for its departure there");
    }

    /// Next trips elsewhere on the map, or a stand taken by another bus: let go as before.
    #[test]
    fn a_tour_bus_with_no_way_far_from_its_next_trip_or_with_it_taken_is_let_go() {
        let f = Fixture::new();
        let (mut traffic, mut sim) = (road(&f), tour_sim());
        let (_, ci) = done_bus(&mut sim, &mut traffic, &f, LaneKind::Street, 300.0);
        assert!(matches!(
            take_on(
                &mut sim,
                ci,
                placing_back(2.0),
                &mut traffic,
                DEPART - 300.0,
                false
            ),
            Placed::Drop
        ));
        assert_eq!(traffic.cars[ci].state.lane, 0);

        let (mut traffic, mut sim) = (road(&f), tour_sim());
        let (_, ci) = done_bus(&mut sim, &mut traffic, &f, LaneKind::Street, 1495.0);
        let start = traffic.net.lanes[1].start();
        traffic.player = Some((start, 180.0, 6.0, 1.3, 0.0));
        assert!(matches!(
            take_on(
                &mut sim,
                ci,
                placing_back(2.0),
                &mut traffic,
                DEPART - 300.0,
                false
            ),
            Placed::Drop
        ));
        assert_eq!(traffic.cars[ci].state.lane, 0);
    }

    /// A jump a player would see waits: the bus stands where it is and looks again a little
    /// later, until nobody sees it; still seen at the departure, it is let go as before
    /// (#3955 review).
    #[test]
    fn a_tour_bus_whose_jump_would_be_seen_waits_for_nobody_to_look() {
        let f = Fixture::new();
        let (mut traffic, mut sim) = (road(&f), tour_sim());
        let (id, ci) = done_bus(&mut sim, &mut traffic, &f, LaneKind::Street, 1495.0);
        let t = DEPART - 300.0;
        assert!(matches!(
            take_on(&mut sim, ci, placing_back(2.0), &mut traffic, t, true),
            Placed::Early
        ));
        assert_eq!(traffic.cars[ci].state.lane, 0, "it has not moved");
        assert!(sim.tour_held(id, t + 1.0) && !sim.tour_held(id, t + 3.0));
        assert!(matches!(
            take_on(
                &mut sim,
                ci,
                placing_back(2.0),
                &mut traffic,
                t + 3.0,
                false
            ),
            Placed::Spawned
        ));
        assert_eq!(traffic.cars[ci].state.lane, 1, "unseen, it is put there");

        let (mut traffic, mut sim) = (road(&f), tour_sim());
        let (_, ci) = done_bus(&mut sim, &mut traffic, &f, LaneKind::Street, 1495.0);
        assert!(matches!(
            take_on(
                &mut sim,
                ci,
                placing_back(2.0),
                &mut traffic,
                DEPART + 1.0,
                true
            ),
            Placed::Drop
        ));
        assert_eq!(traffic.cars[ci].state.lane, 0);
    }

    /// Only a bus with no way but across a stand makes the game look for a player who would
    /// see it: one with a way to its next trip, the usual hand-over, costs no sight test
    /// (#3955 review, the p99 frame time).
    #[test]
    fn only_a_tour_bus_with_no_way_asks_who_sees_it() {
        let f = Fixture::new();
        let (mut traffic, mut sim) = (road(&f), tour_sim());
        let (_, ci) = done_bus(&mut sim, &mut traffic, &f, LaneKind::Street, SET_DOWN);
        let p = placing(SET_DOWN + 500.0);
        assert!(matches!(
            tour_way(&traffic, ci, &p.section),
            TourWay::Drive(..)
        ));
        let (mut traffic, mut sim) = (road(&f), tour_sim());
        let (_, ci) = done_bus(&mut sim, &mut traffic, &f, LaneKind::Street, 1495.0);
        let p = placing_back(2.0);
        let TourWay::Hop(t, _) = tour_way(&traffic, ci, &p.section) else {
            panic!("no hop")
        };
        assert_eq!(p.section[t], 1, "to the next trip's start");
    }

    /// The hold goes with the bus and with a change of the clock.
    #[test]
    fn the_hold_goes_with_the_bus_and_the_clock() {
        let f = Fixture::new();
        let (mut traffic, mut sim) = (road(&f), tour_sim());
        let (id, ci) = done_bus(&mut sim, &mut traffic, &f, LaneKind::Street, SET_DOWN);
        let t = DEPART - 900.0;
        assert!(matches!(
            take_on(
                &mut sim,
                ci,
                placing(SET_DOWN + 500.0),
                &mut traffic,
                t,
                false
            ),
            Placed::Early
        ));
        sim.forget_car(id);
        assert!(!sim.tour_held(id, t));

        sim.bus_runs(id, 0);
        assert!(matches!(
            take_on(
                &mut sim,
                ci,
                placing(SET_DOWN + 500.0),
                &mut traffic,
                t,
                false
            ),
            Placed::Early
        ));
        sim.restart_clock(t + 3600.0, 1);
        assert!(!sim.tour_held(id, t));
    }
}
