use super::*;
use crate::day_shape::Today;
use crate::timetable_run::{DueTrips, DueVisit, TourBuses};

fn setup_demand_stop(tag: &str, spots: usize, enter_min: f32, enter_max: f32) -> PeopleSim {
    let (mut h, _) = pax_stops::brt_tests::setup(tag, None);
    h.types = vec![h.people[0].ty.clone()];
    h.pool_types = 1;
    h.people.clear();
    h.map_humans_done = true;
    h.stop_targets = None;
    h.due_dests = None;
    h.density = 1.0;
    h.demand.salt = 42;
    h.events.date = 20_261_230;
    h.time_of_day = 12.0 * 3600.0;
    let stop = h.stops.get_mut(&42).unwrap();
    h.center = stop.pos;
    stop.name = "Central".into();
    stop.spots = (0..spots)
        .map(|k| WaitSpot {
            pos: stop.pos + DVec3::X * k as f64,
            face: 0.0,
            height: 0.0,
        })
        .collect();
    stop.taken = vec![false; spots];
    stop.enter_min = enter_min;
    stop.enter_max = enter_max;
    stop.factor = 1.0;
    stop.near = true;
    stop.clock_ms = 0.0;
    stop.dests = vec![("North".into(), 0.5), ("South".into(), 0.5)];
    stop.lines = vec![
        ("North".into(), HashSet::from(["TermA".to_string()])),
        ("South".into(), HashSet::from(["TermB".to_string()])),
    ];
    h
}

fn waiting_at(h: &PeopleSim, stop: i64) -> usize {
    h.people
        .iter()
        .filter(|p| {
            matches!(
                &p.state,
                State::Pax(x) if x.stop == Some(stop) && x.inside.is_none()
            )
        })
        .count()
}

#[test]
fn arrival_rate_varies_by_weekday() {
    let work = Today {
        weekday: 1,
        holiday: false,
        school_holiday: false,
    };
    let sat = Today { weekday: 5, ..work };
    let sun = Today { weekday: 6, ..work };
    let avg = |today: Today, hour: f64| -> f32 {
        (0..20)
            .map(|id| stop_rate_per_min(id, 6.0, 1.0, hour * 3600.0, 20_817, Some(today), 77))
            .sum::<f32>()
            / 20.0
    };
    let work_am = avg(work, 7.5);
    let sat_am = avg(sat, 7.5);
    let sun_am = avg(sun, 7.5);
    assert!(
        work_am > sat_am && sat_am > sun_am,
        "{work_am} {sat_am} {sun_am}"
    );
    assert_eq!(
        stop_rate_per_min(1, f32::NAN, 1.0, 3600.0, 20_817, None, 1),
        0.0
    );
    assert_eq!(
        stop_rate_per_min(1, 5.0, -1.0, 3600.0, 20_817, None, 1),
        0.0
    );
}

#[test]
fn stops_and_minutes_vary_dynamically() {
    let rates_by_stop: Vec<f32> = (1..=6)
        .map(|id| stop_rate_per_min(id, 6.0, 1.0, 8.0 * 3600.0, 20_817, None, 99))
        .collect();
    let first = rates_by_stop[0];
    assert!(rates_by_stop.iter().any(|&r| (r - first).abs() > 0.05));
    let rates_by_min: Vec<f32> = (0..10)
        .map(|m| {
            stop_rate_per_min(
                10,
                6.0,
                1.0,
                8.0 * 3600.0 + m as f64 * 60.0,
                20_817,
                None,
                99,
            )
        })
        .collect();
    let m0 = rates_by_min[0];
    assert!(rates_by_min.iter().any(|&r| (r - m0).abs() > 0.05));
}

#[test]
fn dynamic_demand_decouples_from_due_trips_and_avoids_instant_respawn() {
    let world = super::super::stuck_tests::Bare::default();
    let mut h = setup_demand_stop("demand-decoupled", 40, 12.0, 16.0);
    h.stops.get_mut(&42).unwrap().near = false;
    h.stop_targets = Some(HashMap::from([(42, h.stops[&42].lines.clone())]));
    h.due_dests = Some(DueTrips::default());
    h.demand.set_enabled(true);
    h.demand_tick(0.0, &world);
    h.time_of_day += 600.0;
    h.demand_tick(600.0, &world);
    let seeded = h.demand.ready(42);
    assert!(seeded > 0, "stop should have initial waiting demand");
    h.stops_tick(0.1, &world);
    assert_eq!(waiting_at(&h, 42), seeded);
    assert!(h.demand.backlog(42) < 1.0);
    for i in (0..h.people.len()).rev() {
        h.release(i);
        let p = h.people.swap_remove(i);
        h.retire(&p);
    }
    h.stops_tick(0.1, &world);
    assert_eq!(waiting_at(&h, 42), 0);
    let drawn = (0..10).filter_map(|_| h.draw_dest(42).0).count();
    assert!(drawn > 0);
}

#[test]
fn far_stop_drains_when_ai_bus_passes_and_caps_at_max() {
    let world = super::super::stuck_tests::Bare::default();
    let mut h = setup_demand_stop("demand-far-ai", 20, 6.0, 6.0);
    h.stops.get_mut(&42).unwrap().near = false;
    h.stop_targets = Some(HashMap::from([(
        42,
        vec![("North".into(), HashSet::from(["TermA".to_string()]))],
    )]));
    let mut due = DueTrips::default();
    due.visits.insert(
        42,
        vec![DueVisit {
            tour: 1,
            departure: 1,
            station: 0,
            share: 1.0,
        }],
    );
    h.due_dests = Some(due);
    h.demand.set_enabled(true);
    h.demand_tick(0.0, &world);
    h.time_of_day += 1200.0;
    h.demand_tick(1200.0, &world);
    let built = h.demand.backlog(42);
    assert!(built > 0.0 && built <= max_backlog(6.0));
    let mut buses = TourBuses::default();
    buses.insert(1, 1, 1);
    h.due_dests.as_mut().unwrap().buses = buses;
    h.time_of_day += 10.0;
    h.demand_tick(10.0, &world);
    assert_eq!(h.demand.backlog(42), 0.0);
}

#[test]
fn waiting_passengers_give_up_and_leave_after_patience() {
    let world = super::super::stuck_tests::Bare::default();
    let mut h = setup_demand_stop("demand-patience", 10, 4.0, 4.0);
    h.stops.get_mut(&42).unwrap().buses.clear();
    h.demand.set_enabled(true);
    h.demand_tick(0.0, &world);
    let i = h.spawn_waiting(&world, 42).expect("waiter spawned");
    let pid = h.people[i].id;
    let spot = h.pax(i).unwrap().spot.unwrap();
    h.set_task(i, Task::WaitingForBus, &[], &HashMap::new(), &world);
    // (a bus that left without them stays on record)
    h.pax_mut(i).unwrap().bus = Some(BusId::Ai(7));
    assert_eq!(h.demand.waiter_count(), 1);
    h.time_of_day += 60.0;
    h.demand_tick(60.0, &world);
    assert!(matches!(h.people[i].state, State::Pax(ref x) if x.task == Task::WaitingForBus));
    h.time_of_day += PATIENCE_MAX_S as f64 + 10.0;
    h.demand_tick(PATIENCE_MAX_S + 10.0, &world);
    assert!(!matches!(h.people[i].state, State::Pax(_)));
    assert!(!h.stops[&42].taken[spot]);
    assert_eq!(h.demand.waiter_count(), 0);
    assert!(!h.demand.waiters.contains_key(&pid));
}

#[test]
fn disabled_demand_clears_state_and_midnight_delta_is_positive() {
    let delta = clock_delta(20_261_231, DAY - 15.0, 20_270_101, 15.0);
    assert!((delta - 30.0).abs() < 1e-6, "{delta}");
    let mut h = setup_demand_stop("demand-off", 10, 4.0, 4.0);
    h.demand.set_enabled(true);
    h.demand_tick(0.0, &super::super::stuck_tests::Bare::default());
    assert!(h.demand.backlog(42) > 0.0 || h.demand.clock.is_some());
    h.demand.set_enabled(false);
    assert!(h.demand.stops.is_empty());
    assert!(h.demand.waiters.is_empty());
    assert!(h.demand.clock.is_none());
}

#[test]
fn eviction_and_backward_clock_jump_preserve_or_reseed_cleanly() {
    let world = super::super::stuck_tests::Bare::default();
    let mut h = setup_demand_stop("demand-evict", 10, 4.0, 4.0);
    h.demand.set_enabled(true);
    h.demand_tick(0.0, &world);
    let before = h.demand.backlog(42);
    h.demand.track_waiter(999, PATIENCE_MIN_S);
    h.demand.on_evicted(42, 999);
    assert_eq!(h.demand.waiter_count(), 0);
    assert!((h.demand.backlog(42) - (before + 1.0)).abs() < 1e-4);
    h.time_of_day -= 7200.0;
    h.demand_tick(1.0, &world);
    assert!(h.demand.backlog(42) <= max_backlog(4.0));
}

#[test]
fn the_day_and_the_rain_weigh_on_the_demand_only_with_varied_days() {
    let world = super::super::stuck_tests::Bare::default();
    let backlog = |varied_days: bool, weekday: i32, wet: bool| {
        let mut h = setup_demand_stop("demand-varied", 10, 12.0, 12.0);
        h.stops.get_mut(&42).unwrap().near = true;
        (h.varied_days, h.wet) = (varied_days, wet);
        h.mood = crate::day_mood::DayMood::from_seed(3);
        h.today = Today {
            weekday,
            ..Default::default()
        };
        h.demand.set_enabled(true);
        h.demand_tick(0.0, &world);
        h.demand.backlog(42)
    };
    let tuesday = backlog(true, 1, false);
    assert!(tuesday > backlog(true, 6, false));
    assert!(backlog(true, 1, true) > tuesday);
    assert_eq!(backlog(false, 1, false), backlog(false, 6, true));
}
